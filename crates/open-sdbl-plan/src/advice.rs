//! Matching and recommending ordered index prefixes for conjunctive branches.
use crate::{
    Catalog, Context, IndexFacts, TableFacts,
    constraints::{FixedValues, branches, filter_chain, filter_predicate},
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

/// An index finding for one source occurrence.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum IndexFinding {
    /// Distinct logical fields participating in a single conjunctive branch.
    MultiField(Vec<String>),
    /// An existing index has a usable leading prefix.
    Candidate {
        /// Catalog index name.
        name: String,
        /// Matching storage columns in physical order.
        prefix: Vec<String>,
        /// Availability of required output columns.
        coverage: CandidateCoverage,
    },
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
    /// Collect findings independently of the cardinality pass.
    pub(super) fn findings(&self, graph: &QueryStages) -> BTreeMap<usize, Vec<IndexFinding>> {
        // A chain of consecutive filters describes one read. Keep intermediate endpoints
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
                let flags = if position == 0 && filter_predicate(&stage.operation).is_some() {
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
                        self.advice([condition], &mut notes);
                    }
                }
                StageOperation::Join(_, Some(p)) => self.advice([p], &mut notes),
                op if filter_predicate(op).is_some() && (endpoints[id] || !continued[id]) => {
                    let (_, filters) = filter_chain(graph, id);
                    self.advice(filters, &mut notes);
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
        notes: &mut BTreeMap<usize, Vec<IndexFinding>>,
    ) {
        for branch in branches(predicates) {
            if let Some(terms) = FixedValues::default().apply(self, &branch) {
                self.conjunctive_advice(terms, notes);
            }
        }
    }

    /// Analyze each occurrence independently, even when both sides use the same table.
    fn conjunctive_advice(
        &self,
        terms: Vec<&StagePredicate>,
        findings: &mut BTreeMap<usize, Vec<IndexFinding>>,
    ) {
        // Associate each comparison with both participating occurrences.
        let mut groups = BTreeMap::<usize, Vec<SearchTerm>>::new();
        for term in terms {
            let StagePredicate::Compare(left, op, right) = term else {
                continue;
            };
            let kind = match op.as_str() {
                "=" => Some(KeyKind::Equality),
                "<" | ">" | "<=" | ">=" => Some(KeyKind::Range),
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
                kind: kind.filter(|_| searchable && left.direct_key),
            });
            if let StageOperand::Field(other) = right {
                groups
                    .entry(other.occurrence)
                    .or_default()
                    .push(SearchTerm {
                        field: other,
                        kind: kind.filter(|_| searchable && left.direct_key),
                    });
            }
        }

        // Keep findings on the stage that owns the physical access.
        for (occurrence, terms) in groups {
            if let Some(&(source, stage)) = self.sources.get(&occurrence) {
                findings.entry(stage).or_default().extend(source_findings(
                    source,
                    self.catalog,
                    &terms,
                ));
            }
        }
    }
}

/// A mentioned field and its proven role in an ordered index search.
struct SearchTerm<'a> {
    field: &'a StageField,
    kind: Option<KeyKind>,
}

/// A usable physical key with catalog ordering and width evidence.
struct SearchKey {
    key: KeyColumn,
    ordinal: usize,
    bytes: Option<usize>,
}

/// Order distinct equality keys first, then select the first usable range.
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
                key: KeyColumn {
                    column: column.clone(),
                    field: term.field.name.clone(),
                    kind: term.kind?,
                },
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
    let mut has_range = false;
    keys.retain(|candidate| {
        if has_range || !seen.insert(candidate.key.column.clone()) {
            return false;
        }
        has_range = candidate.key.kind == KeyKind::Range;
        true
    });
    keys
}

/// Count the usable leading keys, allowing permutations within the equality prefix.
fn matching_prefix(index: &IndexFacts, keys: &[SearchKey]) -> usize {
    let mut equalities: BTreeSet<_> = keys
        .iter()
        .filter(|k| k.key.kind == KeyKind::Equality)
        .map(|k| k.key.column.as_str())
        .collect();
    let range = keys.last().filter(|k| k.key.kind == KeyKind::Range);
    for (position, column) in index.keys.iter().enumerate() {
        // Consume equalities once each, then allow one final range key.
        if equalities.remove(column.as_str()) {
            continue;
        }
        let matches_range = equalities.is_empty() && range.is_some_and(|k| k.key.column == *column);
        return position + usize::from(matches_range);
    }
    index.keys.len()
}

/// Determine the potential coverage of an existing catalog index.
fn candidate_coverage(index: &IndexFacts, source: &StageSource) -> CandidateCoverage {
    if index.clustered {
        CandidateCoverage::Clustered
    } else if source.columns.is_empty() {
        CandidateCoverage::Unknown
    } else if source
        .columns
        .iter()
        .all(|c| index.keys.contains(c) || index.included.contains(c))
    {
        CandidateCoverage::Possible
    } else {
        CandidateCoverage::MissingColumns
    }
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
    if multifield && keys.len() < 2 {
        result.push(IndexFinding::TooFewSearchFields);
    }
    let mut equivalent = false;
    for index in table
        .indexes
        .iter()
        .filter(|index| index.usable && !index.conditional)
    {
        let prefix = matching_prefix(index, &keys);
        if prefix == 0 {
            continue;
        }
        equivalent |= prefix == keys.len();
        result.push(IndexFinding::Candidate {
            name: index.name.clone(),
            prefix: index.keys[..prefix].to_vec(),
            coverage: candidate_coverage(index, source),
        });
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
