//! Resolved input to cardinality and access-path analysis.
use crate::metadata::{FieldId, ObjectId};

/// A batch in postorder. Input indexes refer to earlier stages.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct QueryStages {
    /// Logical operations shared by both database providers.
    pub stages: Vec<QueryStage>,
    /// Projected tabular sections, in compiled nested-result order.
    pub nested: Vec<(String, usize)>,
    /// Named outputs, in statement order.
    pub roots: Vec<(String, usize)>,
}

/// One logical operation and its immediate inputs.
#[derive(Debug, PartialEq, Eq)]
pub struct QueryStage {
    /// Meaning of the operation in the SDBL query.
    pub operation: StageOperation,
    /// Input stage indexes.
    pub inputs: Vec<usize>,
}

/// Physical grouping evidence for a virtual register backed by one movement table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovementGroups {
    /// Retained dimension columns, grouped by logical field.
    pub dimensions: Vec<Vec<String>>,
    /// Recorder identity components and the raw period when it is a grouping key.
    pub recorder: Vec<String>,
    /// Calendar levels derived from the period without retaining the raw period.
    pub derived_period: bool,
    /// Mandatory storage equalities for activity and session separators.
    pub equalities: Vec<(String, String)>,
}

/// One physical read in the compiler's ordinary extension UNION ALL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionBranch {
    /// Physical table name as it appears in the live catalog.
    pub table: String,
    /// Active session equalities on columns declared by this table.
    pub equalities: Vec<(String, String)>,
}

/// Physical columns that determine ties for the first or last period of a register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceKey {
    /// Physical columns grouped by the ranking window, including separators.
    pub partition: Vec<String>,
    /// Ordering column shared by all rows with rank one in a partition.
    pub period: String,
    /// Storage columns fixed by active session equalities before ranking.
    pub fixed: Vec<String>,
}

/// A resolved source occurrence, including the storage read by its expansion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSource {
    /// Source occurrence, identified by byte offset within the batch.
    pub occurrence: usize,
    /// User-facing SDBL source including virtual-table arguments.
    pub name: String,
    /// Metadata identity for a persistent source.
    pub object: Option<ObjectId>,
    /// Alias emitted by the compiler.
    pub alias: String,
    /// Physical tables referenced by this source.
    pub storage: Vec<String>,
    /// Table and alias pairs emitted inside an expanded source.
    pub storage_aliases: Vec<(String, String)>,
    /// This occurrence reads a single unwrapped base table.
    pub direct: bool,
    /// Complete branch evidence for an ordinary extension union, empty otherwise.
    pub extension_branches: Box<[ExtensionBranch]>,
    /// Ranking key of an information register slice, if resolved.
    pub slice_key: Option<Box<SliceKey>>,
    /// Eligible movement grouping, distinct from a direct table access.
    pub movement_groups: Option<Box<MovementGroups>>,
    /// All columns required for this direct access.
    pub columns: Vec<String>,
    /// Derived storage aliases mapped to simple base fields for join estimates.
    pub projected: Vec<(String, StageField)>,
    /// Physical columns and their known 1C field names.
    pub labels: Vec<(String, String)>,
    /// Conditions passed to a virtual table before aggregation.
    pub predicates: Vec<StagePredicate>,
    /// This source still carries a session restriction without a separate filter stage.
    pub restricted: bool,
}

/// A direct reference to a field of one source occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageField {
    /// Byte offset of the originating source.
    pub occurrence: usize,
    /// Metadata field ID, when declared.
    pub field: Option<FieldId>,
    /// Qualifier as written in this field path.
    pub qualifier: Option<String>,
    /// Field as written in SDBL.
    pub name: String,
    /// Fixed width of a reference or binary storage member in bytes.
    pub fixed_bytes: Option<usize>,
    /// Whether a plain ordered storage key supports these comparisons.
    pub direct_key: bool,
    /// This equality compares both text operands after trimming trailing ASCII spaces
    /// with PostgreSQL C collation. Column statistics can estimate its selectivity.
    pub trimmed_text_equality: bool,
    /// Physical members.
    pub columns: Vec<String>,
}

/// Operand of a comparison usable in estimation or index analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageOperand {
    /// Field of another source or this one.
    Field(Box<StageField>),
    /// Literal or bound parameter in its storage representation.
    Value {
        /// SDBL spelling.
        label: String,
        /// Canonical value for supported statistic types.
        value: Option<String>,
    },
}

/// Resolved physical inputs of a single-hop PostgreSQL string equality.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceLookup {
    /// Source reference key.
    pub key: StageField,
    /// Direct lookup relation.
    pub table: String,
    /// Target identifier joined to the key.
    pub identifier: String,
    /// Target string column.
    pub column: String,
    /// Bound string before trailing-space normalization.
    pub value: String,
}

/// One numeric input of a SUM or AVG product.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AggregateFactor {
    /// Resolved base column, including through a direct subquery projection.
    pub field: StageField,
    /// Whether a NULL is replaced by numeric zero before multiplication.
    pub null_as_zero: bool,
}

/// Aggregate semantics needed for comparisons with zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AggregateTest {
    /// SUM or AVG of a numeric field or product.
    Product(Vec<AggregateFactor>),
    /// COUNT(*) over all input rows.
    CountAll,
}

/// Conditions preserve their connective and source occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StagePredicate {
    /// Both conditions apply.
    And(Box<Self>, Box<Self>),
    /// Alternative conditions.
    Or(Box<Self>, Box<Self>),
    /// A comparison over a direct field.
    Compare(StageField, String, StageOperand),
    /// Direct BETWEEN with a redacted label and storage-domain bounds.
    IndexRange(StageField, String, Box<[String; 2]>),
    /// Fixed reference compared to a scalar metadata lookup with unknown identifier.
    LookupEquality(StageField),
    /// RTRef and RRRef equality in storage order, with None for a catalog lookup.
    CompoundEquality(StageField, String, Option<String>),
    /// Reference path comparison, including paths without usable storage provenance.
    ReferenceFilter {
        /// Logical field path without the compared value.
        path: String,
        /// Comparison operator.
        op: String,
        /// Proven single-hop lookup, when supported.
        lookup: Option<Box<ReferenceLookup>>,
    },
    /// Join equality between a runtime-typed reference and a fixed reference.
    ReferenceJoin {
        /// Logical field storing the compound reference.
        compound: Box<StageField>,
        /// Opposite logical field with a single reference target.
        fixed: Box<StageField>,
        /// Physical identifier compared with the fixed reference.
        identifier: String,
        /// Physical table number compared with the fixed target type.
        type_column: String,
    },
    /// Strict comparison against a known SQL NULL, retaining field, operator and operand label.
    NullComparison(Box<StageField>, String, String),
    /// Constant truth test after applying any direct negation.
    Truth {
        /// Original operand spelling, including any NOT prefix.
        label: String,
        /// SQL truth value. None denotes a known SQL NULL.
        value: Option<bool>,
    },
    /// Literal false in a predicate context.
    False,
    /// HAVING comparison to a proven numeric zero.
    AggregateZero {
        /// Redacted SDBL spelling.
        label: String,
        /// Operation and resolved inputs.
        test: AggregateTest,
        /// True for a nonzero test, false for equality to zero.
        nonzero: bool,
    },
    /// Redacted display-only expression without selectivity evidence.
    Unsupported(String),
    /// A valid condition outside the estimator's vocabulary.
    Other,
}

/// Logical operations exposed by query analysis.
#[derive(Debug, PartialEq, Eq)]
pub enum StageOperation {
    /// Single source occurrence.
    Source(StageSource),
    /// One row without a FROM clause.
    Constant,
    /// Selection by a condition.
    Filter(StagePredicate),
    /// Selection by active session data separators on a direct storage read.
    SeparationFilter(StagePredicate),
    /// Join kind and optional ON condition.
    Join(String, Option<StagePredicate>),
    /// Group keys, including unresolved computed keys.
    Aggregate(Vec<Option<StageField>>),
    /// Ordinary keys and direct month-end grouping fields.
    MonthlyAggregate(Vec<Option<StageField>>, Vec<StageField>),
    /// Result projection.
    Project,
    /// Ordering.
    Sort,
    /// Duplicate elimination.
    Distinct,
    /// Duplicate elimination on a single resolved projection key.
    DistinctField(Box<StageField>),
    /// Duplicate elimination on several resolved projected fields.
    DistinctFields(Vec<StageField>),
    /// Maximum output rows.
    Limit(u32),
    /// Union, retaining duplicates when true.
    Union(bool),
    /// Tabular-section rows belonging to selected owners.
    Section,
    /// Totals and subtotals.
    Totals,
}

/// A root in a batch consisting of placements followed by one report.
#[derive(Debug, PartialEq, Eq)]
pub struct StatementRoot {
    /// Output stage index.
    pub stage: usize,
    /// True for temporary producers, false for the final SELECT.
    pub placement: bool,
    /// Zero-based producer statements feeding this root directly.
    pub dependencies: Vec<usize>,
}

impl QueryStages {
    /// Match the original batch to this graph without changing text EXPLAIN
    /// or depending on generated root labels. Returns None for other shapes.
    pub fn report_roots(&self, source: &str) -> Option<Vec<StatementRoot>> {
        use super::{ast::StatementAst, parser::Parser};
        use std::collections::{BTreeMap, BTreeSet};
        let tokens = crate::tokenize(source)
            .ok()?
            .into_iter()
            .filter(|t| t.kind != crate::TokenKind::Comment)
            .collect::<Vec<_>>();
        let batch = Parser::new(&tokens, source).parse().ok()?;
        if batch.statements.len() != self.roots.len() || self.roots.is_empty() {
            return None;
        }
        let mut producers = BTreeMap::<usize, usize>::new();
        let mut result = Vec::new();
        for (i, (stmt, (_, stage))) in batch.statements.iter().zip(&self.roots).enumerate() {
            let StatementAst::Query(query) = stmt else {
                return None;
            };
            let placement = query.into.is_some();
            if placement != (i + 1 < self.roots.len()) {
                return None;
            }
            let mut pending = vec![*stage];
            let mut dependencies = BTreeSet::new();
            let mut seen = BTreeSet::new();
            while let Some(node) = pending.pop() {
                if !seen.insert(node) {
                    continue;
                }
                if let Some(&prior) = producers.get(&node) {
                    dependencies.insert(prior);
                } else {
                    pending.extend(&self.stages.get(node)?.inputs);
                }
            }
            producers.insert(*stage, i);
            result.push(StatementRoot {
                stage: *stage,
                placement,
                dependencies: dependencies.into_iter().collect(),
            });
        }
        Some(result)
    }
}

#[cfg(test)]
mod report_tests {
    use super::*;
    #[test]
    fn report_shape_uses_ast_and_stage_edges() {
        let g = QueryStages {
            stages: (0..5usize)
                .map(|i| QueryStage {
                    operation: StageOperation::Aggregate(vec![]),
                    inputs: i.checked_sub(1).into_iter().collect(),
                })
                .collect(),
            roots: (0..5).map(|i| ("ignored".into(), i)).collect(),
            nested: vec![],
        };
        let q = "SELECT 1 AS X INTO T1; SELECT X INTO T2 FROM T1; SELECT X INTO T3 FROM T2; SELECT X INTO T4 FROM T3; SELECT X FROM T4";
        let result = g.report_roots(q).unwrap();
        assert_eq!(result[4].dependencies, [3]);
        assert!(!result[4].placement);
        assert!(g.report_roots(&q.replace(" INTO T2", "")).is_none());
        assert!(
            g.report_roots(&q.replace("SELECT X FROM T4", "SELECT X INTO T5 FROM T4"))
                .is_none()
        );
    }
}
