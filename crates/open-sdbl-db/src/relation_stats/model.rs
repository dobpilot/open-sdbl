use crate::DateTimeParts;
use std::{collections::BTreeMap, fmt};

/// A verified physical identity in the provider's 1C schema.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct RelationKey {
    pub(super) schema: &'static str,
    pub(super) table: String,
}

impl RelationKey {
    /// Provider schema containing the table.
    pub fn schema(&self) -> &str {
        self.schema
    }
    /// Physical table name as normalized by the live catalog.
    pub fn table(&self) -> &str {
        &self.table
    }
}

/// A nonnegative byte count representable by a PostgreSQL bigint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ByteSize(i64);

impl ByteSize {
    /// Reject negative measurements.
    pub fn new(value: i64) -> Option<Self> {
        (value >= 0).then_some(Self(value))
    }
    /// Return the exact count in bytes.
    pub fn bytes(self) -> i64 {
        self.0
    }
}

/// Last recorded statistics update, with the provider's time basis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StatisticsTimestamp {
    /// PostgreSQL analyze time converted to UTC.
    Utc(DateTimeParts),
    /// SQL Server STATS_DATE without a known UTC offset.
    ServerLocal(DateTimeParts),
}

impl fmt::Display for StatisticsTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (p, suffix) = match self {
            Self::Utc(p) => (p, "Z"),
            Self::ServerLocal(p) => (p, ""),
        };
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{suffix}",
            p.year, p.month, p.day, p.hour, p.minute, p.second
        )
    }
}

/// Independent observations. Missing values carry no evidence of emptiness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RelationStats {
    /// Main fork only, when supported.
    pub main_bytes: Option<ByteSize>,
    /// Table including auxiliary storage.
    pub table_bytes: Option<ByteSize>,
    /// Attached secondary indexes.
    pub index_bytes: Option<ByteSize>,
    /// Approximate number of rows in base storage.
    pub estimated_rows: Option<u64>,
    /// Latest known statistics update, independent of acquisition time.
    pub stats_updated: Option<StatisticsTimestamp>,
}

impl RelationStats {
    /// Combined footprint when both terms and their sum are representable.
    pub fn total_bytes(&self) -> Option<ByteSize> {
        ByteSize::new(self.table_bytes?.0.checked_add(self.index_bytes?.0)?)
    }
}

/// A recoverable failure without provider diagnostics or physical identifiers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum StatisticsIssue {
    /// A catalog read failed. Only earlier complete batches were retained.
    ReadFailed,
    /// The catalog did not identify every requested table uniquely.
    Incomplete,
}

/// Measurements for one invocation, scoped to its metadata snapshot.
#[derive(Debug, Default)]
pub struct RelationStatistics {
    pub(super) relations: BTreeMap<RelationKey, RelationStats>,
    pub(super) issues: Vec<StatisticsIssue>,
}
impl RelationStatistics {
    /// Look up one verified physical identity.
    pub fn get(&self, key: &RelationKey) -> Option<&RelationStats> {
        self.relations.get(key)
    }
    /// Iterate over observed tables in deterministic key order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&RelationKey, &RelationStats)> {
        self.relations.iter()
    }
    /// Recoverable problems encountered during this operation.
    pub fn issues(&self) -> &[StatisticsIssue] {
        &self.issues
    }
}
