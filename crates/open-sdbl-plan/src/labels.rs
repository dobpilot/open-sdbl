//! Shared labels for typed logical and provider evidence.
use crate::{
    CandidateCoverage, Catalog, EstimateBasis, IndexFinding, KeyKind, SearchRole,
    physical::{self, Operator},
};
use open_sdbl::query::analysis::*;

/// Format a resolved field with its optional SDBL qualifier.
pub(super) fn field_path(f: &StageField) -> String {
    f.qualifier
        .as_ref()
        .map_or_else(|| f.name.clone(), |q| format!("{q}.{}", f.name))
}
/// Render the structure of a resolved comparison or connective.
fn predicate(p: &StagePredicate) -> String {
    match p {
        StagePredicate::Truth { label, .. } => label.clone(),
        StagePredicate::False => "FALSE".into(),
        StagePredicate::NullComparison(f, op, label) => {
            format!("{} {op} {label} (SQL NULL)", field_path(f))
        }
        StagePredicate::ReferenceJoin {
            compound, fixed, ..
        } => {
            format!("{} = {}", field_path(compound), field_path(fixed))
        }
        StagePredicate::ReferenceFilter { path, op, .. } => format!("{path} {op} ?"),
        StagePredicate::AggregateZero { label, .. } | StagePredicate::Unsupported(label) => {
            label.clone()
        }
        StagePredicate::IndexRange(_, label, _) => label.clone(),
        StagePredicate::CompoundEquality(f, ..) | StagePredicate::LookupEquality(f) => {
            format!("{} = ?", field_path(f))
        }
        StagePredicate::Other => "expression".into(),
        StagePredicate::And(a, b) => format!("({} AND {})", predicate(a), predicate(b)),
        StagePredicate::Or(a, b) => format!("({} OR {})", predicate(a), predicate(b)),
        StagePredicate::Compare(f, op, v) => format!(
            "{} {op} {}",
            field_path(f),
            match v {
                StageOperand::Value { label, .. } => label.clone(),
                StageOperand::Field(f) => field_path(f),
            }
        ),
    }
}
/// Describe a stage in the vocabulary of the logical SDBL graph.
pub fn stage_label(op: &StageOperation) -> String {
    match op {
        StageOperation::Source(s) => format!(
            "{} AS {}{}",
            s.name,
            s.alias,
            if s.storage.is_empty() {
                String::new()
            } else {
                format!(" [{}]", s.storage.join(", "))
            }
        ),
        StageOperation::SeparationFilter(p) => {
            format!("Session data-separation filter {}", predicate(p))
        }
        StageOperation::Filter(p) => format!("Filter {}", predicate(p)),
        StageOperation::Join(k, p) => {
            format!("{k} join {}", p.as_ref().map(predicate).unwrap_or_default())
        }
        StageOperation::MonthlyAggregate(keys, months) => format!(
            "Aggregate {}",
            months
                .iter()
                .map(|f| format!("КОНЕЦПЕРИОДА({}, МЕСЯЦ)", field_path(f)))
                .chain(
                    keys.iter()
                        .map(|f| f.as_ref().map_or_else(|| "expression".into(), field_path))
                )
                .collect::<Vec<_>>()
                .join(", ")
        ),
        StageOperation::Aggregate(keys) => format!(
            "Aggregate {}",
            keys.iter()
                .map(|k| k.as_ref().map_or("expression", |f| &f.name))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        StageOperation::Limit(n) => format!("Limit {n}"),
        StageOperation::Union(true) => "Union all".into(),
        StageOperation::Union(false) => "Union".into(),
        StageOperation::Sort => "Sort".into(),
        StageOperation::Distinct
        | StageOperation::DistinctField(_)
        | StageOperation::DistinctFields(_) => "Distinct".into(),
        StageOperation::Project => "Project".into(),
        StageOperation::Section => "Tabular section of selected owners".into(),
        StageOperation::Totals => "Totals".into(),
        StageOperation::Constant => "Constant".into(),
    }
}
/// Preserve missing and fractional counts in an estimated row label.
pub fn rows(n: Option<f64>) -> String {
    match n {
        None => "rows unknown".into(),
        Some(n) if n >= 0.001 => {
            let count = format!("{n:.3}");
            format!(
                "~{} rows",
                count.trim_end_matches('0').trim_end_matches('.')
            )
        }
        Some(n) => format!("~{n} rows"),
    }
}
/// Unknown filter output may reflect unsupported conditions or unknown input size.
pub fn stage_basis_label(operation: &StageOperation, basis: EstimateBasis) -> &'static str {
    if matches!(operation, StageOperation::Filter(_)) && basis == EstimateBasis::Unknown {
        "filter estimate unavailable"
    } else {
        basis_label(basis)
    }
}

/// Label the statistical origin of a stage estimate for the console.
pub fn basis_label(basis: EstimateBasis) -> &'static str {
    match basis {
        EstimateBasis::Input => "input",
        EstimateBasis::TrimmedFrequency => "column frequencies after trimming",
        EstimateBasis::TrimmedUniform => {
            "column distinct count, uniformity assumption after trimming"
        }
        EstimateBasis::CompoundJoint => "RTRef + RRRef, uniform joint density",
        EstimateBasis::CompoundIndependent => "RTRef + RRRef, independent marginals",
        EstimateBasis::MonthGroups => "month bounds, independent group keys",
        EstimateBasis::Between => "inclusive range, column statistics",
        EstimateBasis::LookupDensity => "lookup equality, uniform existing key",
        EstimateBasis::JointGroups => "joint distinct count",
        EstimateBasis::ProjectedJoin => "subquery join, uniform keys and domain containment",
        EstimateBasis::AggregateZero => {
            "aggregate zero test, uniform groups, independent inputs, no cancellation"
        }
        EstimateBasis::CountZero => "aggregate count emptiness",
        EstimateBasis::ReferenceFilter => "reference lookup, uniform join keys",
        EstimateBasis::UniformJoinKeys => "distinct counts, uniform join keys",
        EstimateBasis::JoinFrequencies => "complete numeric join-key frequencies",
        EstimateBasis::FixedJoinKey => "fixed numeric join key",
        EstimateBasis::Frequency => "observed value frequency",
        EstimateBasis::Uniform => "distinct count, uniformity assumption",
        EstimateBasis::Range => "range statistics",
        EstimateBasis::JointDistinct => "multicolumn distinct count, uniformity assumption",
        EstimateBasis::ConjunctBound => "bounded by conjunct statistics",
        EstimateBasis::Independent => "column statistics, independence assumption",
        EstimateBasis::EmbeddedSessionFilter => "session filter in join",
        EstimateBasis::Table => "table statistics",
        EstimateBasis::MovementGroups => "movement groups (independence assumption)",
        EstimateBasis::MovementPartial => {
            "movement groups (partial joint statistics, independence assumption)"
        }
        EstimateBasis::MovementReduced => "movement groups (joint count, constant columns assumed)",
        EstimateBasis::MovementReducedRecorder => {
            "movement groups (joint count, constant columns and recorder-determined period assumed)"
        }
        EstimateBasis::MovementRecorder => {
            "movement groups (recorder determines period, independent dimensions assumed)"
        }
        EstimateBasis::MovementUnique => "movement groups (unique movement key)",
        EstimateBasis::MovementJoint => "movement groups (joint distinct count)",
        EstimateBasis::ExtensionUnion => "extension union, independent session filters",
        EstimateBasis::Expansion => "source expansion",
        EstimateBasis::Constant => "constant",
        EstimateBasis::Limit => "row limit",
        EstimateBasis::Contradiction => "contradictory predicates",
        EstimateBasis::Empty => "empty input",
        EstimateBasis::Unknown => "insufficient statistics",
        EstimateBasis::EmptySliceLookup => "outer join, slice estimated empty",
        EstimateBasis::SliceLookup => "outer join, distinct slice periods assumed per partition",
        EstimateBasis::ReferenceLookup => "outer join, distinct reference identifiers assumed",
        EstimateBasis::PreservedJoin => "outer join, at most one match",
        EstimateBasis::Join => "join statistics (uniformity assumption)",
        EstimateBasis::ScalarAggregate => "scalar aggregate",
        EstimateBasis::Groups => "group statistics (independence assumption)",
        EstimateBasis::FixedGroups => "fixed grouping keys",
        EstimateBasis::UnionAll => "union all",
        EstimateBasis::SectionOwners => "section statistics, all owners assumed selected",
        EstimateBasis::EmptySection => "empty section or owners",
    }
}

/// Render one structured index finding in the console's explain vocabulary.
pub fn finding_line(finding: &IndexFinding) -> String {
    // Keep user-facing labels at the terminal boundary.
    match finding {
        IndexFinding::Access {
            rank,
            index,
            parameterized,
            joined,
            scans,
            heap_pages,
            correlation,
            cost,
        } => {
            let access = match index {
                None => "Seq Scan".into(),
                Some(name) if *parameterized => format!("Parameterized Index Scan {name}"),
                Some(name) => format!("Independent Index Scan {name}"),
            };
            let join = if *parameterized {
                " + Nested Loop"
            } else if *joined {
                " + Hash Join"
            } else {
                ""
            };
            let locality = match (index, correlation) {
                (None, _) => String::new(),
                (_, Some(c)) => format!(" | correlation {:.3}", f64::from(*c) / 1000.),
                _ => " | correlation unknown, assuming 0".into(),
            };
            format!(
                "Modeled access #{rank} {access}{join} | scans ~{scans}{locality} | heap page fetches ~{heap_pages} | relative cost ~{cost}"
            )
        }
        IndexFinding::MultiField(fields) => format!("Multi-field filter: {}", fields.join(", ")),
        IndexFinding::AmbiguousStorage => {
            "Index recommendation unavailable: ambiguous storage mapping".into()
        }
        IndexFinding::TooFewSearchFields => {
            "Composite key unavailable: fewer than two proven ordered search fields".into()
        }
        IndexFinding::UncertainSuitability => {
            "Index recommendation unavailable: incomplete catalog or uncertain key suitability"
                .into()
        }
        IndexFinding::UnmatchedRanges(keys) => format!(
            "No matching visible index prefix for range: {}",
            keys.iter()
                .map(|k| format!("{} ({})", k.field, k.column))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        IndexFinding::Candidate {
            estimated_rows,
            name,
            prefix,
            matched,
            missing,
            coverage,
        } => {
            let search = matched
                .iter()
                .map(|(field, role)| {
                    let operation = match role {
                        SearchRole::Equality => "equality",
                        SearchRole::LookupEquality => "lookup equality",
                        SearchRole::JoinEquality => "join equality",
                        SearchRole::Range => "range",
                    };
                    format!("{field} ({operation})")
                })
                .collect::<Vec<_>>()
                .join(", ");
            let coverage = match coverage {
                CandidateCoverage::Clustered => "clustered base storage".to_owned(),
                CandidateCoverage::Possible => "potentially covering".to_owned(),
                CandidateCoverage::MissingColumns => {
                    let columns = missing
                        .iter()
                        .map(|(column, logical)| match logical {
                            Some(field) => format!("{field} ({column})"),
                            None => column.clone(),
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("required columns outside index: {columns}")
                }
                CandidateCoverage::Unknown => "coverage unknown".to_owned(),
            };
            format!(
                "Candidate index {name} ({}) | search: {search} | {coverage} | matching rows {}",
                prefix.join(", "),
                estimated_rows.map_or_else(|| "unknown".into(), |n| format!("~{n}"))
            )
        }
        IndexFinding::Suggested {
            source,
            table,
            keys,
        } => {
            let fields = keys
                .iter()
                .map(|k| k.field.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let reason = if keys.iter().any(|k| k.kind == KeyKind::Range) {
                "equality prefix, then range"
            } else {
                "equality keys in catalog order"
            };
            format!("Suggested key on {source} [{table}]: ({fields}) — {reason}")
        }
    }
}

/// Render native evidence and its coverage in the current catalog.
pub fn physical_header(op: &Operator, catalog: &Catalog) -> String {
    let mut parts = vec![op.operation.clone(), rows(op.rows)];
    if let Some(pg) = &op.postgres {
        // Only known enum labels are suitable for the value-free wire header.
        if let Some(
            kind @ ("Inner" | "Left" | "Right" | "Full" | "Semi" | "Anti" | "Right Anti"
            | "Right Semi"),
        ) = pg.join_type.as_deref()
        {
            parts.push(format!("Join Type: {kind}"));
        }
        if let Some(strategy @ ("Plain" | "Sorted" | "Hashed" | "Mixed")) = pg.strategy.as_deref() {
            parts.push(format!("Strategy: {strategy}"));
        }
        if let Some(cost) = pg.startup_cost {
            parts.push(format!("Startup Cost: {cost:.2}"));
        }
        if let Some(cost) = pg.total_cost {
            parts.push(format!("Total Cost: {cost:.2}"));
        }
        if let Some(width) = pg.width {
            parts.push(format!("Plan Width: {width} B"));
        }
        if let Some(workers) = pg.workers {
            parts.push(format!("Workers Planned: {workers}"));
        }
    }
    parts.extend(op.label.iter().cloned());
    parts.extend(
        op.schema
            .iter()
            .zip(&op.table)
            .map(|(s, t)| format!("{s}.{t}"))
            .chain(op.table.iter().filter(|_| op.schema.is_none()).cloned()),
    );
    if let Some(alias) = &op.alias {
        parts.push(format!("as {alias}"));
    }
    if let Some(index) = &op.index {
        parts.push(format!("index {index}"));
    }
    if let Some(access) = op.access {
        parts.push(
            match access {
                physical::Access::IndexOnly => "index-only",
                physical::Access::BitmapIndex => "bitmap index",
                physical::Access::BaseRow => "base row access",
                physical::Access::Lookup => "base row lookup",
                physical::Access::LookupDriver => "noncovering; base row lookup",
                physical::Access::BaseStorage => "base storage",
                physical::Access::AmbiguousLookup => "coverage unknown",
            }
            .into(),
        );
    }
    // Append catalog-dependent coverage without changing the decoded operator.
    if let Some(coverage) = physical::coverage(op, catalog) {
        parts.push(
            match coverage {
                physical::IndexCoverage::Covering => "covering",
                physical::IndexCoverage::Unknown => "coverage unknown",
            }
            .into(),
        );
    }
    parts.join("  ")
}

/// Render a provider-tree node with its original predicates.
pub fn physical_line(op: &Operator, catalog: &Catalog) -> String {
    let mut parts = vec![physical_header(op, catalog)];
    if let Some(pg) = &op.postgres
        && !pg.group_keys.is_empty()
    {
        parts.push(format!("Group Key: {}", pg.group_keys.join(", ")));
    }
    parts.extend(
        op.predicates
            .iter()
            .map(|p| format!("{}: {}", p.role, p.expression)),
    );
    parts.join("  ")
}

/// Show each predicate and its 1C mapping directly beneath the owning access.
pub fn access_lines(access: physical::AccessEvidence<'_>, catalog: &Catalog) -> Vec<String> {
    let mut lines = vec![format!(
        "Storage access: {}",
        physical_header(access.operator, catalog)
    )];
    for mapping in access.predicates {
        let p = mapping.predicate;
        let mut line = format!("  {}: {}", p.role, p.expression);
        if !mapping.fields.is_empty() {
            line.push_str(&format!("  (1C): {}", mapping.fields.join(", ")));
        }
        lines.push(line);
    }
    lines
}
