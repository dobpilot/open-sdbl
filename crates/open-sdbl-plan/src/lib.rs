//! Offline analysis of compiler-resolved SDBL stages and estimated database plans.
//!
//! Call [`analyze`] with a resolved graph and a catalog snapshot. Its stage indexes
//! refer to the input graph. Decode optional provider evidence through [`physical`].
#![warn(missing_docs)]

mod advice;
mod catalog;
mod constraints;
mod decimal;
mod estimate;
mod frequency;
pub mod labels;
pub mod physical;
mod selectivity;

pub use advice::{AccessCost, CandidateCoverage, IndexFinding, KeyColumn, KeyKind, SearchRole};
pub use catalog::{Catalog, ColumnFacts, IndexFacts, PostgresCosts, TableFacts, ValueOrder};
pub use estimate::{EstimateBasis, StageEstimate, slice_lookup_key};
use open_sdbl::query::analysis::{
    QueryStages, StageField, StageOperation, StagePredicate, StageSource,
};
use std::collections::BTreeMap;

/// Standalone estimate of one filter term, without literal or bound values.
pub struct PredicateEstimate {
    /// Logical field path and operation, with the operand redacted.
    pub condition: String,
    /// Fraction of the underlying population satisfying the term in isolation.
    pub fraction: Option<f64>,
    /// Statistical source or assumption for the marginal estimate.
    pub basis: EstimateBasis,
}

/// Recommendations and cardinalities for one batch in compiler stage order.
pub struct Analysis {
    /// Output estimate at each logical stage.
    pub estimates: Vec<StageEstimate>,
    /// Value-free explanations of filter terms and join selectivity by stage.
    pub filter_details: BTreeMap<usize, Vec<String>>,
    /// Marginal predicate estimates. The stage estimate accounts for combinations.
    pub predicates: BTreeMap<usize, Vec<PredicateEstimate>>,
    /// Structured index findings grouped by source stage.
    pub findings: BTreeMap<usize, Vec<IndexFinding>>,
}

/// Estimate stage outputs and identify usable index prefixes from one catalog snapshot.
///
/// # Examples
///
/// A query without a FROM clause emits one constant row, even with an empty catalog.
///
/// ```
/// use open_sdbl::query::analysis::{QueryStage, QueryStages, StageOperation};
/// use open_sdbl_plan::{analyze, Catalog, EstimateBasis};
///
/// let query = QueryStages {
///     stages: vec![QueryStage { operation: StageOperation::Constant, inputs: vec![] }],
///     roots: vec![("result".into(), 0)],
///     ..Default::default()
/// };
/// let result = analyze(&query, &Catalog::new());
/// assert_eq!(result.estimates[0].rows, Some(1.0));
/// assert_eq!(result.estimates[0].basis, EstimateBasis::Constant);
/// ```
pub fn analyze(graph: &QueryStages, catalog: &Catalog) -> Analysis {
    // Resolve each field occurrence to its source and storage statistics once per batch.
    let sources = graph
        .stages
        .iter()
        .enumerate()
        .filter_map(|(id, s)| match &s.operation {
            StageOperation::Source(src) => Some((src.occurrence, (src, id))),
            _ => None,
        })
        .collect();
    let mut ctx = Context {
        sources,
        catalog,
        projected: BTreeMap::new(),
    };

    // Estimate projected domains before comparing index prefixes.
    let mut filter_details = BTreeMap::new();
    let estimates = ctx.estimates(graph, &mut filter_details);
    let predicates = graph
        .stages
        .iter()
        .enumerate()
        .filter_map(|(id, stage)| {
            let StageOperation::Filter(predicate) = &stage.operation else {
                return None;
            };
            let mut terms = Vec::new();
            ctx.predicate_estimates(predicate, &mut terms);
            Some((id, terms))
        })
        .collect();
    Analysis {
        estimates,
        predicates,
        findings: ctx.findings(graph),
        filter_details,
    }
}

/// Only marginal diversity and null rates survive a simple derived projection.
struct ProjectedDomain {
    rows: f64,
    columns: BTreeMap<String, ColumnFacts>,
}

/// Resolve storage facts within this graph and catalog snapshot.
struct Context<'a> {
    projected: BTreeMap<usize, ProjectedDomain>,
    sources: BTreeMap<usize, (&'a StageSource, usize)>,
    catalog: &'a Catalog,
}
impl Context<'_> {
    fn projected_column(&self, f: &StageField) -> Option<&ColumnFacts> {
        let [column] = f.columns.as_slice() else {
            return None;
        };
        self.projected.get(&f.occurrence)?.columns.get(column)
    }

    /// Locate statistics for a direct, single-column field.
    fn column(&self, f: &StageField) -> Option<&ColumnFacts> {
        let (s, _) = self.sources.get(&f.occurrence)?;
        if !s.direct {
            return None;
        }
        let [column] = f.columns.as_slice() else {
            return None;
        };
        self.catalog.get(s.storage.first()?)?.columns.get(column)
    }
}

/// Collect conjunctive terms while retaining each disjunction as a single branch.
fn flatten<'a>(p: &'a StagePredicate, terms: &mut Vec<&'a StagePredicate>) {
    if let StagePredicate::And(a, b) = p {
        flatten(a, terms);
        flatten(b, terms);
    } else {
        terms.push(p);
    }
}
