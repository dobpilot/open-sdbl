//! Matching and recommending ordered index prefixes for conjunctive branches.
mod cost;
use crate::{
    Catalog, Context, IndexFacts, TableFacts,
    constraints::{FixedValues, branches, filter_predicate},
};
use open_sdbl::query::analysis::*;
use std::collections::{BTreeMap, BTreeSet};

/// Evidence that a catalog index can supply the requested columns.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CandidateCoverage {
    /// The clustered index stores the base row.
    Clustered,
    /// Keys and included columns supply all known requirements.
    Possible,
    /// Some required columns are absent.
    MissingColumns,
    /// The required columns could not be established.
    Unknown,
}

/// Predicate role that determines a proposed key column's position.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum KeyKind {
    /// A column in the leading equality prefix.
    Equality,
    /// The first usable range after the equality prefix.
    Range,
}

/// One position in a proposed storage key.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct KeyColumn {
    /// Resolved SDBL field name.
    pub field: String,
    /// Physical column name.
    pub column: String,
    /// Search condition supported by this position.
    pub kind: KeyKind,
}

/// Why a leading index column participates in this access path.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SearchRole {
    /// Comparison to a value.
    Equality,
    /// Parameterized comparison to a different source.
    JoinEquality,
    /// Comparison to the result of a metadata lookup.
    LookupEquality,
    /// Range comparison, ending the prefix.
    Range,
}

/// Cost evidence for one access within a single conjunctive branch.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AccessCost {
    /// Position among comparable paths.
    pub rank: usize,
    /// Relative total in planner units.
    pub cost: u64,
    /// Cost divided by the best positive cost, in hundredths.
    pub ratio: Option<u64>,
    /// Parameterized index probes instead of independent access.
    pub parameterized: bool,
    /// Whether join work is modeled.
    pub joined: bool,
    /// Expected scan count.
    pub scans: u64,
    /// Leading-key correlation in thousandths.
    pub correlation: Option<i16>,
    /// Estimated heap fetches including revisits.
    pub heap_pages: u64,
    /// Reasons relative to the preferred alternative.
    pub reasons: Vec<&'static str>,
}

impl AccessCost {
    pub(crate) fn join(&self) -> Option<&'static str> {
        self.joined.then_some(if self.parameterized {
            "Nested Loop"
        } else {
            "Hash Join"
        })
    }
}

/// An index finding for one source occurrence.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum IndexFinding {
    /// Full relation scan in the same ranking as the index candidates.
    Sequential(AccessCost),
    /// Distinct logical fields participating in a single conjunctive branch.
    MultiField(Vec<String>),
    /// An existing index has a usable leading prefix.
    Candidate {
        /// Comparative evidence when physical inputs suffice.
        model: Option<AccessCost>,
        /// Estimated participating source rows for this prefix.
        estimated_rows: Option<u64>,
        /// Catalog index name.
        name: String,
        /// Matching storage columns in physical order.
        prefix: Vec<String>,
        /// Logical fields and search roles aligned with the physical prefix.
        matched: Vec<(String, SearchRole)>,
        /// Required storage columns outside the index and their unambiguous logical names.
        missing: Vec<(String, Option<String>)>,
        /// Availability of required output columns.
        coverage: CandidateCoverage,
    },
    /// Range fields not reached by any visible usable search prefix.
    UnmatchedRanges(Vec<KeyColumn>),
    /// A useful composite prefix is missing from the catalog.
    Suggested {
        /// Logical 1C source.
        source: String,
        /// Target storage table.
        table: String,
        /// Ordered key columns and the supporting comparison for each.
        keys: Vec<KeyColumn>,
    },
    /// The source has no unambiguous catalog mapping.
    AmbiguousStorage,
    /// Fewer than two fields have a proven ordered comparison.
    TooFewSearchFields,
    /// Catalog visibility or provider key suitability is insufficient.
    UncertainSuitability,
}

impl Context<'_> {
    /// Collect findings using the estimated domains of projected keys.
    pub(super) fn findings(&self, graph: &QueryStages) -> BTreeMap<usize, Vec<IndexFinding>> {
        // An inner join and its surrounding filters constrain the same accesses.
        // For filters, inputs beyond the first are independent subqueries.
        let follows = |op: &StageOperation, position: usize| {
            (position == 0 && filter_predicate(op).is_some())
                || matches!(op, StageOperation::Join(kind,_) if kind=="Inner")
        };
        // Keep intermediate endpoints
        // only if another consumer or named result also observes them independently.
        let mut endpoints = vec![false; graph.stages.len()];
        let mut continued = vec![false; graph.stages.len()];
        for (_, root) in graph.roots.iter().chain(&graph.nested) {
            if let Some(end) = endpoints.get_mut(*root) {
                *end = true;
            }
        }
        for stage in &graph.stages {
            for (position, &input) in stage.inputs.iter().enumerate() {
                let flags = if follows(&stage.operation, position) {
                    &mut continued
                } else {
                    &mut endpoints
                };
                if let Some(flag) = flags.get_mut(input) {
                    *flag = true;
                }
            }
        }

        // Traverse each filter path separately so joins and shared branches stay isolated.
        let mut notes = BTreeMap::new();
        for (id, stage) in graph.stages.iter().enumerate() {
            match &stage.operation {
                StageOperation::Source(source) => {
                    for condition in &source.predicates {
                        self.advice([condition], false, &mut notes);
                    }
                }
                StageOperation::Join(kind, Some(p)) if kind != "Inner" => {
                    self.advice([p], false, &mut notes)
                }
                op if follows(op, 0) && (endpoints[id] || !continued[id]) => {
                    let mut predicates = Vec::new();
                    let mut pending = vec![id];
                    let mut visited = BTreeSet::new();
                    while let Some(node) = pending.pop() {
                        if !visited.insert(node) {
                            continue;
                        }
                        let stage = &graph.stages[node];
                        if !follows(&stage.operation, 0) {
                            continue;
                        }
                        if let StageOperation::Join(_, Some(p)) = &stage.operation {
                            predicates.push(p);
                        } else if let Some(p) = filter_predicate(&stage.operation) {
                            predicates.push(p);
                        }
                        for (position, &input) in stage.inputs.iter().enumerate() {
                            if input < node && follows(&stage.operation, position) {
                                pending.push(input);
                            }
                        }
                    }
                    self.advice(predicates, true, &mut notes);
                }
                _ => {}
            }
        }

        // Preserve first-seen order when different branches support the same finding.
        for findings in notes.values_mut() {
            let mut seen = BTreeSet::new();
            findings.retain(|item| seen.insert(item.clone()));
        }
        notes
    }
    /// Consider only satisfiable conjunctions on this path through the graph.
    fn advice<'a>(
        &self,
        predicates: impl IntoIterator<Item = &'a StagePredicate>,
        model: bool,
        notes: &mut BTreeMap<usize, Vec<IndexFinding>>,
    ) {
        for branch in branches(predicates) {
            if let Some(terms) = FixedValues::default().apply(self, &branch) {
                self.conjunctive_advice(terms, model, notes);
            }
        }
    }

    /// Analyze each occurrence independently, even when both sides use the same table.
    fn conjunctive_advice(
        &self,
        terms: Vec<&StagePredicate>,
        model: bool,
        findings: &mut BTreeMap<usize, Vec<IndexFinding>>,
    ) {
        // Associate each comparison with both participating occurrences.
        let mut groups = BTreeMap::<usize, Vec<SearchTerm>>::new();
        let mut joins = BTreeMap::<usize, Vec<Option<cost::Probes>>>::new();
        for term in terms {
            if let StagePredicate::Compare(left, op, StageOperand::Field(right)) = term
                && left.occurrence != right.occurrence
            {
                for (local, other) in [(left, right.as_ref()), (right.as_ref(), left)] {
                    let probes = if op == "=" && local.direct_key && other.direct_key {
                        self.probes(local, other)
                    } else {
                        None
                    };
                    joins.entry(local.occurrence).or_default().push(probes);
                }
            }
            if let StagePredicate::IndexRange(field, ..) | StagePredicate::LookupEquality(field) =
                term
            {
                let role = if matches!(term, StagePredicate::IndexRange(..)) {
                    SearchRole::Range
                } else {
                    SearchRole::LookupEquality
                };
                groups
                    .entry(field.occurrence)
                    .or_default()
                    .push(SearchTerm {
                        field,
                        fraction: self.selectivity(term).map(|v| v.0),
                        role: field.direct_key.then_some(role),
                    });
                continue;
            }
            let StagePredicate::Compare(left, op, right) = term else {
                continue;
            };
            let role = match op.as_str() {
                "=" if matches!(right, StageOperand::Field(_)) => Some(SearchRole::JoinEquality),
                "=" => Some(SearchRole::Equality),
                "<" | ">" | "<=" | ">=" => Some(SearchRole::Range),
                _ => None,
            };
            let searchable = match right {
                StageOperand::Field(other) => {
                    other.occurrence != left.occurrence && other.direct_key
                }
                StageOperand::Value { value, .. } => value.is_some(),
            };
            groups.entry(left.occurrence).or_default().push(SearchTerm {
                field: left,
                fraction: match right {
                    StageOperand::Field(other) if op == "=" => self.participation(left, other),
                    StageOperand::Field(_) => None,
                    _ => self.selectivity(term).map(|v| v.0),
                },
                role: role.filter(|_| searchable && left.direct_key),
            });
            if let StageOperand::Field(other) = right {
                groups
                    .entry(other.occurrence)
                    .or_default()
                    .push(SearchTerm {
                        field: other,
                        fraction: if op == "=" {
                            self.participation(other, left)
                        } else {
                            None
                        },
                        role: role.filter(|_| searchable && left.direct_key),
                    });
            }
        }

        // Keep findings on the stage that owns the physical access.
        for (occurrence, terms) in groups {
            if let Some(&(source, stage)) = self.sources.get(&occurrence) {
                let mut lines = source_findings(source, self.catalog, &terms);
                if model
                    && source.direct
                    && !source.restricted
                    && let [name] = source.storage.as_slice()
                    && let Some(table) = self.catalog.get(name)
                {
                    match joins.get(&occurrence).map(Vec::as_slice) {
                        None => cost::rank(table, &mut lines, None),
                        Some([Some(probes)]) => cost::rank(table, &mut lines, Some(probes)),
                        _ => {}
                    }
                }
                findings.entry(stage).or_default().extend(lines);
            }
        }
    }
}

/// A mentioned field and its proven role in an ordered index search.
struct SearchTerm<'a> {
    fraction: Option<f64>,
    field: &'a StageField,
    role: Option<SearchRole>,
}

/// A usable physical key with catalog ordering and width evidence.
struct SearchKey {
    fraction: Option<f64>,
    key: KeyColumn,
    role: SearchRole,
    ordinal: usize,
    bytes: Option<usize>,
}

/// Retain all ranges for matching existing indexes independently of suggested order.
fn ordered_keys(terms: &[SearchTerm], table: &TableFacts) -> Vec<SearchKey> {
    // Resolve physical columns and retain width evidence for the final legality check.
    let mut keys: Vec<_> = terms
        .iter()
        .filter_map(|term| {
            let [column] = term.field.columns.as_slice() else {
                return None;
            };
            let facts = table.columns.get(column)?;
            Some(SearchKey {
                fraction: term.fraction,
                key: KeyColumn {
                    column: column.clone(),
                    field: term.field.name.clone(),
                    kind: if term.role? == SearchRole::Range {
                        KeyKind::Range
                    } else {
                        KeyKind::Equality
                    },
                },
                role: term.role?,
                ordinal: facts.ordinal,
                bytes: facts.key_bytes.or(term.field.fixed_bytes),
            })
        })
        .collect();
    keys.sort_by(|a, b| {
        (a.key.kind, a.ordinal, &a.key.column).cmp(&(b.key.kind, b.ordinal, &b.key.column))
    });

    // Each storage column can occupy only one position in a usable search prefix.
    let mut seen = BTreeSet::new();
    keys.retain(|candidate| seen.insert(candidate.key.column.clone()));
    keys
}

/// A range ends the search prefix regardless of equalities on unrelated columns.
fn matching_prefix<'a>(index: &IndexFacts, keys: &'a [SearchKey]) -> Vec<&'a SearchKey> {
    let mut matched = Vec::new();
    for column in &index.keys {
        let Some(key) = keys.iter().find(|k| k.key.column == *column) else {
            break;
        };
        matched.push(key);
        if key.key.kind == KeyKind::Range {
            break;
        }
    }
    matched
}

fn logical_name(source: &StageSource, column: &str) -> Option<String> {
    let mut names = source
        .labels
        .iter()
        .filter(|(c, _)| c == column)
        .map(|(_, n)| n);
    let name = names.next()?;
    names.all(|n| n == name).then(|| name.clone())
}

/// Compare one conjunctive branch against indexes on one relation occurrence.
fn source_findings(
    source: &StageSource,
    catalog: &Catalog,
    terms: &[SearchTerm],
) -> Vec<IndexFinding> {
    // Identify logical multi-field filters even when physical key evidence is incomplete.
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    let names: BTreeSet<_> = terms
        .iter()
        .map(|t| t.field)
        .filter(|f| seen.insert((f.field, &f.columns)))
        .map(|f| f.name.clone())
        .collect();
    let multifield = names.len() > 1;
    if multifield {
        result.push(IndexFinding::MultiField(names.into_iter().collect()));
    }
    let table = source
        .storage
        .first()
        .filter(|_| source.direct)
        .and_then(|name| catalog.get(name));
    let Some(table) = table else {
        if multifield {
            result.push(IndexFinding::AmbiguousStorage);
        }
        return result;
    };

    // Report every matching candidate, including a usable shorter prefix.
    let keys = ordered_keys(terms, table);
    let mut matched_ranges = BTreeSet::new();
    let mut equivalent = false;
    let desired = keys
        .iter()
        .take_while(|k| k.key.kind == KeyKind::Equality)
        .count();
    let width = (desired + 1).min(keys.len());
    let start = result.len();
    for index in table
        .indexes
        .iter()
        .filter(|index| index.usable && !index.conditional)
    {
        let matched = matching_prefix(index, &keys);
        if matched.is_empty() {
            continue;
        }
        if let Some(last) = matched.last().filter(|k| k.key.kind == KeyKind::Range) {
            matched_ranges.insert(last.key.column.clone());
        }
        equivalent |= matched.len() == width
            && matched.iter().all(|k| {
                keys[..width]
                    .iter()
                    .any(|wanted| wanted.key.column == k.key.column)
            });
        let missing: Vec<_> = source
            .columns
            .iter()
            .filter(|c| !index.clustered && !index.keys.contains(c) && !index.included.contains(c))
            .map(|c| (c.clone(), logical_name(source, c)))
            .collect();
        let coverage = if index.clustered {
            CandidateCoverage::Clustered
        } else if source.columns.is_empty() {
            CandidateCoverage::Unknown
        } else if missing.is_empty() {
            CandidateCoverage::Possible
        } else {
            CandidateCoverage::MissingColumns
        };
        result.push(IndexFinding::Candidate {
            model: None,
            estimated_rows: table
                .rows
                .and_then(|rows| matched.iter().try_fold(rows, |n, k| Some(n * k.fraction?)))
                .filter(|n| n.is_finite() && *n >= 0.)
                .map(|n| n.round() as u64),
            name: index.name.clone(),
            prefix: index.keys[..matched.len()].to_vec(),
            matched: matched
                .into_iter()
                .map(|k| (k.key.field.clone(), k.role))
                .collect(),
            missing,
            coverage,
        });
    }
    result[start..].sort_by_key(|item| match item {
        IndexFinding::Candidate { estimated_rows, .. } => {
            (estimated_rows.is_none(), *estimated_rows)
        }
        _ => unreachable!(),
    });
    let unmatched: Vec<_> = keys[desired..]
        .iter()
        .filter(|k| !matched_ranges.contains(&k.key.column))
        .map(|k| k.key.clone())
        .collect();
    if !unmatched.is_empty() {
        result.push(IndexFinding::UnmatchedRanges(unmatched));
    }
    let mut keys = keys;
    keys.truncate(width);
    if multifield && keys.len() < 2 {
        result.push(IndexFinding::TooFewSearchFields);
    }
    // Propose a missing composite prefix only when the catalog establishes eligibility.
    if keys.len() >= 2 && !equivalent {
        let bytes = keys
            .iter()
            .try_fold(0usize, |sum, k| sum.checked_add(k.bytes?));
        if !table.indexes_known
            || table.indexes.iter().any(|i| i.conditional)
            || bytes.is_none_or(|n| n > 900)
            || keys.len() > 16
        {
            result.push(IndexFinding::UncertainSuitability);
        } else {
            result.push(IndexFinding::Suggested {
                source: source.name.clone(),
                table: source.storage[0].clone(),
                keys: keys.into_iter().map(|k| k.key).collect(),
            });
        }
    }
    result
}
