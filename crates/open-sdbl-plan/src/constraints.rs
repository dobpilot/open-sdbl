//! Conjunctive branches and storage equalities shared by estimates and index analysis.
use crate::{Context, ValueOrder, decimal, flatten};
use open_sdbl::query::analysis::{
    QueryStages, StageField, StageOperand, StageOperation, StagePredicate,
};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Extract the condition of a row filter, including a session separation stage.
pub(super) fn filter_predicate(op: &StageOperation) -> Option<&StagePredicate> {
    match op {
        StageOperation::Filter(p) | StageOperation::SeparationFilter(p) => Some(p),
        _ => None,
    }
}

/// Gather consecutive filters over a single data input, stopping at a cardinality boundary.
pub(super) fn filter_chain(
    graph: &QueryStages,
    mut id: usize,
) -> (Option<usize>, Vec<&StagePredicate>) {
    let mut predicates = Vec::new();
    while let Some(p) = filter_predicate(&graph.stages[id].operation) {
        predicates.push(p);
        let Some(&parent) = graph.stages[id]
            .inputs
            .first()
            .filter(|&&parent| parent < id)
        else {
            return (None, predicates);
        };
        id = parent;
    }
    predicates.reverse();
    (Some(id), predicates)
}

/// Visit the conjunctions of a predicate list. At the budget, keep unsplit ORs opaque.
pub(super) fn branches<'a>(
    predicates: impl IntoIterator<Item = &'a StagePredicate>,
) -> Vec<Vec<&'a StagePredicate>> {
    // All incoming filters apply to the same population.
    let mut terms = Vec::new();
    for predicate in predicates {
        flatten(predicate, &mut terms);
    }
    let mut pending = vec![terms];
    let mut result = Vec::new();
    while let Some(mut branch) = pending.pop() {
        // A true alternative admits every row satisfying the common conjuncts.
        // Remove it before splitting to avoid counting the same population twice.
        branch.retain(|term| {
            let StagePredicate::Or(left, right) = term else {
                return true;
            };
            ![left, right].iter().any(|side| {
                matches!(
                    side.as_ref(),
                    StagePredicate::Truth {
                        value: Some(true),
                        ..
                    }
                )
            })
        });
        // Split one alternative at a time; the two branches retain every common conjunct.
        if pending.len() + result.len() + 1 < 32
            && let Some(i) = branch
                .iter()
                .position(|term| matches!(term, StagePredicate::Or(..)))
            && let StagePredicate::Or(left, right) = branch.remove(i)
        {
            let mut other = branch.clone();
            flatten(left, &mut branch);
            flatten(right, &mut other);
            pending.push(other);
            pending.push(branch);
        } else {
            result.push(branch);
        }
    }
    result
}

/// A single storage column in one relation occurrence.
fn key(field: &StageField) -> Option<(usize, &str)> {
    let [column] = field.columns.as_slice() else {
        return None;
    };
    Some((field.occurrence, column))
}

/// Values shared by every row emitted by a logical stage.
#[derive(Clone, Default)]
pub(super) struct FixedValues<'a>(BTreeMap<(usize, &'a str), &'a str>);

impl<'a> FixedValues<'a> {
    /// Test whether a column is fixed on every surviving row of its occurrence.
    pub(super) fn contains_column(&self, occurrence: usize, column: &str) -> bool {
        self.0.contains_key(&(occurrence, column))
    }

    /// Check whether the grouping key has one value throughout the population.
    pub(super) fn contains_field(&self, field: &StageField) -> bool {
        self.value(field).is_some()
    }

    /// Return the storage literal guaranteed for this column on every surviving row.
    pub(super) fn value(&self, field: &StageField) -> Option<&'a str> {
        self.0.get(&key(field)?).copied()
    }

    /// Keep constraints on keys carried into the grouped output.
    pub(super) fn keep_group_keys(&mut self, keys: &[Option<StageField>]) {
        self.0
            .retain(|k, _| keys.iter().flatten().any(|field| key(field) == Some(*k)));
    }

    /// Combine facts from distinct source occurrences of a join.
    pub(super) fn extend(&mut self, other: &Self) {
        self.0.extend(other.0.iter().map(|(k, v)| (*k, *v)));
    }

    /// Keep only guarantees that hold in every surviving alternative.
    pub(super) fn intersect(&mut self, other: &Self) {
        self.0.retain(|k, v| other.0.get(k) == Some(v));
    }

    /// Apply a conjunction to the known population and return its residual comparisons.
    /// A contradiction eliminates the entire branch, even on an input of unknown size.
    pub(super) fn apply(
        &mut self,
        ctx: &Context,
        terms: &[&'a StagePredicate],
    ) -> Option<Vec<&'a StagePredicate>> {
        // WHERE and ON require TRUE. FALSE and strict comparisons with NULL cannot pass.
        if terms.iter().any(|term| {
            matches!(
                term,
                StagePredicate::False
                    | StagePredicate::NullComparison(..)
                    | StagePredicate::Truth {
                        value: Some(false) | None,
                        ..
                    }
            )
        }) {
            return None;
        }
        // Collect equalities first so a range or join comparison can use them in either order.
        let mut residual = Vec::new();
        for &term in terms {
            let StagePredicate::Compare(
                field,
                op,
                StageOperand::Value {
                    value: Some(value), ..
                },
            ) = term
            else {
                continue;
            };
            if op != "=" || !field.direct_key || field.trimmed_text_equality {
                continue;
            }
            let Some(k) = key(field) else { continue };
            if let Some(previous) = self.0.get(&k) {
                match stored_order(ctx, field, previous, value) {
                    Some(Ordering::Equal) => continue,
                    Some(_) => return None,
                    None => {}
                }
            } else {
                self.0.insert(k, value);
            }
            residual.push(term);
        }

        // Test remaining comparisons whose operands have become fixed in this branch.
        for &term in terms {
            // A true constant leaves no selectivity or column constraint.
            if matches!(
                term,
                StagePredicate::Truth {
                    value: Some(true),
                    ..
                }
            ) {
                continue;
            }
            if let StagePredicate::Compare(field, op, rhs) = term
                && field.direct_key
                && !field.trimmed_text_equality
                && let Some(k) = key(field)
            {
                if op == "=" && matches!(rhs, StageOperand::Value { value: Some(_), .. }) {
                    continue;
                }
                let right = match rhs {
                    StageOperand::Value { value, .. } => value.as_deref(),
                    StageOperand::Field(other) => key(other).and_then(|k| self.0.get(&k).copied()),
                };
                if let Some(left) = self.0.get(&k)
                    && let Some(right) = right
                    && let Some(order) = stored_order(ctx, field, left, right)
                {
                    let holds = match op.as_str() {
                        "=" => Some(order.is_eq()),
                        "<>" => Some(!order.is_eq()),
                        "<" => Some(order.is_lt()),
                        "<=" => Some(order.is_le()),
                        ">" => Some(order.is_gt()),
                        ">=" => Some(order.is_ge()),
                        _ => None,
                    };
                    match holds {
                        Some(true) => continue,
                        Some(false) => return None,
                        None => {}
                    }
                }
            }
            if !residual.contains(&term) {
                residual.push(term);
            }
        }
        Some(residual)
    }
}

/// Prove equality of identical spellings or compare using known storage semantics.
fn stored_order(ctx: &Context, field: &StageField, left: &str, right: &str) -> Option<Ordering> {
    if left == right {
        return Some(Ordering::Equal);
    }
    match ctx.column(field)?.ordering? {
        // Use only canonical storage literals on a confirmed Boolean column.
        ValueOrder::Boolean => Some(left.parse::<bool>().ok()?.cmp(&right.parse().ok()?)),
        ValueOrder::Number => decimal::compare(left, right),
        // Differently spelled text can collate equal; a date can omit its midnight time.
        ValueOrder::Date | ValueOrder::CollatedText => None,
    }
}
