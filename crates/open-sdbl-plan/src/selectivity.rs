//! Selectivity of bound comparisons and conjunctive predicates.
pub(crate) mod between;
use crate::frequency::NumericFrequencies;
use crate::{ColumnFacts, Context, EstimateBasis, ValueOrder, decimal};
use open_sdbl::query::analysis::{StageOperand, StagePredicate};
use std::collections::{BTreeMap, BTreeSet};

/// Canonicalize the fractional part of a storage timestamp.
fn normalize_date(value: &str) -> String {
    let value = value.replace('T', " ");
    if let Some((date, frac)) = value.split_once('.') {
        let frac = frac.trim_end_matches('0');
        if frac.is_empty() {
            return date.to_owned();
        }
        return format!("{date}.{frac}");
    }
    value
}
/// Distribute the non-null population outside the recorded frequent values
/// uniformly across the remaining distinct storage values.
fn residual_equality_fraction(col: &ColumnFacts) -> Option<f64> {
    let remaining = 1.
        - col.null_fraction.unwrap_or(0.)
        - col.frequent.iter().map(|(_, freq)| freq).sum::<f64>();
    Some(remaining.max(0.) / (col.distinct? - col.frequent.len() as f64).max(1.))
}
/// Sum all measured storage spellings that normalize to the bound string.
fn trimmed_fraction(col: &ColumnFacts, value: &str) -> Option<(f64, EstimateBasis)> {
    let needle = value.trim_end_matches(' ');
    // Several distinct storage values can compare equal after rtrim.
    let mut matching = col
        .frequent
        .iter()
        .filter(|(v, _)| v.trim_end_matches(' ') == needle)
        .map(|(_, freq)| *freq);
    if let Some(first) = matching.next() {
        return Some((
            (first + matching.sum::<f64>()).clamp(0., 1.),
            EstimateBasis::TrimmedFrequency,
        ));
    }
    // Spread the remaining population over unobserved values.
    Some((
        residual_equality_fraction(col)?,
        EstimateBasis::TrimmedUniform,
    ))
}

/// Estimate a storage equality using the comparison semantics of the column.
pub(super) fn equality_fraction(col: &ColumnFacts, value: &str) -> Option<(f64, EstimateBasis)> {
    // Merge decimal spellings before counting measured or residual distinct values.
    if matches!(col.ordering, Some(ValueOrder::Number)) {
        let frequencies = NumericFrequencies::read(col)?;
        return frequencies.estimate(&decimal::Decimal::parse(value)?, col.distinct);
    }
    // Measured point mass takes priority over a uniform distinct-count estimate.
    if let Some((_, freq)) = col.frequent.iter().find(|(v, _)| match col.ordering {
        Some(ValueOrder::Date) => normalize_date(v) == normalize_date(value),
        _ => v == value,
    }) {
        return Some((*freq, EstimateBasis::Frequency));
    }
    // Unknown collation can equate different spellings of a frequent value.
    if matches!(col.ordering, Some(ValueOrder::CollatedText)) {
        return Some((
            (1. - col.null_fraction.unwrap_or(0.)) / col.distinct?.max(1.),
            EstimateBasis::Uniform,
        ));
    }
    Some((residual_equality_fraction(col)?, EstimateBasis::Uniform))
}

/// Combine the histogram mass and the frequent values on the requested side of a bound.
fn range_fraction(col: &ColumnFacts, op: &str, value: &str) -> Option<(f64, EstimateBasis)> {
    // Require evidence for the entire non-null population.
    let order = col.ordering?;
    let mass = 1. - col.null_fraction.unwrap_or(0.);
    let frequent_mass = col.frequent.iter().map(|(_, f)| f).sum::<f64>();
    if col.histogram.is_empty() && mass - frequent_mass > 0.000001 {
        return None;
    }
    let compare = |v: &str| match order {
        ValueOrder::Boolean => Some(v.parse::<bool>().ok()?.cmp(&value.parse().ok()?)),
        ValueOrder::Number => decimal::compare(v, value),
        ValueOrder::Date => Some(normalize_date(v).cmp(&normalize_date(value))),
        ValueOrder::CollatedText => None,
    };
    // Accumulate the histogram through the last supported bound.
    let mut fraction = 0.;
    for (bound, cdf) in &col.histogram {
        if compare(bound)?.is_gt() {
            break;
        }
        fraction = *cdf;
    }
    // Add point frequencies with the appropriate strict or inclusive boundary.
    let inclusive = op == "<=" || op == ">";
    for (point, freq) in &col.frequent {
        let ordering = compare(point)?;
        if ordering.is_lt() || inclusive && ordering.is_eq() {
            fraction += freq;
        }
    }
    Some((
        if op.starts_with('<') {
            fraction
        } else {
            mass - fraction
        }
        .clamp(0., 1.),
        EstimateBasis::Range,
    ))
}

impl Context<'_> {
    /// Scale target matches by the same uniform-key assumption as an inner join.
    fn lookup_fraction(
        &self,
        lookup: &open_sdbl::query::analysis::ReferenceLookup,
    ) -> Result<f64, &'static str> {
        fn key_stats(col: Option<&ColumnFacts>) -> Option<(f64, f64)> {
            let col = col?;
            let distinct = col.distinct?;
            let nulls = col.null_fraction.or(col.not_null.then_some(0.))?;
            (distinct.is_finite() && distinct > 0. && (0. ..=1.).contains(&nulls))
                .then_some((distinct, 1. - nulls))
        }
        let (source_ndv, source_mass) = key_stats(self.column(&lookup.key))
            .ok_or("insufficient source reference statistics")?;
        let table = self
            .catalog
            .get(&lookup.table)
            .ok_or("missing target table statistics")?;
        let rows = table
            .rows
            .filter(|n| n.is_finite() && *n >= 0.)
            .ok_or("missing target row count")?;
        if rows == 0. {
            return Ok(0.);
        }
        let (id_ndv, id_mass) = key_stats(table.columns.get(&lookup.identifier))
            .ok_or("insufficient target identifier statistics")?;
        let (fraction, _) = table
            .columns
            .get(&lookup.column)
            .and_then(|col| trimmed_fraction(col, &lookup.value))
            .ok_or("insufficient target field statistics")?;
        Ok((rows * fraction * id_mass / source_ndv.max(id_ndv)).clamp(0., 1.) * source_mass)
    }

    /// Show marginal evidence without exposing operand labels, values or physical identifiers.
    pub(super) fn describe_filter(
        &self,
        predicate: &StagePredicate,
        connective: &str,
        out: &mut Vec<String>,
    ) {
        use crate::labels::{basis_label, field_path};
        use StagePredicate::*;
        let (name, status) = match predicate {
            And(a, b) | Or(a, b) => {
                // Preserve parentheses for disjunctions nested in a conjunction.
                let conjunction = matches!(predicate, And(..));
                let op = if conjunction { "AND" } else { "OR" };
                for (term, prefix) in [(a, connective), (b, op)] {
                    let grouped = conjunction && matches!(term.as_ref(), Or(..));
                    if grouped {
                        self.describe_filter(term, &format!("{prefix} ("), out);
                        if let Some(last) = out.last_mut() {
                            last.push(')');
                        }
                    } else {
                        self.describe_filter(term, prefix, out);
                    }
                }
                return;
            }
            ReferenceFilter { path, op, lookup } => (
                format!("{path} {op} ?"),
                match lookup {
                    None => "unsupported reference comparison",
                    Some(l) => self.lookup_fraction(l).map_or_else(
                        |reason| reason,
                        |_| basis_label(EstimateBasis::ReferenceFilter),
                    ),
                },
            ),
            Compare(field, op, rhs) => {
                let right = match rhs {
                    StageOperand::Field(f) => field_path(f),
                    _ => "?".into(),
                };
                let status = if let Some((_, basis)) = self.selectivity(predicate) {
                    basis_label(basis)
                } else if !(field.direct_key || field.trimmed_text_equality)
                    || matches!(rhs, StageOperand::Value { value: None, .. })
                {
                    "unsupported comparison"
                } else if self.column(field).is_none() {
                    "column statistics unavailable"
                } else {
                    "insufficient column statistics"
                };
                (format!("{} {op} {right}", field_path(field)), status)
            }
            NullComparison(f, op, _) => {
                (format!("{} {op} ?", field_path(f)), "SQL NULL comparison")
            }
            Truth { .. } | False => ("constant".into(), "constant test"),
            AggregateZero { label, .. } => (label.clone(), "aggregate selectivity unavailable"),
            IndexRange(..) | LookupEquality(_) | CompoundEquality(..) => {
                let (name, kind) = match predicate {
                    IndexRange(_, label, _) => (label.clone(), "index range"),
                    CompoundEquality(f, ..) => (format!("{} = ?", field_path(f)), "RTRef + RRRef"),
                    LookupEquality(f) => (format!("{} = ?", field_path(f)), "lookup equality"),
                    _ => unreachable!(),
                };
                let status = self.selectivity(predicate).map_or_else(
                    || format!("{kind}, selectivity unavailable"),
                    |(p, b)| format!("{}, selectivity {:.6}%", basis_label(b), 100. * p),
                );
                out.push(format!("  {connective} {name} ({status})"));
                return;
            }
            Unsupported(label) => (label.clone(), "unsupported predicate"),
            _ => ("expression".into(), "unsupported predicate"),
        };
        out.push(format!("  {connective} {name} ({status})"));
    }

    pub(super) fn predicate_estimates(
        &self,
        term: &StagePredicate,
        output: &mut Vec<crate::PredicateEstimate>,
    ) {
        use crate::labels::field_path;
        use StagePredicate::*;
        // Never use the original operand or expression label in wire evidence.
        let condition = match term {
            And(a, b) | Or(a, b) => {
                self.predicate_estimates(a, output);
                self.predicate_estimates(b, output);
                return;
            }
            Compare(field, op, StageOperand::Value { .. }) => {
                format!("{} {op} ?", field_path(field))
            }
            IndexRange(field, ..) => format!("{} BETWEEN ? AND ?", field_path(field)),
            LookupEquality(field) | CompoundEquality(field, ..) => {
                format!("{} = ?", field_path(field))
            }
            ReferenceFilter { path, op, .. } => format!("{path} {op} ?"),
            _ => return,
        };
        let estimate = self
            .selectivity(term)
            .filter(|(p, _)| (0.0..=1.0).contains(p));
        output.push(crate::PredicateEstimate {
            condition,
            fraction: estimate.map(|(p, _)| p),
            basis: estimate.map_or(EstimateBasis::Unknown, |(_, basis)| basis),
        });
    }

    /// Select the evidence appropriate to a single resolved comparison.
    pub(super) fn selectivity(&self, predicate: &StagePredicate) -> Option<(f64, EstimateBasis)> {
        if let StagePredicate::CompoundEquality(field, ty, id) = predicate {
            let (source, _) = self.sources.get(&field.occurrence)?;
            let [table] = source.storage.as_slice() else {
                return None;
            };
            let [t, r] = field.columns.as_slice() else {
                return None;
            };
            let facts = self.catalog.get(table)?;
            let (types, ids) = (facts.columns.get(t)?, facts.columns.get(r)?);
            let nulls = |col: &ColumnFacts| {
                col.null_fraction
                    .or(col.not_null.then_some(0.))
                    .filter(|n| (0. ..=1.).contains(n))
            };
            let (tn, rn) = (nulls(types)?, nulls(ids)?);
            if tn == 1. || rn == 1. {
                return Some((0., EstimateBasis::Empty));
            }
            let marginal = equality_fraction(types, ty).map(|v| v.0);
            let mut pair = field.columns.clone();
            pair.sort();
            if let Some(n) = facts
                .joint_distinct
                .get(&pair)
                .filter(|n| n.is_finite() && **n >= 1.)
            {
                let mut p = (1. - tn.max(rn)) / n;
                if let Some(bound) = marginal {
                    p = p.min(bound);
                }
                if let Some(value) = id
                    && let Some((bound, _)) = equality_fraction(ids, value)
                {
                    p = p.min(bound);
                }
                return Some((p, EstimateBasis::CompoundJoint));
            }
            let density = match id {
                Some(value) => equality_fraction(ids, value)?.0,
                None => (1. - rn) / ids.distinct.filter(|n| n.is_finite() && *n >= 1.)?,
            };
            return Some((marginal? * density, EstimateBasis::CompoundIndependent));
        }
        if let StagePredicate::IndexRange(field, _, bounds) = predicate {
            return Some((
                between::fraction(self.column(field)?, bounds)?,
                EstimateBasis::Between,
            ));
        }
        if let StagePredicate::LookupEquality(field) = predicate {
            let col = self.column(field)?;
            let n = col.distinct?;
            let mass = 1. - col.null_fraction.or(col.not_null.then_some(0.))?;
            return (n.is_finite() && n >= 1. && (0. ..=1.).contains(&mass))
                .then_some((mass / n, EstimateBasis::LookupDensity));
        }
        if let StagePredicate::ReferenceFilter {
            lookup: Some(l), ..
        } = predicate
        {
            return Some((
                self.lookup_fraction(l).ok()?,
                EstimateBasis::ReferenceFilter,
            ));
        }
        let StagePredicate::Compare(field, op, operand) = predicate else {
            return None;
        };
        let col = self.column(field);

        // Normalized equality uses all equivalent spellings; ordinary keys use storage order.
        match operand {
            StageOperand::Value {
                value: Some(value), ..
            } if field.trimmed_text_equality && op == "=" => trimmed_fraction(col?, value),
            StageOperand::Value {
                value: Some(value), ..
            } if field.direct_key => match op.as_str() {
                "=" => equality_fraction(col?, value),
                // Strict inequality rejects SQL NULL as well as the equal population.
                "<>" => {
                    let col = col?;
                    let non_null = 1. - col.null_fraction?;
                    if !(0. ..=1.).contains(&non_null) {
                        return None;
                    }
                    if non_null == 0. {
                        return Some((0., EstimateBasis::Empty));
                    }
                    let (equal, basis) = equality_fraction(col, value)?;
                    (0. ..=non_null)
                        .contains(&equal)
                        .then_some((non_null - equal, basis))
                }
                "<" | "<=" | ">" | ">=" => range_fraction(col?, op, value),
                _ => None,
            },
            StageOperand::Field(other)
                if field.direct_key && op == "=" && field.occurrence != other.occurrence =>
            {
                // Both join keys must be non-null; use the larger distinct population.
                let right = self.column(other);
                if col.is_some_and(|c| c.null_fraction == Some(1.))
                    || right.is_some_and(|c| c.null_fraction == Some(1.))
                {
                    return Some((0., EstimateBasis::UniformJoinKeys));
                }
                let (col, right) = (col?, right?);
                Some((
                    (1. - col.null_fraction.unwrap_or(0.))
                        * (1. - right.null_fraction.unwrap_or(0.))
                        / col.distinct?.max(right.distinct?).max(1.),
                    EstimateBasis::UniformJoinKeys,
                ))
            }
            _ => None,
        }
    }

    /// Index relevant catalog densities by the positions of their equality predicates.
    fn joint_densities(&self, terms: &[&StagePredicate]) -> BTreeMap<Vec<usize>, f64> {
        // Only direct equalities on the same occurrence can use a joint distinct count.
        let mut keys = BTreeMap::<usize, BTreeMap<&str, usize>>::new();
        for (i, term) in terms.iter().enumerate() {
            if let StagePredicate::Compare(f, op, StageOperand::Value { value: Some(_), .. }) = term
                && f.direct_key
                && op == "="
                && let [column] = f.columns.as_slice()
            {
                keys.entry(f.occurrence).or_default().insert(column, i);
            }
        }

        // Match measured column sets independent of catalog or predicate order.
        let mut densities = BTreeMap::new();
        for (occurrence, columns) in keys {
            let Some((source, _)) = self.sources.get(&occurrence) else {
                continue;
            };
            let Some(table) = source
                .storage
                .first()
                .filter(|_| source.direct)
                .and_then(|t| self.catalog.get(t))
            else {
                continue;
            };
            for (group, ndv) in &table.joint_distinct {
                if group.len() < 2 || !ndv.is_finite() || *ndv < 1. {
                    continue;
                }
                let positions: Option<Vec<_>> = group
                    .iter()
                    .map(|c| columns.get(c.as_str()).copied())
                    .collect();
                if let Some(mut positions) = positions {
                    positions.sort_unstable();
                    densities.insert(positions, 1. / ndv);
                }
            }
        }
        densities
    }

    /// Estimate conjunctions subject to the known bounds of less restrictive predicates.
    pub(super) fn factor(&self, terms: &[&StagePredicate]) -> Option<(f64, EstimateBasis)> {
        if let [term] = terms {
            return self.selectivity(term);
        }

        // Independence is supported only across distinct columns with usable evidence.
        let mut seen = BTreeSet::new();
        let mut marginals = Vec::new();
        for term in terms {
            let f = match term {
                StagePredicate::Compare(f, _, _)
                | StagePredicate::CompoundEquality(f, ..)
                | StagePredicate::IndexRange(f, ..)
                | StagePredicate::LookupEquality(f) => f,
                StagePredicate::ReferenceFilter {
                    lookup: Some(l), ..
                } => &l.key,
                _ => return None,
            };
            if !seen.insert((f.occurrence, &f.columns)) {
                return None;
            }
            marginals.push(
                self.selectivity(term)
                    .map(|(fraction, _)| fraction.clamp(0., 1.)),
            );
        }

        // Use the joint estimate for the full set, or independence when it is unmeasured.
        let densities = self.joint_densities(terms);
        let full: Vec<_> = (0..terms.len()).collect();
        let (estimate, basis) = if let Some(&density) = densities.get(&full) {
            (density, EstimateBasis::JointDistinct)
        } else {
            (
                marginals.iter().copied().product::<Option<f64>>()?,
                EstimateBasis::Independent,
            )
        };
        let mut bound = densities.values().copied().fold(1., f64::min);
        if basis == EstimateBasis::JointDistinct {
            bound = bound.min(marginal_bound(&marginals, &densities));
        }
        Some(if bound < estimate {
            (bound, EstimateBasis::ConjunctBound)
        } else {
            (estimate, basis)
        })
    }
}

/// Find the tightest independence estimate among subsets without their own joint density.
fn marginal_bound(marginals: &[Option<f64>], densities: &BTreeMap<Vec<usize>, f64>) -> f64 {
    // Removing a term can only increase a product of fractions. Descend only through
    // measured sets, whose joint densities have already been applied as separate bounds.
    let known: Vec<_> = (0..marginals.len())
        .filter(|&i| marginals[i].is_some())
        .collect();
    let mut pending = vec![known];
    let mut seen = BTreeSet::new();
    let mut bound = 1.0_f64;
    while let Some(set) = pending.pop() {
        if !seen.insert(set.clone()) {
            continue;
        }
        if densities.contains_key(&set) {
            for i in 0..set.len() {
                let mut subset = set.clone();
                subset.remove(i);
                pending.push(subset);
            }
        } else {
            bound = bound.min(set.iter().filter_map(|&i| marginals[i]).product());
        }
    }
    bound
}
