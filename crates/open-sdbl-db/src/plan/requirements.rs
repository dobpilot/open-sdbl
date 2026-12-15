//! Statistics consumed by a resolved graph, independent of provider I/O.
use open_sdbl::query::analysis::{
    QueryStages, StageField, StageOperand, StageOperation, StagePredicate,
};
use open_sdbl_plan::TableFacts;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum column count of a PostgreSQL extended statistics object.
pub(super) const PG_MAX_KEYS: usize = 8;

/// Required marginal distributions and exact sets of jointly estimated keys.
#[derive(Default, Debug)]
pub(super) struct Needs {
    pub columns: BTreeSet<String>,
    pub groups: BTreeSet<Vec<String>>,
    /// Movement keys are kept apart from ordinary predicates sharing the table.
    pub movements: BTreeSet<Vec<String>>,
    /// Optional rank keys are needed only when catalog constraints cannot exclude ties.
    pub slices: BTreeSet<(Vec<String>, String)>,
}

impl Needs {
    /// Deduplicate projected fields and normalize the order of a joint domain.
    fn group<'a>(&mut self, columns: impl IntoIterator<Item = &'a String>) {
        let keys = columns.into_iter().cloned().collect::<BTreeSet<_>>();
        self.columns.extend(keys.iter().cloned());
        if keys.len() > 1 {
            self.groups.insert(keys.into_iter().collect());
        }
    }

    /// Adapt only movement grouping requests to the PostgreSQL statistics width limit.
    pub fn missing_for(&self, facts: &TableFacts, postgres: bool) -> Self {
        let mut missing = self.missing(facts);
        if facts.rows == Some(0.) {
            return missing;
        }
        for keys in &self.movements {
            // Complete existing evidence always takes precedence over a narrower request.
            if facts.joint_distinct.contains_key(keys)
                || !keys.iter().all(|k| facts.columns.contains_key(k))
            {
                continue;
            }
            let key = if postgres && keys.len() > PG_MAX_KEYS {
                facts.varying_movement_key(keys)
            } else {
                keys.clone()
            };
            // A single varying column already has its own distribution.
            if key.len() > 1 && !facts.joint_distinct.contains_key(&key) {
                missing.groups.insert(key);
            }
        }
        missing
    }

    /// Request only newly eligible PostgreSQL groups after reloading marginals.
    pub fn follow_up(&self, remaining: &Self) -> Option<Self> {
        // Exclude previously attempted definitions, even when creation failed.
        let groups: BTreeSet<_> = remaining
            .groups
            .difference(&self.groups)
            .filter(|keys| keys.len() <= PG_MAX_KEYS)
            .cloned()
            .collect();
        (!groups.is_empty()).then_some(Self {
            groups,
            ..Self::default()
        })
    }

    /// Keep only missing facts about physical columns that the catalog confirms.
    pub fn missing(&self, facts: &TableFacts) -> Self {
        // Empty tables cannot yield a useful histogram.
        if facts.rows == Some(0.) {
            return Self::default();
        }
        // Defer optional keys until the index inventory and nullability are known.
        let mut columns: BTreeSet<String> = self
            .columns
            .iter()
            .filter(|key| {
                facts
                    .columns
                    .get(*key)
                    .is_some_and(|c| c.distinct.is_none() && c.frequent.is_empty())
            })
            .cloned()
            .collect();
        let mut groups: BTreeSet<Vec<String>> = self
            .groups
            .iter()
            .filter(|keys| {
                keys.iter().all(|key| facts.columns.contains_key(key))
                    && !facts.joint_distinct.contains_key(*keys)
            })
            .cloned()
            .collect();
        for (keys, period) in &self.slices {
            if facts.unique_slice_key(keys, period)
                || !keys.iter().all(|k| facts.columns.contains_key(k))
            {
                continue;
            }
            // A dimensionless slice needs only the period's marginal distribution.
            if let [key] = keys.as_slice() {
                if facts.columns[key].distinct.is_none() {
                    columns.insert(key.clone());
                }
            } else if !facts.joint_distinct.contains_key(keys) {
                groups.insert(keys.clone());
            }
        }
        Self {
            columns,
            groups,
            ..Self::default()
        }
    }
}

/// Collect direct comparisons without creating joint evidence across disjunctions.
fn comparisons<'a>(
    p: &'a StagePredicate,
    conjunctive: bool,
    needs: &mut BTreeMap<&'a str, Needs>,
    fields: &mut Vec<(&'a StageField, bool)>,
    direct: &BTreeMap<usize, &'a str>,
) {
    use StagePredicate::*;
    match p {
        And(a, b) | Or(a, b) => {
            let same = conjunctive && matches!(p, And(..));
            comparisons(a, same, needs, fields, direct);
            comparisons(b, same, needs, fields, direct);
        }
        CompoundEquality(field, ..) => {
            if let Some(&table) = direct.get(&field.occurrence) {
                needs.entry(table).or_default().group(&field.columns);
            }
        }
        IndexRange(field, ..) | LookupEquality(field) => fields.push((field, false)),
        AggregateZero {
            test: open_sdbl::query::analysis::AggregateTest::Product(factors),
            ..
        } => {
            // Marginals only. A joint distinct count does not describe zero mass.
            fields.extend(factors.iter().map(|factor| (&factor.field, false)));
        }
        ReferenceFilter {
            lookup: Some(l), ..
        } => {
            fields.push((&l.key, false));
            needs
                .entry(&l.table)
                .or_default()
                .columns
                .extend([l.identifier.clone(), l.column.clone()]);
        }
        ReferenceJoin {
            compound, fixed, ..
        } => {
            // Include identifier statistics even when only the fixed side is projected.
            fields.extend([(compound.as_ref(), false), (fixed.as_ref(), false)]);
        }
        Compare(field, op, rhs) => {
            fields.push((
                field,
                conjunctive
                    && field.direct_key
                    && op == "="
                    && matches!(rhs, StageOperand::Value { value: Some(_), .. }),
            ));
            if let StageOperand::Field(other) = rhs {
                fields.push((other, false));
            }
        }
        _ => {}
    }
}

/// Resolve estimator inputs by occurrence. Projection-only columns need no histogram.
pub(super) fn requirements(graph: &QueryStages) -> BTreeMap<&str, Needs> {
    let mut needs = BTreeMap::<&str, Needs>::new();
    let mut projected = BTreeMap::new();
    let mut direct = BTreeMap::new();
    for stage in &graph.stages {
        // Sources expanded into several tables do not establish direct column provenance.
        let StageOperation::Source(source) = &stage.operation else {
            continue;
        };
        // Extension branches may declare different subsets of the session columns.
        for branch in &source.extension_branches {
            needs
                .entry(&branch.table)
                .or_default()
                .columns
                .extend(branch.equalities.iter().map(|(key, _)| key.clone()));
        }
        for (alias, key) in &source.projected {
            projected.insert((source.occurrence, alias), key);
        }
        let [table] = source.storage.as_slice() else {
            continue;
        };
        if source.direct {
            direct.insert(source.occurrence, table.as_str());
            needs.entry(table).or_default();
        } else if let Some(groups) = &source.movement_groups {
            let target = needs.entry(table).or_default();
            target
                .columns
                .extend(groups.equalities.iter().map(|(key, _)| key.clone()));
            // Preserve the full logical key until the catalog reveals constant columns.
            let keys = groups
                .dimensions
                .iter()
                .flatten()
                .chain(&groups.recorder)
                .cloned()
                .collect::<BTreeSet<_>>();
            target.columns.extend(keys.iter().cloned());
            if keys.len() > 1 {
                target.movements.insert(keys.into_iter().collect());
            }
        }
    }

    // Group related equality predicates and grouping columns on the same occurrence only.
    for stage in &graph.stages {
        // Collect rank-key statistics only for a slice on a fully bound lookup side.
        if let StageOperation::Join(kind, predicate) = &stage.operation
            && let [left, right] = stage.inputs.as_slice()
            && let Some(id) = match kind.as_str() {
                "Left" => Some(*right),
                "Right" => Some(*left),
                _ => None,
            }
            && let Some(StageOperation::Source(source)) = graph.stages.get(id).map(|s| &s.operation)
            && let [table] = source.storage.as_slice()
            && let Some(slice) = &source.slice_key
            && let Some(keys) = open_sdbl_plan::slice_lookup_key(source, predicate.as_ref())
        {
            needs
                .entry(table)
                .or_default()
                .slices
                .insert((keys, slice.period.clone()));
        }
        let mut fields = Vec::new();
        match &stage.operation {
            StageOperation::MonthlyAggregate(keys, months) => {
                fields.extend(keys.iter().flatten().map(|f| (f, true)));
                fields.extend(months.iter().map(|f| (f, false)));
            }
            StageOperation::Aggregate(keys) => {
                fields.extend(keys.iter().flatten().map(|f| (f, true)))
            }
            StageOperation::DistinctFields(keys) => {
                fields.extend(keys.iter().map(|key| (key, true)))
            }
            StageOperation::DistinctField(key) => fields.push((key.as_ref(), true)),
            StageOperation::Filter(p)
            | StageOperation::SeparationFilter(p)
            | StageOperation::Join(_, Some(p)) => {
                comparisons(p, true, &mut needs, &mut fields, &direct)
            }
            _ => continue,
        }
        let mut by_source = BTreeMap::<usize, Vec<&String>>::new();
        for (field, joint) in fields {
            let (field, joint) = if let [alias] = field.columns.as_slice()
                && let Some(&key) = projected.get(&(field.occurrence, alias))
            {
                (key, false)
            } else {
                (field, joint)
            };
            let Some(&table) = direct.get(&field.occurrence) else {
                continue;
            };
            needs
                .entry(table)
                .or_default()
                .columns
                .extend(field.columns.iter().cloned());
            if joint {
                by_source
                    .entry(field.occurrence)
                    .or_default()
                    .extend(&field.columns);
            }
        }
        for (id, keys) in by_source {
            needs.entry(direct[&id]).or_default().group(keys);
        }
    }
    needs
}
