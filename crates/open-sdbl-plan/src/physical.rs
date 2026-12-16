//! Decode provider plans and associate their evidence with logical stages.
mod compare;
pub use compare::postgres_comparisons;
mod mssql;
mod postgres;
mod predicate;
mod refine;
use crate::Catalog;
pub use mssql::mssql;
pub use postgres::{postgres, postgres_json};
pub use refine::{AccessEvidence, MappedPredicate, Refinement, refine};

/// Access path or lookup relationship established by the decoded provider plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// PostgreSQL index-only access.
    IndexOnly,
    /// PostgreSQL bitmap-producing index access.
    BitmapIndex,
    /// PostgreSQL access that visits base rows.
    BaseRow,
    /// SQL Server key or RID lookup.
    Lookup,
    /// SQL Server index access that drives a linked lookup.
    LookupDriver,
    /// SQL Server table or clustered rowstore access.
    BaseStorage,
    /// A base lookup could not be linked to a unique driving access.
    AmbiguousLookup,
}

/// A physical column and the range variable or table that qualifies it.
#[derive(Debug, PartialEq, Eq)]
pub struct ColumnRef {
    /// Explicit relation qualifier when the provider supplies one.
    pub qualifier: Option<String>,
    /// Unescaped storage column name.
    pub column: String,
}

/// A provider predicate retaining both its text and supported column references.
#[derive(Debug)]
pub struct Predicate {
    /// Provider-assigned role such as an index condition or residual filter.
    pub role: String,
    /// Native expression or list of Showplan seek keys.
    pub expression: String,
    /// Direct column references extracted from the native predicate.
    pub columns: Vec<ColumnRef>,
}

/// Maximum encoded size of a plan accepted by either decoder.
pub const MAX_PLAN_BYTES: usize = 8 * 1024 * 1024;
const MAX_OPERATORS: usize = 16_384;
const MAX_DEPTH: usize = 128;
/// Optional PostgreSQL estimates for a single operation. Costs use planner units.
#[derive(Debug, Default)]
pub struct PostgresDetails {
    /// Estimated cost before the first row.
    pub startup_cost: Option<f64>,
    /// Estimated cumulative cost to produce all rows.
    pub total_cost: Option<f64>,
    /// Estimated average output width in bytes.
    pub width: Option<u64>,
    /// Parallel workers requested by the planner.
    pub workers: Option<u64>,
    /// Native join semantics, such as Left or Inner.
    pub join_type: Option<String>,
    /// Native aggregate strategy, such as Hashed or Sorted.
    pub strategy: Option<String>,
    /// Native grouping expressions in provider order. May contain literals.
    pub group_keys: Vec<String>,
}

impl PostgresDetails {
    /// An exact identifier path for a simple grouping key, excluding computed values.
    pub fn group_column(&self, index: usize) -> Option<ColumnRef> {
        predicate::direct_column(self.group_keys.get(index)?)
    }
}

/// Native evidence for one physical operator, independent of any catalog snapshot.
#[derive(Debug, Default)]
pub struct Operator {
    /// Additional estimates when this is a PostgreSQL operator.
    pub postgres: Option<Box<PostgresDetails>>,
    /// Native name, including decoded Showplan lookup variants.
    pub operation: String,
    /// A named PostgreSQL subplan or SQL Server statement.
    pub label: Option<String>,
    /// Estimated output rows per invocation.
    pub rows: Option<f64>,
    /// Physical schema when supplied.
    pub schema: Option<String>,
    /// Physical relation name.
    pub table: Option<String>,
    /// Range variable of this access.
    pub alias: Option<String>,
    /// Index chosen by the provider.
    pub index: Option<String>,
    /// Access property established by the native plan alone.
    pub access: Option<Access>,
    /// Native predicates and their physical column references.
    pub predicates: Vec<Predicate>,
    /// Children in the order reported by the provider.
    pub inputs: Vec<Operator>,
    /// Columns returned by this access, where reported by SQL Server.
    pub output: Vec<String>,
}
/// Enforce shared operator count and nesting limits.
fn budget(depth: usize, count: &mut usize) -> Result<(), String> {
    *count += 1;
    if depth > MAX_DEPTH || *count > MAX_OPERATORS {
        return Err("estimated plan exceeds operator limits".into());
    }
    Ok(())
}

/// Catalog-dependent coverage of a nonclustered SQL Server access.
#[derive(Debug, PartialEq, Eq)]
pub enum IndexCoverage {
    /// All reported output values are present and no base lookup is linked.
    Covering,
    /// The catalog or output list provides insufficient evidence.
    Unknown,
}

/// Evaluate a decoded access against this snapshot. Native access properties,
/// including linked lookups, remain available on [`Operator::access`].
pub fn coverage(op: &Operator, catalog: &Catalog) -> Option<IndexCoverage> {
    // Native access and lookup classifications take precedence over catalog evidence.
    if op.access.is_some() || !matches!(op.operation.as_str(), "Index Scan" | "Index Seek") {
        return None;
    }

    // Match the index in the supported schema and verify each required output column.
    let index = op
        .table
        .as_ref()
        .and_then(|name| catalog.get(name))
        .filter(|_| op.schema.as_deref().is_none_or(|schema| schema == "dbo"))
        .and_then(|table| {
            table
                .indexes
                .iter()
                .find(|i| Some(&i.name) == op.index.as_ref())
        });
    let covered = !op.output.is_empty()
        && index.is_some_and(|i| {
            op.output
                .iter()
                .all(|c| i.keys.contains(c) || i.included.contains(c))
        });
    Some(if covered {
        IndexCoverage::Covering
    } else {
        IndexCoverage::Unknown
    })
}
