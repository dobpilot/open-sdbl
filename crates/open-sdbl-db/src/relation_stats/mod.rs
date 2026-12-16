//! Read-only measurements of resolved physical tables.
mod database;
mod format;
mod model;
mod mssql;
mod postgres;
mod resolve;
#[cfg(test)]
mod tests;

pub use database::DatabaseSize;
pub use format::pretty_size;
pub use model::*;
pub use resolve::RelationResolver;

use crate::{Cell, DatabaseDialect, DatabaseSession, DbError, RowFlow};
use std::collections::{BTreeMap, BTreeSet};

const BATCH_SIZE: usize = 512;
type Batch = BTreeMap<String, Option<RelationStats>>;

impl DatabaseSession {
    /// Read current measurements for a deduplicated inventory in this database.
    /// PostgreSQL measures table storage including TOAST and reports the main fork
    /// separately. SQL Server counts used rowstore pages, including clustered
    /// storage in the table size. Only PostgreSQL supplies a main fork.
    /// Dates are UTC on PostgreSQL and server local on SQL Server.
    ///
    /// Uses ordinary read-only catalog queries with the session's timeouts.
    /// No row scans or optimizer maintenance are requested. Consult
    /// [RelationStatistics::issues] for incomplete observations.
    ///
    /// # Errors
    /// Returns the driver error if the session can no longer be used.
    pub async fn relation_statistics(
        &mut self,
        targets: &BTreeSet<RelationKey>,
    ) -> Result<RelationStatistics, DbError> {
        read_batches(targets, self.dialect(), self).await
    }
}

// The returned future must be Send so the gateway can await it on its client task.
trait BatchReader {
    fn read_batch(
        &mut self,
        keys: &[&RelationKey],
    ) -> impl Future<Output = Result<Option<Batch>, DbError>> + Send;
}
impl BatchReader for DatabaseSession {
    async fn read_batch(&mut self, keys: &[&RelationKey]) -> Result<Option<Batch>, DbError> {
        let dialect = self.dialect();
        let sql = match dialect {
            DatabaseDialect::Postgres => postgres::query(keys),
            DatabaseDialect::MsSql { .. } => mssql::query(keys),
        };
        let mut rows = Batch::new();
        let result = self
            .query_each(&sql, 6, |row| {
                if let Some(name) = row[0].as_text() {
                    rows.entry(name.to_ascii_lowercase())
                        .and_modify(|v| *v = None)
                        .or_insert_with(|| Some(decode(&row, dialect)));
                }
                Ok(RowFlow::Continue)
            })
            .await;
        match result {
            Ok(()) => Ok(Some(rows)),
            Err(e) if self.is_dead() => Err(e),
            Err(_) => Ok(None),
        }
    }
}

async fn read_batches(
    targets: &BTreeSet<RelationKey>,
    dialect: DatabaseDialect,
    reader: &mut impl BatchReader,
) -> Result<RelationStatistics, DbError> {
    let mut report = RelationStatistics::default();
    let valid = targets
        .iter()
        .filter(|k| k.schema == dialect.relation_schema())
        .collect::<Vec<_>>();
    for keys in valid.chunks(BATCH_SIZE) {
        let Some(mut rows) = reader.read_batch(keys).await? else {
            report.issues.push(StatisticsIssue::ReadFailed);
            return Ok(report);
        };
        for key in keys {
            if let Some(Some(stats)) = rows.remove(key.table()) {
                report.relations.insert((*key).clone(), stats);
            }
        }
    }
    if report.relations.len() != targets.len() {
        report.issues.push(StatisticsIssue::Incomplete);
    }
    Ok(report)
}

fn decode(row: &[Cell], dialect: DatabaseDialect) -> RelationStats {
    let size = |c: &Cell| ByteSize::new(c.render().parse().ok()?);
    RelationStats {
        main_bytes: size(&row[1]),
        table_bytes: size(&row[2]),
        index_bytes: size(&row[3]),
        estimated_rows: row[4].render().parse().ok(),
        stats_updated: match row[5] {
            Cell::DateTime(t) => Some(match dialect {
                DatabaseDialect::Postgres => StatisticsTimestamp::Utc(t),
                DatabaseDialect::MsSql { .. } => StatisticsTimestamp::ServerLocal(t),
            }),
            _ => None,
        },
    }
}
