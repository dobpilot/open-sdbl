//! Matching pairs, participating input rows, and constraints preserved by joins.
use super::{Multiplicity, StageEstimate, StageOutput};
use crate::constraints::FixedValues;
use crate::frequency::NumericFrequencies;
use crate::{ColumnFacts, Context, EstimateBasis, ValueOrder, decimal::Decimal};
use open_sdbl::query::analysis::{StageField, StageOperand, StagePredicate};

/// Matching pairs and the number of input rows represented in those pairs.
#[derive(Default)]
struct Matches {
    pairs: f64,
    left: f64,
    right: f64,
}

impl Matches {
    /// Add each preserved input row that has no partner, respecting fractional row estimates.
    fn output(&self, kind: &str, left_rows: Option<f64>, right_rows: Option<f64>) -> Option<f64> {
        let mut rows = self.pairs;
        if matches!(kind, "Left" | "Full") {
            rows += (left_rows? - self.left.min(self.pairs)).max(0.);
        }
        if matches!(kind, "Right" | "Full") {
            rows += (right_rows? - self.right.min(self.pairs)).max(0.);
        }
        Some(rows)
    }
}

/// Evidence for the join column on the actual input population.
enum JoinKey<'a> {
    Base(&'a ColumnFacts),
    Fixed(Decimal),
}

impl JoinKey<'_> {
    /// Estimate the fraction of this input participating in a fixed-key join.
    fn fraction(&self, value: &Decimal) -> Option<(f64, EstimateBasis)> {
        match self {
            Self::Fixed(other) => Some((f64::from(value == other), EstimateBasis::FixedJoinKey)),
            Self::Base(column) => {
                let (fraction, basis) =
                    NumericFrequencies::read(column)?.estimate(value, column.distinct)?;
                Some((
                    fraction,
                    if basis == EstimateBasis::Frequency {
                        EstimateBasis::FixedJoinKey
                    } else {
                        basis
                    },
                ))
            }
        }
    }
}

/// Accumulate matched pairs and participating rows independently for each shared key.
fn frequency_matches(
    left: &ColumnFacts,
    right: &ColumnFacts,
    left_rows: f64,
    right_rows: f64,
) -> Option<Matches> {
    let left = NumericFrequencies::read(left)?.into_complete()?;
    let right = NumericFrequencies::read(right)?.into_complete()?;
    let mut matches = Matches::default();
    // A row participates once even when several rows carry the opposite key.
    for (key, frequency) in left {
        if let Some(other) = right.get(&key) {
            let a = left_rows * frequency;
            let b = right_rows * other;
            matches.pairs += a * b;
            matches.left += a;
            matches.right += b;
        }
    }
    Some(matches)
}

/// Estimate shared key populations assuming uniformity and containment of the smaller domain.
fn uniform_matches(
    left: &ColumnFacts,
    right: &ColumnFacts,
    left_rows: f64,
    right_rows: f64,
) -> Option<Matches> {
    if left.null_fraction == Some(1.) || right.null_fraction == Some(1.) {
        return Some(Matches::default());
    }
    // Null keys never participate, and each observed distinct key needs a non-null row.
    let population = |column: &ColumnFacts, rows: f64| {
        let nulls = column.null_fraction.unwrap_or(0.);
        let ndv = column.distinct?;
        let eligible = rows * (1. - nulls);
        (ndv.is_finite() && ndv > 0. && (0. ..1.).contains(&nulls))
            .then(|| (eligible, ndv.min(eligible).max(1.)))
    };
    let (a, a_keys) = population(left, left_rows)?;
    let (b, b_keys) = population(right, right_rows)?;
    let shared = a_keys.min(b_keys);
    Some(Matches {
        pairs: a * b / a_keys.max(b_keys),
        left: a * shared / a_keys,
        right: b * shared / b_keys,
    })
}

impl Context<'_> {
    pub(super) fn record_projection(
        &mut self,
        source: &open_sdbl::query::analysis::StageSource,
        rows: f64,
        fixed: &FixedValues,
        unique: bool,
    ) {
        // A filtered projection retains lineage, but not the original frequencies.
        let mut domains = std::collections::BTreeMap::new();
        for (alias, key) in &source.projected {
            let Some(base) = self.column(key) else {
                continue;
            };
            let fixed = fixed.contains_field(key);
            let mut nulls = if fixed {
                0.
            } else {
                base.null_fraction.unwrap_or(0.)
            };
            if !(0. ..=1.).contains(&nulls) {
                continue;
            }
            if unique && nulls > 0. && rows > 0. {
                nulls = (1. / rows).min(1.);
            }
            let eligible = rows * (1. - nulls);
            let distinct = if fixed {
                Some(1.)
            } else if unique {
                Some(eligible)
            } else {
                base.distinct
            };
            domains.insert(
                alias.clone(),
                crate::ColumnFacts {
                    distinct: distinct
                        .filter(|n| n.is_finite() && *n > 0.)
                        .map(|n| n.min(eligible)),
                    null_fraction: Some(nulls),
                    ..Default::default()
                },
            );
        }
        self.projected.insert(
            source.occurrence,
            crate::ProjectedDomain {
                rows,
                columns: domains,
            },
        );
    }
    /// Fraction of local rows with a partner, independent of partner multiplicity.
    pub(crate) fn participation(&self, local: &StageField, other: &StageField) -> Option<f64> {
        let (source, _) = self.sources.get(&local.occurrence)?;
        let rows = self.catalog.get(source.storage.first()?)?.rows?;
        let right = self.projected.get(&other.occurrence)?.rows;
        if rows == 0. || right == 0. {
            return Some(0.);
        }
        let matched = uniform_matches(
            self.column(local)?,
            self.projected_column(other)?,
            rows,
            right,
        )?;
        Some(matched.left.min(matched.pairs) / rows)
    }

    /// Identify evidence that belongs to this input and still describes the requested key.
    fn join_key(&self, input: &StageOutput, field: &StageField) -> Option<JoinKey<'_>> {
        let column = self
            .column(field)
            .or_else(|| self.projected_column(field))?;
        if input.base_occurrence == Some(field.occurrence) {
            return Some(JoinKey::Base(column));
        }
        // A numeric equality still describes every surviving row after further selection or a limit.
        if !matches!(column.ordering, Some(ValueOrder::Number)) {
            return None;
        }
        Some(JoinKey::Fixed(Decimal::parse(input.fixed.value(field)?)?))
    }

    /// Count pairs and participating rows using the best evidence for a direct equijoin.
    fn key_estimate(
        &self,
        kind: &str,
        predicate: &StagePredicate,
        left: &StageOutput,
        right: &StageOutput,
    ) -> Option<StageEstimate> {
        let (left_rows, right_rows) = (left.estimate.rows?, right.estimate.rows?);
        let StagePredicate::Compare(a, op, StageOperand::Field(b)) = predicate else {
            return None;
        };
        if op != "="
            || !a.direct_key
            || !b.direct_key
            || a.trimmed_text_equality
            || b.trimmed_text_equality
            || a.occurrence == b.occurrence
            || left_rows <= 0.
            || right_rows <= 0.
        {
            return None;
        }

        // Match operands to inputs by occurrence even when the predicate is written in reverse.
        let align = |a, b| self.join_key(left, a).zip(self.join_key(right, b));
        let (left_key, right_key) = align(a, b).or_else(|| align(b, a))?;
        let estimate = |matches: Matches, basis| {
            StageEstimate::new(
                matches.output(kind, Some(left_rows), Some(right_rows)),
                basis,
            )
        };
        let projected = self.projected_column(a).is_some() || self.projected_column(b).is_some();
        let (fraction, fixed_left) = match (&left_key, &right_key) {
            // Complete distributions or distinct counts can describe two unrestricted inputs.
            (JoinKey::Base(a), JoinKey::Base(b)) => {
                if projected {
                    return Some(estimate(
                        uniform_matches(a, b, left_rows, right_rows)?,
                        EstimateBasis::ProjectedJoin,
                    ));
                }
                if let Some(matches) = frequency_matches(a, b, left_rows, right_rows) {
                    return Some(estimate(matches, EstimateBasis::JoinFrequencies));
                }
                return Some(estimate(
                    uniform_matches(a, b, left_rows, right_rows)?,
                    EstimateBasis::UniformJoinKeys,
                ));
            }
            // Use the ordinary join estimator when the catalog lacks numeric comparison semantics.
            (JoinKey::Base(column), _) | (_, JoinKey::Base(column))
                if !matches!(column.ordering, Some(ValueOrder::Number)) =>
            {
                return None;
            }
            // Only the opposite frequency for this one fixed value affects participation.
            (JoinKey::Fixed(key), other) => (other.fraction(key), true),
            (other, JoinKey::Fixed(key)) => (other.fraction(key), false),
        };
        // Missing point evidence on the opposite side cannot be recovered from base pair density.
        let Some((fraction, basis)) = fraction else {
            return Some(StageEstimate::new(None, EstimateBasis::Unknown));
        };
        let (a, b) = if fixed_left {
            (left_rows, right_rows * fraction)
        } else {
            (left_rows * fraction, right_rows)
        };
        let pairs = a * b;
        Some(estimate(
            Matches {
                pairs,
                left: a,
                right: b,
            },
            basis,
        ))
    }

    /// Estimate one match at most from full-table identifier diversity, never from a filtered count.
    fn distinct_reference_lookup(
        &self,
        input: &StageOutput,
        predicate: Option<&StagePredicate>,
    ) -> bool {
        let Some(StagePredicate::ReferenceJoin {
            compound,
            fixed,
            identifier,
            ..
        }) = predicate
        else {
            return false;
        };
        // Selection cannot introduce duplicates, but joins and expansions can.
        let Multiplicity::Direct(id) = input.multiplicity else {
            return false;
        };
        if compound.occurrence != id
            || fixed.occurrence == id
            || !compound.columns.contains(identifier)
        {
            return false;
        }
        let Some(table) = self
            .sources
            .get(&id)
            .and_then(|(s, _)| s.storage.first())
            .and_then(|name| self.catalog.get(name))
        else {
            return false;
        };
        // Require complete non-null evidence. A sampled NDV remains an estimate.
        table.columns.get(identifier).is_some_and(|column| {
            column.null_fraction == Some(0.)
                && table.rows.is_some_and(|rows| {
                    rows.is_finite() && rows > 0. && column.distinct == Some(rows)
                })
        })
    }

    /// Evaluate a join and carry fixed keys only from sides preserved without null extension.
    pub(super) fn join_output<'a>(
        &self,
        kind: &str,
        predicate: Option<&'a StagePredicate>,
        left: Option<&StageOutput<'a>>,
        right: Option<&StageOutput<'a>>,
    ) -> StageOutput<'a> {
        let rows = left.and_then(|out| out.estimate.rows);
        let right_rows = right.and_then(|out| out.estimate.rows);
        let mut fixed = FixedValues::default();

        // Preserve fixed values only on sides whose rows do not acquire nulls.
        let input_fixed = || left.map(|out| out.fixed.clone()).unwrap_or_default();
        if matches!(kind, "Left" | "Inner" | "Cross") {
            fixed = input_fixed();
        }
        if matches!(kind, "Right" | "Inner" | "Cross")
            && let Some(other) = right
        {
            fixed.extend(&other.fixed);
        }

        // A one-sided outer join preserves every input row. Only the lookup side can multiply it.
        let sides = match kind {
            "Left" => left.zip(right),
            "Right" => right.zip(left),
            _ => None,
        };
        if let Some((input, lookup)) = sides {
            // A measured identifier count must never confer a structural singleton bound.
            let evidence = if let Some(basis) = self.lookup_basis(lookup, predicate) {
                let bound = match (basis, input.multiplicity) {
                    (EstimateBasis::PreservedJoin, Multiplicity::Singleton) => {
                        Multiplicity::Singleton
                    }
                    _ => Multiplicity::Unknown,
                };
                Some((basis, bound))
            } else if self.distinct_reference_lookup(lookup, predicate) {
                Some((EstimateBasis::ReferenceLookup, Multiplicity::Unknown))
            } else {
                None
            };
            if let Some((basis, multiplicity)) = evidence {
                return StageOutput {
                    estimate: StageEstimate::new(input.estimate.rows, basis),
                    fixed,
                    multiplicity,
                    base_occurrence: None,
                };
            }
        }

        // Count participating rows when the current inputs provide evidence for both keys.
        let keyed = predicate.and_then(|p| self.key_estimate(kind, p, left?, right?));
        let estimate = if let Some(estimate) = keyed {
            estimate
        } else {
            // Matching pairs see the constraints of both inputs, including nullable sides.
            let mut pair_fixed = input_fixed();
            if let Some(out) = right {
                pair_fixed.extend(&out.fixed);
            }
            let pairs = if rows == Some(0.) || right_rows == Some(0.) {
                Some(0.)
            } else {
                rows.zip(right_rows).map(|(a, b)| a * b)
            };
            let inner = if let Some(p) = predicate {
                let ((inner, _), constraints) =
                    self.filter_estimate(&[p], pairs, EstimateBasis::Join, pair_fixed);
                if kind == "Inner" {
                    fixed = constraints;
                }
                inner
            } else if kind == "Cross" {
                pairs
            } else {
                None
            };
            // Without key overlap evidence, each pair accounts for at most one row per side.
            let result = inner.and_then(|pairs| {
                Matches {
                    pairs,
                    left: pairs,
                    right: pairs,
                }
                .output(kind, rows, right_rows)
            });
            StageEstimate::new(result, EstimateBasis::Join)
        };
        StageOutput {
            estimate,
            fixed,
            multiplicity: Multiplicity::Unknown,
            base_occurrence: None,
        }
    }
}
