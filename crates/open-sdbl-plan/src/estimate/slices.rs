//! Evaluate ties within the ranking window of a register slice.
use super::{EstimateBasis, multiplicity::join_binds};
use crate::{Context, flatten};
use open_sdbl::query::analysis::{StagePredicate, StageSource};

/// Return the statistics key when a join can reach only one slice partition.
pub fn slice_lookup_key(
    source: &StageSource,
    predicate: Option<&StagePredicate>,
) -> Option<Vec<String>> {
    let slice = source.slice_key.as_ref()?;
    if source.direct || source.storage.len() != 1 {
        return None;
    }
    // A partition dimension must be fixed either before ranking or by the join.
    let mut terms = Vec::new();
    if let Some(condition) = predicate {
        flatten(condition, &mut terms);
    }
    if !slice
        .partition
        .iter()
        .all(|key| slice.fixed.contains(key) || join_binds(&terms, source.occurrence, key))
    {
        return None;
    }
    // Joint counts use the same canonical ordering as the database adapters.
    let mut keys = slice.partition.clone();
    keys.push(slice.period.clone());
    keys.sort();
    keys.dedup();
    Some(keys)
}

impl Context<'_> {
    /// Rank one may contain ties. Check the enforced key before considering statistics.
    pub(super) fn slice_basis(
        &self,
        id: usize,
        predicate: Option<&StagePredicate>,
    ) -> Option<EstimateBasis> {
        let (source, _) = self.sources.get(&id)?;
        let slice = source.slice_key.as_ref()?;
        let keys = slice_lookup_key(source, predicate)?;
        let table = self.catalog.get(&source.storage[0])?;
        if table.unique_slice_key(&keys, &slice.period) {
            return Some(EstimateBasis::PreservedJoin);
        }
        // Statistics cannot establish a singleton for a subsequent join.
        let rows = table.rows.filter(|n| n.is_finite() && *n > 0.)?;
        let distinct = match keys.as_slice() {
            [key] => {
                let col = table.columns.get(key)?;
                col.distinct? + f64::from(col.null_fraction? > 0.)
            }
            _ => *table.joint_distinct.get(&keys)?,
        };
        (distinct == rows).then_some(EstimateBasis::SliceLookup)
    }
}

impl crate::TableFacts {
    /// Check the enforced key for a fully bound slice partition and its ranking period.
    pub fn unique_slice_key(&self, keys: &[String], period: &str) -> bool {
        // Matched partition members are non-null by strict equality. The period may be NULL.
        self.indexes.iter().any(|index| {
            index.usable
                && index.unique
                && !index.conditional
                && !index.keys.is_empty()
                && index.keys.iter().all(|key| {
                    keys.contains(key)
                        && (key != period || self.columns.get(key).is_some_and(|c| c.not_null))
                })
        })
    }
}
