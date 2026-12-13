//! Estimate a register's retained dimensions over its eligible movement rows.
use super::{Context, EstimateBasis};
use crate::TableFacts;
use open_sdbl::query::analysis::{MovementGroups, StageSource};
use std::collections::BTreeSet;

impl Context<'_> {
    /// Apply activity and session filters before capping the group count.
    pub(super) fn movement_estimate(&self, source: &StageSource) -> Option<(f64, EstimateBasis)> {
        // Require one compiler-attested movement relation with no residual restrictions.
        let groups = source.movement_groups.as_deref()?;
        let [name] = source.storage.as_slice() else {
            return None;
        };
        if source.restricted
            || (groups.dimensions.is_empty() && groups.recorder.is_empty())
            || groups.equalities.is_empty()
        {
            return None;
        }
        let table = self.catalog.get(name)?;
        let (rows, fixed) = super::filtered_population(table, &groups.equalities)?;
        if rows == 0. {
            return Some((0., EstimateBasis::Empty));
        }

        // A unique movement key prevents any two eligible rows from coalescing.
        let keys = groups
            .dimensions
            .iter()
            .flatten()
            .chain(&groups.recorder)
            .filter(|column| !fixed.contains(column.as_str()))
            .cloned()
            .collect::<BTreeSet<_>>();
        if table.indexes.iter().any(|index| {
            index.usable
                && index.unique
                && !index.conditional
                && !index.keys.is_empty()
                && index.keys.iter().all(|column| {
                    fixed.contains(column.as_str())
                        || (keys.contains(column)
                            && table
                                .columns
                                .get(column)
                                .is_some_and(|f| f.null_fraction == Some(0.)))
                })
        }) {
            return Some((rows, EstimateBasis::MovementUnique));
        }
        let (count, basis) = group_count(table, groups, &fixed, keys)?;
        Some((rows.min(count), basis))
    }
}

/// Prefer complete evidence and combine only non-overlapping domains.
fn group_count(
    table: &TableFacts,
    groups: &MovementGroups,
    fixed: &BTreeSet<&str>,
    keys: BTreeSet<String>,
) -> Option<(f64, EstimateBasis)> {
    // Measured joint diversity can exist without individual histograms.
    let all = keys.into_iter().collect::<Vec<_>>();
    let full = table.joint_distinct.get(&all);
    if all.len() > 1
        && !groups.derived_period
        && let Some(&count) = full
    {
        return joint_count(count);
    }

    // A wide key may fit a measured joint domain once constant members are removed.
    let reduced = table.varying_movement_key(&all);
    // A subset of an existing key cannot supply its missing calendar level.
    if full.is_none()
        && reduced.len() > 1
        && reduced.len() < all.len()
        && let Some(&count) = table.joint_distinct.get(&reduced)
    {
        let basis = if groups.derived_period {
            EstimateBasis::MovementReducedRecorder
        } else {
            EstimateBasis::MovementReduced
        };
        return Some((joint_count(count)?.0, basis));
    }

    // Drop constants and repeated keys while keeping composite dimensions intact.
    let mut varying = BTreeSet::new();
    let mut domains = Vec::new();
    for field in &groups.dimensions {
        if field.is_empty() {
            return None;
        }
        let mut columns = Vec::new();
        for column in field {
            if fixed.contains(column.as_str()) || varying.contains(column) {
                continue;
            }
            // Joint statistics can still cover a column without marginal evidence.
            let count = diversity(table, column);
            if count != Some(1.) {
                varying.insert(column.clone());
                columns.push((column.as_str(), count));
            }
        }
        if !columns.is_empty() {
            domains.push(columns);
        }
    }

    // A recorder and its period form a single correlated domain.
    let (dimensions, basis) = dimension_product(table, &varying, &domains)?;
    if groups.recorder.is_empty() {
        return Some((dimensions, basis));
    }
    let recorders = recorder_count(table, &groups.recorder)?;
    Some((recorders * dimensions, EstimateBasis::MovementRecorder))
}

/// Estimate one correlated recorder key, including any raw period in that key.
fn recorder_count(table: &TableFacts, columns: &[String]) -> Option<f64> {
    let mut keys = columns.to_vec();
    keys.sort();
    if let Some(&count) = table.joint_distinct.get(&keys) {
        return Some(joint_count(count)?.0);
    }
    // Use the largest marginal instead of multiplying date, type and identity counts.
    keys.iter()
        .try_fold(1_f64, |n, key| Some(n.max(diversity(table, key)?)))
}

/// Combine complete logical dimensions using disjoint joint counts when available.
fn dimension_product(
    table: &TableFacts,
    varying: &BTreeSet<String>,
    domains: &[Vec<(&str, Option<f64>)>],
) -> Option<(f64, EstimateBasis)> {
    let mut factor = 1.;
    let mut basis = EstimateBasis::MovementGroups;
    // Prefer larger measured subsets. Catalog order resolves ties reproducibly.
    let mut subsets = table
        .joint_distinct
        .iter()
        .filter(|(keys, _)| keys.len() > 1 && keys.iter().all(|name| varying.contains(name)))
        .collect::<Vec<_>>();
    subsets.sort_by_key(|(keys, _)| std::cmp::Reverse(keys.len()));
    let mut covered = BTreeSet::new();
    for (keys, &count) in subsets {
        // Never split a composite key between a joint estimate and a marginal.
        let contains = |name: &str| keys.iter().any(|key| key == name);
        if keys.iter().any(|name| covered.contains(name.as_str()))
            || domains.iter().any(|domain| {
                domain.iter().any(|(name, _)| contains(name))
                    && !domain.iter().all(|(name, _)| contains(name))
            })
        {
            continue;
        }
        factor *= joint_count(count)?.0;
        covered.extend(keys.iter().map(String::as_str));
        basis = EstimateBasis::MovementPartial;
    }

    // Only independent single-component dimensions can supply residual factors.
    for domain in domains {
        if covered.contains(domain[0].0) {
            continue;
        }
        let [(_, count)] = domain.as_slice() else {
            return None;
        };
        factor *= (*count)?;
    }
    Some((factor, basis))
}

/// Include a NULL group if observed and reject incomplete marginal evidence.
fn diversity(table: &TableFacts, name: &str) -> Option<f64> {
    let facts = table.columns.get(name)?;
    let nulls = facts.null_fraction.filter(|n| (0. ..=1.).contains(n))?;
    if nulls == 1. {
        return Some(1.);
    }
    let count = facts.distinct.filter(|n| n.is_finite() && *n > 0.)?;
    // PostgreSQL may encode one distinct value as a float4 fraction of table rows.
    if nulls == 0. && (count - 1.).abs() <= f64::from(f32::EPSILON) {
        return Some(1.);
    }
    if count < 1. {
        return None;
    }
    Some(count + f64::from(nulls > 0.))
}

/// Reject a missing or invalid joint population on a nonempty input.
fn joint_count(count: f64) -> Option<(f64, EstimateBasis)> {
    (count.is_finite() && count >= 1.).then_some((count, EstimateBasis::MovementJoint))
}

impl TableFacts {
    /// Keep varying and unknown members of a canonical movement grouping key.
    pub fn varying_movement_key(&self, keys: &[String]) -> Vec<String> {
        // A missing distribution cannot justify removing part of a composite dimension.
        keys.iter()
            .filter(|name| diversity(self, name) != Some(1.))
            .cloned()
            .collect()
    }
}
