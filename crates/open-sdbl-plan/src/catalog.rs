//! Catalog evidence supplied by the caller.
use std::collections::BTreeMap;

/// Relation facts keyed by exact catalog spelling.
pub type Catalog = BTreeMap<String, TableFacts>;
/// Statistics and visible indexes for one physical relation.
#[derive(Debug, Default)]
pub struct TableFacts {
    /// Physical inputs available only on PostgreSQL.
    pub postgres: Option<PostgresCosts>,
    /// Estimated base row count, including nulls and repeated values.
    pub rows: Option<f64>,
    /// Joint distinct counts, keyed by sorted column names.
    pub joint_distinct: BTreeMap<Vec<String>, f64>,
    /// Column facts keyed by storage name.
    pub columns: BTreeMap<String, ColumnFacts>,
    /// Indexes visible to the catalog reader.
    pub indexes: Vec<IndexFacts>,
    /// Complete index inventory obtained with sufficient catalog visibility.
    pub indexes_known: bool,
}
/// Page counts and session cost parameters for comparative access estimates.
#[derive(Debug, Default)]
pub struct PostgresCosts {
    /// Estimated heap size in blocks.
    pub pages: f64,
    /// Estimated B-tree sizes in blocks.
    pub index_pages: BTreeMap<String, f64>,
    /// Correlation between column order and physical row order.
    pub correlation: BTreeMap<String, f64>,
    /// Average stored column widths in bytes.
    pub widths: BTreeMap<String, f64>,
    /// Planner cache assumption in blocks.
    pub cache_pages: f64,
    /// Relative price of random access.
    pub random_page: f64,
    /// Relative price of sequential access.
    pub seq_page: f64,
    /// Cost of processing one heap tuple.
    pub cpu_tuple: f64,
    /// Cost of processing one index tuple.
    pub cpu_index_tuple: f64,
    /// Cost of one comparison.
    pub cpu_operator: f64,
}
/// Statistics for one physical column in the base population.
#[derive(Debug, Default)]
pub struct ColumnFacts {
    /// Catalog constraint excluding NULL, independent of sampled null fractions.
    pub not_null: bool,
    /// Position in catalog order, used to break key-order ties.
    pub ordinal: usize,
    /// Maximum key bytes for a column of a supported ordinary ordered type.
    pub key_bytes: Option<usize>,
    /// Estimated number of distinct non-null values.
    pub distinct: Option<f64>,
    /// Fraction of base rows whose value is null.
    pub null_fraction: Option<f64>,
    /// Values and fractions of all table rows.
    pub frequent: Vec<(String, f64)>,
    /// Ordered upper bounds and cumulative fractions for range estimates.
    pub histogram: Vec<(String, f64)>,
    /// Numeric comparison, or ISO date comparison; text collation is unknown.
    pub ordering: Option<ValueOrder>,
}
/// Comparison semantics for values supplied by the catalog reader.
#[derive(Debug, Clone, Copy)]
pub enum ValueOrder {
    /// Canonical Boolean storage literals, ordered false before true.
    Boolean,
    /// Exact ordering of decimal values, including scientific notation.
    Number,
    /// Ordering of ISO dates and timestamps in storage time.
    Date,
    /// Equality uses the database collation.
    CollatedText,
}
/// Catalog description of an existing storage index.
#[derive(Debug, Default)]
pub struct IndexFacts {
    /// Physical index name.
    pub name: String,
    /// Search columns in index order.
    pub keys: Vec<String>,
    /// Additional columns available as payload.
    pub included: Vec<String>,
    /// SQL Server clustered rowstore contains the complete base row.
    pub clustered: bool,
    /// True for a ready, enabled ordinary ordered index.
    pub usable: bool,
    /// The provider enforces uniqueness of the full key on indexed rows.
    pub unique: bool,
    /// Expression, predicate, collation or opclass applicability is uncertain.
    pub conditional: bool,
}
