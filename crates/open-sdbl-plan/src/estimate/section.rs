//! Cardinality of a separately rendered section read over selected owner keys.
use super::{Multiplicity, StageOutput};
use crate::Context;

impl Context<'_> {
    /// Use the section population only when the owner set appears complete.
    pub(super) fn section_rows(&self, section: &StageOutput, owners: &StageOutput) -> Option<f64> {
        // A join can repeat owners and omit others even if the total row count agrees.
        let Multiplicity::Direct(owner_id) = owners.multiplicity else {
            return None;
        };
        let section_id = section.base_occurrence?;
        let (owner, _) = self.sources.get(&owner_id)?;
        let (part, _) = self.sources.get(&section_id)?;
        let ([owner_table], [part_table]) = (owner.storage.as_slice(), part.storage.as_slice())
        else {
            return None;
        };

        // Compiler provenance links a section to its object independently of SQL aliases.
        if owner.object? != part.object? || owner_table == part_table || owner.restricted {
            return None;
        }

        // An unrestricted read preserves all owner keys without needing an owner count.
        // For a filtered read, compare against the original table before session separation.
        if owners.base_occurrence != Some(owner_id) {
            let total = self.catalog.get(owner_table)?.rows?;
            if total <= 0. || owners.estimate.rows? != total {
                return None;
            }
        }
        section.estimate.rows
    }
}
