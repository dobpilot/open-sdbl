//! Association of provider evidence with logical stages.
use super::{Operator, Predicate};
use open_sdbl::query::analysis::{QueryStages, StageOperation, StageSource};
use std::collections::{BTreeMap, BTreeSet};

/// Optional evidence associated with one logical stage. A storage access
/// can emit a different cardinality from the logical source it implements.
#[derive(Default)]
pub struct Refinement<'a> {
    /// Rows emitted when the native and logical outputs describe the same rows.
    pub output_rows: Option<f64>,
    /// Native accesses and the logical fields used by each access.
    pub accesses: Vec<AccessEvidence<'a>>,
}

/// One matched storage access with its predicate-level mappings.
pub struct AccessEvidence<'a> {
    /// Operator in the decoded provider plan.
    pub operator: &'a Operator,
    /// Every native predicate in operator order, including ones with no resolvable local fields.
    pub predicates: Vec<MappedPredicate<'a>>,
}

/// The 1C fields referenced by a particular native predicate.
pub struct MappedPredicate<'a> {
    /// Original provider expression and its optimizer-assigned role.
    pub predicate: &'a Predicate,
    /// Unambiguous local 1C field names.
    pub fields: Vec<String>,
}

/// Map each unambiguous local storage column to a logical field of this source.
fn local_fields(
    predicate: &Predicate,
    source: &StageSource,
    qualifier: &str,
    owners: &BTreeMap<&str, BTreeSet<usize>>,
) -> Vec<String> {
    let mut fields = BTreeSet::new();
    for reference in &predicate.columns {
        // An explicit qualifier identifies the owner even when a self join repeats the column.
        let local = match &reference.qualifier {
            Some(name) => name == qualifier,
            None => owners
                .get(reference.column.as_str())
                .is_some_and(|ids| ids.len() == 1 && ids.contains(&source.occurrence)),
        };
        if !local {
            continue;
        }

        // Several logical labels for one storage column leave its field identity ambiguous.
        let mut labels = source
            .labels
            .iter()
            .filter(|(col, _)| col == &reference.column)
            .map(|(_, label)| label);
        if let Some(first) = labels.next()
            && labels.all(|label| label == first)
        {
            fields.insert(first.clone());
        }
    }
    fields.into_iter().collect()
}

/// Identify one direct scan below a matching limit or aggregate.
/// The scan represents the final selection, never an earlier unfiltered population.
fn scan_input(
    graph: &QueryStages,
    boundary: usize,
    op: &Operator,
    matched: &BTreeMap<usize, Refinement<'_>>,
) -> Option<(usize, f64)> {
    // Reject rewrites, partial aggregates, lookup branches and subplans.
    let stage = graph.stages.get(boundary)?;
    if !matches!(
        (&stage.operation, op.operation.as_str()),
        (StageOperation::Limit(_), "Limit" | "Top")
            | (
                StageOperation::Aggregate(_) | StageOperation::MonthlyAggregate(..),
                "Aggregate" | "Stream Aggregate"
            )
    ) {
        return None;
    }
    let [scan] = op.inputs.as_slice() else {
        return None;
    };
    if !scan.inputs.is_empty()
        || !matches!(
            scan.operation.as_str(),
            "Seq Scan"
                | "Index Scan"
                | "Index Only Scan"
                | "Index Seek"
                | "Table Scan"
                | "Clustered Index Scan"
                | "Clustered Index Seek"
        )
    {
        return None;
    }
    // Require a unary path ending in one unrestricted, uniquely matched occurrence.
    let &[mut id] = stage.inputs.as_slice() else {
        return None;
    };
    let mut target = None;
    let mut parent = boundary;
    while id < parent {
        let input = graph.stages.get(id)?;
        match &input.operation {
            StageOperation::Project | StageOperation::Sort if target.is_none() => {}
            StageOperation::Filter(_) | StageOperation::SeparationFilter(_) => {
                target.get_or_insert(id);
            }
            StageOperation::Source(source)
                if source.direct && !source.restricted && input.inputs.is_empty() =>
            {
                let [access] = matched.get(&id)?.accesses.as_slice() else {
                    return None;
                };
                // A pushed-down predicate changes which logical population the scan emits.
                if !std::ptr::eq(access.operator, scan)
                    || target.is_some() == scan.predicates.is_empty()
                {
                    return None;
                }
                return Some((target.unwrap_or(id), scan.rows?));
            }
            _ => return None,
        }
        let [next] = input.inputs.as_slice() else {
            return None;
        };
        parent = id;
        id = *next;
    }
    None
}

/// Associate evidence within the main SQL statement's dependency graph.
/// Rewrites or repeated identities which cannot be attributed remain in the
/// complete provider plan. The caller retains independent statistics estimates.
pub fn refine<'a>(
    graph: &open_sdbl::query::analysis::QueryStages,
    root: usize,
    ops: &'a [Operator],
    same_output: bool,
) -> BTreeMap<usize, Refinement<'a>> {
    // Resolve only source stages reachable from this statement root.
    let mut matched = BTreeMap::<usize, Refinement>::new();
    let mut scope = Vec::new();
    let mut owners = BTreeMap::<&str, BTreeSet<usize>>::new();
    let mut pending = vec![root];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(stage) = graph.stages.get(id) else {
            continue;
        };
        if let StageOperation::Source(s) = &stage.operation {
            for column in s.columns.iter().chain(s.labels.iter().map(|(c, _)| c)) {
                owners.entry(column).or_default().insert(s.occurrence);
            }
            scope.push((id, s));
        }
        pending.extend(&stage.inputs);
    }
    // Match each physical access to a unique source in the statement.
    let mut pending: Vec<_> = ops.iter().rev().collect();
    while let Some(op) = pending.pop() {
        pending.extend(op.inputs.iter().rev());
        let Some(table) = &op.table else { continue };
        if op
            .schema
            .as_deref()
            .is_some_and(|s| !matches!(s, "public" | "dbo"))
        {
            continue;
        }
        // Use the physical table and its emitted range variable to disambiguate aliases.
        let mut candidates = scope.iter().filter(|(_, s)| {
            s.storage.contains(table)
                && op.alias.as_ref().is_none_or(|a| {
                    a == &s.alias
                        || s.storage_aliases
                            .iter()
                            .any(|(t, alias)| t == table && alias == a)
                })
        });
        if let Some((id, s)) = candidates.next()
            && candidates.next().is_none()
        {
            let item = matched.entry(*id).or_default();
            // Keep each logical mapping beside the native predicate that supplied it.
            let predicates = op
                .predicates
                .iter()
                .map(|predicate| {
                    let fields =
                        local_fields(predicate, s, op.alias.as_deref().unwrap_or(table), &owners);
                    MappedPredicate { predicate, fields }
                })
                .collect();
            item.accesses.push(AccessEvidence {
                operator: op,
                predicates,
            });
        }
    }
    // Carry a root estimate through consecutive row-preserving logical stages.
    if same_output && let [op] = ops {
        let mut id = root;
        while let Some(stage) = graph.stages.get(id) {
            matched.entry(id).or_default().output_rows = op.rows;
            if matches!(
                stage.operation,
                StageOperation::Project | StageOperation::Sort
            ) && let [input] = stage.inputs.as_slice()
            {
                if *input >= id {
                    break;
                }
                id = *input;
            } else {
                // A cardinality boundary needs its own independent proof for the input.
                if let Some((input, rows)) = scan_input(graph, id, op, &matched) {
                    matched.entry(input).or_default().output_rows = Some(rows);
                }
                break;
            }
        }
    }
    matched
}
