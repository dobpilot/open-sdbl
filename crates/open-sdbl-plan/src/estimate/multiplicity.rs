//! Structural bounds for the nullable side of a one-sided outer join.
use super::{EstimateBasis, StageOutput};
use crate::{Context, flatten};
use open_sdbl::query::analysis::{StageOperand, StageOperation, StagePredicate};

/// Evidence that survives selection independently of estimated row counts.
#[derive(Clone, Copy)]
pub(super) enum Multiplicity {
    /// Each row belongs to a distinct row of this direct occurrence.
    Direct(usize),
    /// Rank-one rows from one physical information register.
    Slice(usize),
    /// The entire input has at most one row.
    Singleton,
    /// No surviving bound on repetition.
    Unknown,
}

impl Multiplicity {
    /// Carry uniqueness only across operations that cannot duplicate input rows.
    pub(super) fn after(op: &StageOperation, left: Option<&StageOutput>) -> Self {
        use StageOperation::*;
        // A statistical estimate near one does not constrain the actual population.
        let prior = left.map_or(Self::Unknown, |input| input.multiplicity);
        match op {
            Constant | Limit(0..=1) => Self::Singleton,
            Aggregate(keys) if keys.is_empty() => Self::Singleton,
            Source(source) if source.direct => Self::Direct(source.occurrence),
            Source(source) if source.slice_key.is_some() => Self::Slice(source.occurrence),
            Source(_) if matches!(prior, Self::Singleton) => prior,
            Project | Sort | Filter(_) | SeparationFilter(_) | Limit(_) | Distinct
            | DistinctField(_) | DistinctFields(_) => prior,
            _ => Self::Unknown,
        }
    }
}

impl Context<'_> {
    /// Distinguish an enforced match bound from estimated slice uniqueness.
    pub(super) fn lookup_basis(
        &self,
        input: &StageOutput,
        predicate: Option<&StagePredicate>,
    ) -> Option<EstimateBasis> {
        // A singleton needs no condition. A direct input needs a complete enforced key.
        let occurrence = match input.multiplicity {
            Multiplicity::Singleton => return Some(EstimateBasis::PreservedJoin),
            Multiplicity::Slice(_) if input.estimate.rows == Some(0.) => {
                return Some(EstimateBasis::EmptySliceLookup);
            }
            Multiplicity::Slice(id) => return self.slice_basis(id, predicate),
            Multiplicity::Unknown => return None,
            Multiplicity::Direct(id) => id,
        };
        let table = self
            .sources
            .get(&occurrence)
            .and_then(|(source, _)| source.storage.first())
            .and_then(|name| self.catalog.get(name))?;

        // A direct field may be fixed by a previous filter or a cross-source equality.
        let mut terms = Vec::new();
        if let Some(condition) = predicate {
            flatten(condition, &mut terms);
        }
        let bound = |column: &str| {
            input.fixed.contains_column(occurrence, column)
                || join_binds(&terms, occurrence, column)
        };
        // A prefix, an included column or a filtered index cannot prove uniqueness.
        table
            .indexes
            .iter()
            .any(|index| {
                index.unique
                    && index.usable
                    && !index.conditional
                    && !index.keys.is_empty()
                    && index.keys.iter().all(|key| bound(key))
            })
            .then_some(EstimateBasis::PreservedJoin)
    }
}

/// Test whether every matching pair binds this column to the opposite input.
pub(super) fn join_binds(terms: &[&StagePredicate], occurrence: usize, column: &str) -> bool {
    terms.iter().any(|term| {
        // Only the identifier and reference type appear in the rendered equality.
        if let StagePredicate::ReferenceJoin {
            compound,
            fixed,
            identifier,
            type_column,
        } = term
        {
            return compound.occurrence != fixed.occurrence
                && ((compound.occurrence == occurrence
                    && (identifier == column || type_column == column))
                    || (fixed.occurrence == occurrence
                        && matches!(fixed.columns.as_slice(), [name] if name == column)));
        }
        let StagePredicate::Compare(a, op, StageOperand::Field(b)) = term else {
            return false;
        };
        if op != "="
            || !a.direct_key
            || !b.direct_key
            || a.trimmed_text_equality
            || b.trimmed_text_equality
            || a.occurrence == b.occurrence
        {
            return false;
        }
        [a, b.as_ref()].iter().any(|field| {
            field.occurrence == occurrence
                && matches!(field.columns.as_slice(), [name] if name == column)
        })
    })
}
