//! Sum independently filtered base and extension tables.
use crate::Context;
use open_sdbl::query::analysis::StageSource;

impl Context<'_> {
    /// Require complete compiler evidence and a usable population for every branch.
    pub(super) fn extension_rows(&self, source: &StageSource) -> Option<f64> {
        // The compiler lists unique physical tables and branches in the same sorted order.
        if source.restricted
            || source.storage.len() < 2
            || source.extension_branches.len() != source.storage.len()
            || source.storage.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return None;
        }
        // Keep missing evidence distinct from a measured zero, including on the last branch.
        source
            .storage
            .iter()
            .zip(&source.extension_branches)
            .try_fold(0., |total, (name, branch)| {
                if name != &branch.table {
                    return None;
                }
                let (rows, _) =
                    super::filtered_population(self.catalog.get(name)?, &branch.equalities)?;
                let sum = total + rows;
                sum.is_finite().then_some(sum)
            })
    }
}
