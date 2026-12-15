//! Cardinality propagation through the resolved stage graph.
mod extensions;
mod having;
mod join;
mod movements;
mod multiplicity;
mod section;
mod slices;
use multiplicity::Multiplicity;
pub use slices::slice_lookup_key;

use crate::{
    Context,
    constraints::{FixedValues, branches, filter_chain, filter_predicate},
};
use open_sdbl::query::analysis::*;

/// Evidence or assumption used to compute a stage cardinality.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum EstimateBasis {
    /// Joint density of a type and identifier pair.
    CompoundJoint,
    /// Separate marginal distributions for type and identifier.
    CompoundIndependent,
    /// Calendar buckets bounded by a direct inclusive range.
    MonthGroups,
    /// Inclusive range using histogram buckets and frequent values.
    Between,
    /// Uniform density assuming the metadata lookup produces an existing key.
    LookupDensity,
    /// Joint tuple count capped by the number of input rows.
    JointGroups,
    /// Uniform key overlap with projected subquery keys.
    ProjectedJoin,
    /// Zero frequencies propagated through an aggregate with uniform group sizes.
    AggregateZero,
    /// COUNT(*) comparison determined by group emptiness.
    CountZero,
    /// Input estimate without further evidence.
    Input,
    /// Summed frequencies of values equal under trailing-space normalization.
    TrimmedFrequency,
    /// Residual uniform density after trailing-space normalization.
    TrimmedUniform,
    /// Uniform join keys with the smaller distinct domain assumed to occur in the larger.
    UniformJoinKeys,
    /// Normalized target value frequency with uniformly distributed reference keys.
    ReferenceFilter,
    /// Matching pairs and participating rows derived from complete numeric key frequencies.
    JoinFrequencies,
    /// A fixed numeric join key and the participating input rows for that value.
    FixedJoinKey,
    /// Observed frequency of the bound value.
    Frequency,
    /// Uniform density over eligible distinct values.
    Uniform,
    /// Histogram and frequent-value range mass.
    Range,
    /// Joint density over a measured set of equality columns.
    JointDistinct,
    /// A less restrictive predicate bounds the conjunction estimate.
    ConjunctBound,
    /// Product of independent predicate selectivities.
    Independent,
    /// Session restriction embedded in a join.
    EmbeddedSessionFilter,
    /// Base table cardinality.
    Table,
    /// Sum of ordinary extension branches after independent session filters.
    ExtensionUnion,
    /// Unknown output of an expanded source.
    Expansion,
    /// Retained movement dimensions estimated with independent group counts.
    MovementGroups,
    /// Retained movement dimensions covered by a joint distinct count.
    MovementJoint,
    /// Joint counts for disjoint subsets combined under independence.
    MovementPartial,
    /// Joint diversity after dropping estimated single-value members.
    MovementReduced,
    /// Reduced joint diversity with recorder-determined calendar levels.
    MovementReducedRecorder,
    /// Recorder identity is assumed to determine its type and period.
    MovementRecorder,
    /// Retained and fixed columns cover a non-null enforced unique key.
    MovementUnique,
    /// Single constant row.
    Constant,
    /// Cardinality bounded by a row limit.
    Limit,
    /// Incompatible constraints exclude every input row.
    Contradiction,
    /// Zero output established by an empty input.
    Empty,
    /// Insufficient input statistics.
    Unknown,
    /// Join estimate with the appropriate outer-row bound.
    Join,
    /// The nullable input cannot multiply rows of the preserved input.
    PreservedJoin,
    /// An estimated empty register cannot supply a matching slice row.
    EmptySliceLookup,
    /// Estimated partition and period diversity suggests no rank-one ties.
    SliceLookup,
    /// Identifier diversity suggests one match per reference without proving uniqueness.
    ReferenceLookup,
    /// One output row for an aggregate without grouping keys.
    ScalarAggregate,
    /// Group count derived from available key statistics and fixed values.
    Groups,
    /// All grouping keys are fixed by prior equalities.
    FixedGroups,
    /// Sum of the inputs of a duplicate-preserving union.
    UnionAll,
    /// Empty input section or empty set of owners.
    EmptySection,
    /// All section rows are assumed to belong to the selected owner population.
    SectionOwners,
}

/// Output cardinality and its statistical basis at one logical stage.
#[derive(Debug)]
pub struct StageEstimate {
    /// Estimated rows per invocation, or unknown when evidence is insufficient.
    pub rows: Option<f64>,
    /// Origin or assumption used to estimate this stage.
    pub basis: EstimateBasis,
    /// Unrestricted base count when the session filter is embedded in a join.
    pub base_rows_before_filter: Option<f64>,
}
impl StageEstimate {
    /// Discard unusable numeric results while preserving the calculation basis.
    fn new(rows: Option<f64>, basis: EstimateBasis) -> Self {
        Self {
            rows: rows.filter(|n| n.is_finite() && *n >= 0.),
            basis,
            base_rows_before_filter: None,
        }
    }
}

/// Facts available on the output of one logical stage.
struct StageOutput<'a> {
    estimate: StageEstimate,
    fixed: FixedValues<'a>,
    multiplicity: Multiplicity,
    /// Source occurrence whose complete source population survives at this stage.
    base_occurrence: Option<usize>,
}

impl Context<'_> {
    /// Estimate each stage from the already evaluated inputs of the compiler graph.
    pub(super) fn estimates(
        &mut self,
        graph: &QueryStages,
        details: &mut std::collections::BTreeMap<usize, Vec<String>>,
    ) -> Vec<StageEstimate> {
        // Keep facts on each output so shared inputs remain available to every branch.
        let mut outputs = Vec::with_capacity(graph.stages.len());
        for (id, stage) in graph.stages.iter().enumerate() {
            // Evaluate consecutive selections over the same base population and joint statistics.
            let (left, filters) = if filter_predicate(&stage.operation).is_some() {
                filter_chain(graph, id)
            } else {
                (stage.inputs.first().copied(), Vec::new())
            };
            let mut output = self.stage_output(
                &stage.operation,
                left.and_then(|id| outputs.get(id)),
                stage.inputs.get(1).and_then(|id| outputs.get(*id)),
                &filters,
            );
            if let StageOperation::MonthlyAggregate(keys, months) = &stage.operation
                && let Some(parent) = left
                && let Some(input) = outputs.get(parent)
                && let Some(rows) = input.estimate.rows
            {
                let (base, conditions) = filter_chain(graph, parent);
                let mut terms = Vec::new();
                for term in conditions {
                    crate::flatten(term, &mut terms);
                }
                let join =
                    base.and_then(|i| graph.stages.get(i))
                        .and_then(|s| match &s.operation {
                            StageOperation::Join(
                                kind,
                                Some(StagePredicate::Compare(a, op, StageOperand::Field(b))),
                            ) if kind == "Inner" && op == "=" => Some((a, b.as_ref())),
                            _ => None,
                        });
                let result = self.month_groups(rows, keys, months, &input.fixed, &terms, join);
                output.estimate = StageEstimate::new(
                    result,
                    if result.is_some() {
                        EstimateBasis::MonthGroups
                    } else {
                        EstimateBasis::Unknown
                    },
                );
            }
            if let StageOperation::Filter(predicate) = &stage.operation {
                let mut lines = Vec::new();
                if let [parent] = stage.inputs.as_slice()
                    && let Some(group) = graph.stages.get(*parent)
                    && let Some(scalar) = match &group.operation {
                        StageOperation::Aggregate(keys) => Some(keys.is_empty()),
                        StageOperation::MonthlyAggregate(..) => Some(false),
                        _ => None,
                    }
                    && let Some(groups) = outputs.get(*parent)
                    && let Some(estimate) = self.having_estimate(
                        predicate,
                        scalar,
                        group
                            .inputs
                            .first()
                            .and_then(|i| outputs.get(*i))
                            .and_then(|o| o.estimate.rows),
                        groups.estimate.rows,
                        &mut lines,
                    )
                {
                    output.estimate = estimate;
                } else {
                    self.describe_filter(predicate, "Condition", &mut lines);
                }
                details.insert(id, lines);
            }
            if let StageOperation::Source(source) = &stage.operation
                && !source.projected.is_empty()
                && !source.direct
                && !source.restricted
                && let [parent] = stage.inputs.as_slice()
                && let Some(rows) = output.estimate.rows
            {
                let unique = matches!(
                    graph.stages[*parent].operation,
                    StageOperation::DistinctField(_)
                );
                self.record_projection(source, rows, &outputs[*parent].fixed, unique);
                output.base_occurrence = Some(source.occurrence);
            }
            if output.estimate.basis == EstimateBasis::ProjectedJoin
                && let StageOperation::Join(kind, _) = &stage.operation
                && kind == "Inner"
                && let [a, b] = stage.inputs.as_slice()
                && let (Some(pairs), Some(x), Some(y)) = (
                    output.estimate.rows,
                    outputs[*a].estimate.rows,
                    outputs[*b].estimate.rows,
                )
            {
                details.insert(
                    id,
                    vec![format!(
                        "Join pair selectivity {:.8}%",
                        pairs / x / y * 100.
                    )],
                );
            }
            outputs.push(output);
        }
        outputs.into_iter().map(|output| output.estimate).collect()
    }

    /// Apply the row semantics of one stage to its inputs.
    fn stage_output<'a>(
        &self,
        op: &'a StageOperation,
        left: Option<&StageOutput<'a>>,
        right: Option<&StageOutput<'a>>,
        filters: &[&'a StagePredicate],
    ) -> StageOutput<'a> {
        use StageOperation::*;

        // Only row-preserving or row-removing operations inherit the left constraints directly.
        let rows = left.and_then(|out| out.estimate.rows);
        let right_rows = right.and_then(|out| out.estimate.rows);
        let inherited = left.map_or(EstimateBasis::Input, |out| out.estimate.basis);
        let input_fixed = || left.map(|out| out.fixed.clone()).unwrap_or_default();
        let mut fixed = FixedValues::default();
        let mut base_rows = None;
        let mut base_occurrence = None;
        let (rows, basis) = match op {
            // Start direct reads at the base population and report embedded restrictions separately.
            Source(source) if source.direct => {
                let base = source
                    .storage
                    .first()
                    .and_then(|t| self.catalog.get(t))
                    .and_then(|f| f.rows);
                if source.restricted {
                    base_rows = base;
                    (None, EstimateBasis::EmbeddedSessionFilter)
                } else {
                    base_occurrence = Some(source.occurrence);
                    (base, EstimateBasis::Table)
                }
            }
            Source(source) if left.is_some() && right.is_none() && !source.restricted => {
                (rows, inherited)
            }
            // A ranking window cannot emit rows from an empty register.
            Source(source)
                if source.slice_key.is_some()
                    && matches!(source.storage.as_slice(), [name] if self.catalog.get(name).and_then(|t| t.rows) == Some(0.)) =>
            {
                (Some(0.), EstimateBasis::Empty)
            }
            // A union preserves branch rows but cannot prove cross-branch uniqueness.
            Source(source) if !source.extension_branches.is_empty() => self
                .extension_rows(source)
                .map(|rows| (Some(rows), EstimateBasis::ExtensionUnion))
                .unwrap_or((None, EstimateBasis::Expansion)),
            // Grouping over eligible movements never exposes a direct table occurrence.
            Source(source) => self
                .movement_estimate(source)
                .map(|(count, basis)| (Some(count), basis))
                .unwrap_or((None, EstimateBasis::Expansion)),
            Constant => (Some(1.), EstimateBasis::Constant),

            // Carry established equalities through unary operations that preserve their meaning.
            Project | Sort | Limit(_) | Distinct => {
                fixed = input_fixed();
                match op {
                    Limit(n) => (
                        rows.map(|v| v.min(f64::from(*n)))
                            .or((*n == 0).then_some(0.)),
                        EstimateBasis::Limit,
                    ),
                    Distinct => (
                        if rows == Some(0.) { rows } else { None },
                        EstimateBasis::Unknown,
                    ),
                    _ => {
                        base_occurrence = left.and_then(|out| out.base_occurrence);
                        (rows, inherited)
                    }
                }
            }
            Filter(_) | SeparationFilter(_) => {
                let (estimate, constraints) =
                    self.filter_estimate(filters, rows, inherited, input_fixed());
                fixed = constraints;
                estimate
            }

            // Estimate pairs and preserved rows using the populations of both inputs.
            Join(kind, predicate) => {
                return self.join_output(kind, predicate.as_ref(), left, right);
            }

            // Scalar aggregates emit a row on empty input; keyed groups require input rows.
            Aggregate(keys) if keys.is_empty() => (Some(1.), EstimateBasis::ScalarAggregate),
            DistinctFields(fields) => {
                fixed = input_fixed();
                let keys = fields.iter().cloned().map(Some).collect::<Vec<_>>();
                fixed.keep_group_keys(&keys);
                if let Some(groups) = self.joint_groups(&keys, &fixed) {
                    (rows.map(|n| n.min(groups)), EstimateBasis::JointGroups)
                } else {
                    self.group_estimate(rows, &keys, &fixed)
                }
            }
            DistinctField(field) => {
                // Equality constraints on the projected key survive deduplication.
                fixed = input_fixed();
                let keys = [Some(field.as_ref().clone())];
                fixed.keep_group_keys(&keys);
                self.group_estimate(rows, &keys, &fixed)
            }
            MonthlyAggregate(keys, _) => {
                fixed = input_fixed();
                fixed.keep_group_keys(keys);
                (None, EstimateBasis::Unknown)
            }
            Aggregate(keys) => {
                fixed = input_fixed();
                fixed.keep_group_keys(keys);
                self.group_estimate(rows, keys, &fixed)
            }
            Union(true) => (
                rows.zip(right_rows).map(|(a, b)| a + b),
                EstimateBasis::UnionAll,
            ),
            Section if rows == Some(0.) || right_rows == Some(0.) => {
                (Some(0.), EstimateBasis::EmptySection)
            }
            // The nested SQL tests membership in the owner set, without duplicating rows.
            Section => match left
                .zip(right)
                .and_then(|(section, owners)| self.section_rows(section, owners))
            {
                Some(count) => (Some(count), EstimateBasis::SectionOwners),
                None => (None, EstimateBasis::Unknown),
            },
            Union(false) | Totals => (None, EstimateBasis::Unknown),
        };

        // Publish the estimate together with the constraints that survive this stage.
        let mut estimate = StageEstimate::new(rows, basis);
        estimate.base_rows_before_filter = base_rows;
        StageOutput {
            estimate,
            fixed,
            multiplicity: Multiplicity::after(op, left),
            base_occurrence,
        }
    }

    /// Estimate residual terms on viable branches and intersect their output guarantees.
    fn filter_estimate<'a>(
        &self,
        predicates: &[&'a StagePredicate],
        rows: Option<f64>,
        inherited: EstimateBasis,
        input: FixedValues<'a>,
    ) -> ((Option<f64>, EstimateBasis), FixedValues<'a>) {
        // A proven false conjunction cannot contribute rows to the disjunction.
        let mut viable = branches(predicates.iter().copied())
            .into_iter()
            .filter_map(|terms| {
                let mut fixed = input.clone();
                let residual = fixed.apply(self, &terms)?;
                Some((fixed, residual))
            });
        let Some((mut fixed, residual)) = viable.next() else {
            return ((Some(0.), EstimateBasis::Contradiction), input);
        };

        // Overlapping alternatives have unknown combined frequency, unless one accepts all input.
        let mut several = false;
        let mut accepts_all = residual.is_empty();
        for (other, terms) in viable {
            fixed.intersect(&other);
            accepts_all |= terms.is_empty();
            several = true;
        }
        let estimate = if rows == Some(0.) {
            (rows, EstimateBasis::Empty)
        } else if accepts_all {
            (rows, inherited)
        } else if several {
            (None, EstimateBasis::Unknown)
        } else if let Some((fraction, basis)) = self.factor(&residual) {
            (rows.map(|n| n * fraction), basis)
        } else {
            (None, EstimateBasis::Unknown)
        };
        (estimate, fixed)
    }

    /// Count calendar groups from mandatory bounds on this exact source occurrence.
    fn month_groups(
        &self,
        rows: f64,
        keys: &[Option<StageField>],
        months: &[StageField],
        fixed: &FixedValues,
        terms: &[&StagePredicate],
        join: Option<(&StageField, &StageField)>,
    ) -> Option<f64> {
        if rows == 0. {
            return Some(0.);
        }
        let same =
            |a: &StageField, b: &StageField| a.occurrence == b.occurrence && a.columns == b.columns;
        let mut groups = 1.;
        for field in months {
            if fixed.contains_field(field) {
                continue;
            }
            if !matches!(self.column(field)?.ordering, Some(crate::ValueOrder::Date)) {
                return None;
            }
            let bounds = terms.iter().find_map(|term| match term {
                StagePredicate::IndexRange(f, _, bounds) if same(field, f) => Some(bounds),
                _ => None,
            })?;
            groups *= crate::selectivity::between::months(bounds)?;
        }
        // A matched key cannot cover more values than either side of an inner join.
        let mut diversity = self.group_estimate(Some(rows), keys, fixed).0?;
        if let [Some(key)] = keys
            && let Some((a, b)) = join
            && a.direct_key
            && b.direct_key
        {
            let other = if same(a, key) {
                Some(b)
            } else if same(b, key) {
                Some(a)
            } else {
                None
            };
            if let Some(domain) = other
                .and_then(|f| self.projected_column(f))
                .and_then(|c| c.distinct)
            {
                diversity = diversity.min(domain);
            }
        }
        Some((groups * diversity).min(rows))
    }

    /// Estimate the number of groups using only keys that still vary in the input.
    fn group_estimate(
        &self,
        rows: Option<f64>,
        keys: &[Option<StageField>],
        fixed: &FixedValues,
    ) -> (Option<f64>, EstimateBasis) {
        // Empty inputs and all-fixed keys have bounds independent of catalog distinct counts.
        if rows == Some(0.) {
            return (rows, EstimateBasis::Empty);
        }
        if keys.iter().all(|key| {
            key.as_ref()
                .is_some_and(|field| fixed.contains_field(field))
        }) {
            return (rows.map(|count| count.min(1.)), EstimateBasis::FixedGroups);
        }

        // Prefer a measured joint domain when all varying keys belong to one table.
        if let Some(groups) = self.joint_groups(keys, fixed) {
            return (rows.map(|n| n.min(groups)), EstimateBasis::Groups);
        }

        // Combine the distinct populations of varying keys and cap them by the input size.
        let groups = keys.iter().try_fold(1., |n, key| {
            let field = key.as_ref()?;
            if fixed.contains_field(field) {
                return Some(n);
            }
            Some(n * self.key_groups(field)?)
        });
        (
            rows.zip(groups).map(|(n, groups)| n.min(groups)),
            EstimateBasis::Groups,
        )
    }

    /// Match the exact set of unconstrained direct grouping columns on one occurrence.
    fn joint_groups(&self, keys: &[Option<StageField>], fixed: &FixedValues) -> Option<f64> {
        let mut occurrence = None;
        let mut columns = Vec::new();
        for key in keys {
            let field = key.as_ref()?;
            if fixed.contains_field(field) {
                continue;
            }
            // Expressions and fields from another alias invalidate a table-level count.
            if !field.direct_key
                || field.columns.is_empty()
                || *occurrence.get_or_insert(field.occurrence) != field.occurrence
            {
                return None;
            }
            columns.extend(field.columns.iter().cloned());
        }
        // Catalog joint counts use sorted, unique physical column names.
        columns.sort();
        columns.dedup();
        let (source, _) = self.sources.get(&occurrence?)?;
        if !source.direct || source.storage.len() != 1 || columns.len() < 2 {
            return None;
        }
        self.catalog
            .get(&source.storage[0])?
            .joint_distinct
            .get(&columns)
            .copied()
            .filter(|n| n.is_finite() && *n > 0.)
    }

    /// Count a composite reference only when a single component determines its diversity.
    fn key_groups(&self, field: &StageField) -> Option<f64> {
        // A scalar key contributes one additional group for observed NULLs.
        if let Some(facts) = self.column(field) {
            return Some(facts.distinct? + f64::from(facts.null_fraction.unwrap_or(0.) > 0.));
        }
        // The reference tag and type may be constant across all stored identities.
        let (source, _) = self.sources.get(&field.occurrence)?;
        let [a, b, c] = field.columns.as_slice() else {
            return None;
        };
        // Match physical components independent of the provider's metadata order.
        let mut parts = [a, b, c].map(|column| column.to_ascii_lowercase());
        parts.sort_unstable();
        let [id, ty, tag] = parts;
        let prefix = tag.strip_suffix("_type")?;
        if !source.direct || ty != format!("{prefix}_rtref") || id != format!("{prefix}_rrref") {
            return None;
        }
        let table = self.catalog.get(source.storage.first()?)?;
        // Never assume independence between varying parts of the same reference.
        field.columns.iter().try_fold(1., |groups, name| {
            let facts = table.columns.get(name)?;
            let count = facts.distinct?;
            (facts.null_fraction == Some(0.)
                && count.is_finite()
                && count >= 1.
                && (groups == 1. || count == 1.))
                .then_some(groups * count)
        })
    }
}

/// Apply independent storage equalities and retain the fixed keys for grouping.
fn filtered_population<'a>(
    table: &crate::TableFacts,
    equalities: &'a [(String, String)],
) -> Option<(f64, std::collections::BTreeSet<&'a str>)> {
    // Reject invalid counts and repeated constraints before multiplying their frequencies.
    let mut rows = table.rows.filter(|n| n.is_finite() && *n >= 0.)?;
    let mut fixed = std::collections::BTreeSet::new();
    for (column, value) in equalities {
        // An empty population needs no further distributions.
        if rows == 0. {
            break;
        }
        if !fixed.insert(column.as_str()) {
            return None;
        }
        let (fraction, _) =
            crate::selectivity::equality_fraction(table.columns.get(column)?, value)?;
        if !(0. ..=1.).contains(&fraction) {
            return None;
        }
        rows *= fraction;
    }
    Some((rows, fixed))
}
