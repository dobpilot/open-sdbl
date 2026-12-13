//! Targeted optimizer maintenance for the two console explain modes.
use super::{integer, ms_literal, pg_literal, requirements::Needs, text};
use crate::{Cell, DatabaseSession, DbError};
use open_sdbl_plan::TableFacts;
use std::collections::{BTreeMap, BTreeSet};

/// Quote a PostgreSQL identifier, including embedded double quotes.
fn pg_id(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Quote a SQL Server identifier independently of QUOTED_IDENTIFIER.
fn ms_id(name: &str) -> String {
    format!("[{}]", name.replace(']', "]]"))
}

/// Use a short stable name even for long, non-ASCII identifiers.
fn stat_name(table: &str, keys: &[String]) -> String {
    // Separate names by a byte that cannot appear in a database identifier.
    let bytes = std::iter::once(table)
        .chain(keys.iter().map(String::as_str))
        .flat_map(|name| name.bytes().chain([0]));
    let hash = bytes.fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("open_sdbl_{hash:016x}")
}

/// Build a qualified PostgreSQL extended-statistics definition on catalog columns.
fn pg_create(table: &str, keys: &[String]) -> String {
    let name = stat_name(table, keys);
    let columns = keys.iter().map(|k| pg_id(k)).collect::<Vec<_>>().join(", ");
    format!(
        "CREATE STATISTICS IF NOT EXISTS public.{name} (ndistinct) ON {columns} FROM public.{}",
        pg_id(table)
    )
}

/// Build a SQL Server definition with a histogram on its first key.
fn ms_create(table: &str, keys: &[String]) -> String {
    let name = stat_name(table, keys);
    let columns = keys.iter().map(|k| ms_id(k)).collect::<Vec<_>>().join(", ");
    format!(
        "CREATE STATISTICS {name} ON [dbo].{} ({columns})",
        ms_id(table)
    )
}

impl DatabaseSession {
    /// Issue one dedicated maintenance command under the existing connection limits.
    async fn maintain(&mut self, sql: &str) -> Result<(), DbError> {
        match self {
            Self::Postgres(s) => s.maintain_statistics(sql).await,
            Self::MsSql(s) => s.maintain_statistics(sql).await,
        }
    }

    /// Collect all missing facts for a table once, then let the caller reload its catalog.
    pub(super) async fn collect_missing(
        &mut self,
        table: &str,
        facts: &TableFacts,
        missing: &Needs,
        notices: &mut Vec<String>,
        warnings: &mut Vec<String>,
    ) -> Result<bool, DbError> {
        if facts.columns.is_empty()
            || (facts.rows.is_some() && missing.columns.is_empty() && missing.groups.is_empty())
        {
            return Ok(false);
        }
        if self.transaction_active().await? {
            return Err(DbError::Database(
                "statistics collection skipped during explicit transaction".into(),
            ));
        }
        match self {
            Self::Postgres(_) => {
                self.collect_pg(table, facts, missing, notices, warnings)
                    .await
            }
            Self::MsSql(_) => self.collect_ms(table, missing, notices, warnings).await,
        }
    }

    /// Reuse existing extended objects even if they have not yet been populated.
    async fn collect_pg(
        &mut self,
        table: &str,
        facts: &TableFacts,
        missing: &Needs,
        notices: &mut Vec<String>,
        warnings: &mut Vec<String>,
    ) -> Result<bool, DbError> {
        let mut analyze = facts.rows.is_none() || !missing.columns.is_empty();
        for keys in &missing.groups {
            // PostgreSQL supports up to eight columns in one extended statistics object.
            if keys.len() > super::requirements::PG_MAX_KEYS {
                warnings.push(format!("{table}: joint statistics exceed eight columns"));
                continue;
            }
            let ordinals = keys
                .iter()
                .map(|key| facts.columns[key].ordinal.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_statistic_ext x
                JOIN pg_catalog.pg_class c ON c.oid=x.stxrelid
                JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
                WHERE n.nspname='public' AND c.relname={} AND 'd'=ANY(x.stxkind)
                AND x.stxkeys::smallint[] @> ARRAY[{ordinals}]::smallint[]
                AND cardinality(x.stxkeys::smallint[])={})",
                pg_literal(table),
                keys.len()
            );
            let rows = self.query(&sql, 1).await?;
            if !matches!(
                rows.first().and_then(|row| row.first()),
                Some(Cell::Bool(true))
            ) {
                // A failed definition must not prevent ordinary column collection.
                if let Err(e) = self.maintain(&pg_create(table, keys)).await {
                    warnings.push(format!("{table}: CREATE STATISTICS: {e}"));
                    if self.is_dead() {
                        return Ok(false);
                    }
                    continue;
                }
                notices.push(format!("{table}: CREATE STATISTICS ({})", keys.join(", ")));
            }
            analyze = true;
        }
        // Populate both the ordinary distributions and all missing joint objects in one scan.
        if analyze {
            self.maintain(&format!("ANALYZE public.{}", pg_id(table)))
                .await?;
            notices.push(format!("{table}: ANALYZE requested"));
        }
        Ok(analyze)
    }

    /// Identify already defined SQL Server statistics and populate only missing targets.
    async fn collect_ms(
        &mut self,
        table: &str,
        missing: &Needs,
        notices: &mut Vec<String>,
        warnings: &mut Vec<String>,
    ) -> Result<bool, DbError> {
        let qualified = format!("[dbo].{}", ms_id(table));
        let sql = format!("SELECT s.name, c.name, sc.stats_column_id, CONVERT(bit,CASE WHEN STATS_DATE(s.object_id,s.stats_id) IS NULL THEN 0 ELSE 1 END)
            FROM sys.stats s JOIN sys.stats_columns sc ON sc.object_id=s.object_id AND sc.stats_id=s.stats_id
            JOIN sys.columns c ON c.object_id=sc.object_id AND c.column_id=sc.column_id
            WHERE s.object_id=OBJECT_ID({},N'U') AND s.has_filter=0 ORDER BY s.stats_id,sc.stats_column_id",ms_literal(&qualified));
        let mut existing = BTreeMap::<String, (Vec<String>, bool)>::new();
        for row in self.query(&sql, 4).await? {
            let item = existing.entry(text(&row[0])?).or_default();
            if integer(&row[2]) != Some(item.0.len() + 1) {
                return Err(DbError::Data(
                    "incomplete SQL Server statistics keys".into(),
                ));
            }
            item.0.push(text(&row[1])?);
            item.1 = row[3] == Cell::Bool(true);
        }

        // A joint object also supplies its leading histogram. Update each object once.
        let mut updated = BTreeSet::new();
        let mut supplied = BTreeSet::new();
        let mut changed = false;
        let singles = missing.columns.iter().map(std::slice::from_ref);
        for keys in missing.groups.iter().map(Vec::as_slice).chain(singles) {
            if keys.len() == 1 && supplied.contains(&keys[0]) {
                continue;
            }
            let found = existing.iter().find(|(_, (cols, _))| {
                cols.len() >= keys.len() && cols[..keys.len()].iter().all(|c| keys.contains(c))
            });
            let (command, first) = if let Some((name, (cols, populated))) = found {
                // Never overwrite populated objects when their data could not be decoded.
                if *populated {
                    warnings.push(format!(
                        "{table}: populated statistics unavailable for {}",
                        keys.join(", ")
                    ));
                    continue;
                }
                if !updated.insert(name) {
                    continue;
                }
                (
                    format!("UPDATE STATISTICS {qualified} {}", ms_id(name)),
                    &cols[0],
                )
            } else {
                (ms_create(table, keys), &keys[0])
            };
            // Isolate failures on unsupported columns and keep existing evidence.
            match self.maintain(&command).await {
                Ok(()) => {
                    supplied.insert(first.clone());
                    notices.push(command);
                    changed = true;
                }
                Err(e) => {
                    warnings.push(format!("{table}: statistics on {}: {e}", keys.join(", ")));
                    if self.is_dead() {
                        break;
                    }
                }
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
#[path = "../tests/plan_statistics.rs"]
mod tests;
