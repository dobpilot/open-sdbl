//! Acquire statistics and optional optimizer evidence on the console connection.
mod collect;
mod requirements;
use crate::{Cell, DatabaseSession, DbError, RowFlow};
use open_sdbl::query::analysis::{QueryStages, StageOperation};
use open_sdbl_plan::{Catalog, ColumnFacts, IndexFacts, TableFacts, ValueOrder};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

impl DatabaseSession {
    /// Reads only the catalog and existing statistics of referenced storage tables.
    /// Missing facts are retained as unknown and reported alongside usable results.
    pub async fn plan_statistics(&mut self, stages: &QueryStages) -> (Catalog, Vec<String>) {
        let (catalog, _, warnings) = self.read_plan_statistics(stages, false).await;
        (catalog, warnings)
    }

    /// Collect missing optimizer statistics for a compiled explain graph.
    ///
    /// This can persist database statistics and scan referenced tables under
    /// the current login. Returns the reloaded catalog, maintenance messages
    /// and diagnostics. Ordinary callers can use [Self::plan_statistics] for reads only.
    pub async fn collect_plan_statistics(
        &mut self,
        stages: &QueryStages,
    ) -> (Catalog, Vec<String>, Vec<String>) {
        self.read_plan_statistics(stages, true).await
    }

    /// Share catalog acquisition between read-only callers and automatic maintenance.
    async fn read_plan_statistics(
        &mut self,
        stages: &QueryStages,
        collect: bool,
    ) -> (Catalog, Vec<String>, Vec<String>) {
        let needs = requirements::requirements(stages);
        let mut requested = BTreeMap::<&str, BTreeSet<&str>>::new();
        for stage in &stages.stages {
            if let StageOperation::Source(s) = &stage.operation {
                for table in &s.storage {
                    requested
                        .entry(table)
                        .or_default()
                        .extend(s.columns.iter().map(String::as_str));
                }
            }
        }
        // An implicit reference join has no standalone logical source stage.
        for table in needs.keys() {
            requested.entry(table).or_default();
        }
        let mut catalog = Catalog::new();
        let mut notices = Vec::new();
        let mut warnings = Vec::new();
        for (table, mut cols) in requested {
            if self.is_dead() {
                break;
            }
            let target = needs.get(table);
            if let Some(target) = target {
                cols.extend(target.columns.iter().map(String::as_str));
                // Read the period histogram only when it is the entire ranking key.
                for (keys, _) in &target.slices {
                    if let [key] = keys.as_slice() {
                        cols.insert(key);
                    }
                }
            }
            // Never interpret a catalog read failure as evidence that an object is missing.
            let mut facts = TableFacts::default();
            if let Err(e) = self.read_table_statistics(table, &cols, &mut facts).await {
                warnings.push(format!("{table}: {e}"));
            } else if collect && let Some(target) = target {
                let postgres = matches!(self, Self::Postgres(_));
                let mut missing = target.missing_for(&facts, postgres);
                // One follow-up pass can use marginal evidence populated by the first ANALYZE.
                for pass in 0..2 {
                    let changed = self
                        .collect_missing(table, &facts, &missing, &mut notices, &mut warnings)
                        .await;
                    match changed {
                        Ok(true) if !self.is_dead() => {}
                        Ok(_) => break,
                        Err(e) => {
                            warnings.push(format!("{table}: statistics collection: {e}"));
                            break;
                        }
                    }
                    // Replace the snapshot only after a successful reload.
                    let mut refreshed = TableFacts::default();
                    if let Err(e) = self
                        .read_table_statistics(table, &cols, &mut refreshed)
                        .await
                    {
                        warnings.push(format!("{table}: statistics reload: {e}"));
                        break;
                    }
                    facts = refreshed;
                    let remaining = target.missing_for(&facts, postgres);
                    // Never repeat a failed or already attempted definition.
                    if pass == 0
                        && postgres
                        && !target.movements.is_empty()
                        && let Some(next) = missing.follow_up(&remaining)
                    {
                        missing = next;
                        continue;
                    }
                    if facts.rows.is_none()
                        || !remaining.columns.is_empty()
                        || !remaining.groups.is_empty()
                    {
                        warnings.push(format!(
                            "{table}: statistics still missing after collection"
                        ));
                    }
                    break;
                }
            }
            catalog.insert(table.to_owned(), facts);
        }
        (catalog, notices, warnings)
    }

    /// Acquire a single provider snapshot without performing any maintenance.
    async fn read_table_statistics(
        &mut self,
        table: &str,
        cols: &BTreeSet<&str>,
        facts: &mut TableFacts,
    ) -> Result<(), DbError> {
        match self {
            Self::Postgres(_) => self.pg_statistics(table, cols, facts).await,
            Self::MsSql(_) => self.ms_statistics(table, cols, facts).await,
        }
    }

    /// Requests the native estimated plan for a compiler-generated SELECT.
    pub async fn estimated_plan(&mut self, sql: &str) -> Result<String, DbError> {
        match self {
            Self::Postgres(s) => s.estimated_plan(sql).await,
            Self::MsSql(s) => s.estimated_plan(sql).await,
        }
    }

    async fn pg_statistics(
        &mut self,
        table: &str,
        requested: &BTreeSet<&str>,
        facts: &mut TableFacts,
    ) -> Result<(), DbError> {
        let name = pg_literal(table);
        let columns = requested
            .iter()
            .map(|name| pg_literal(name))
            .collect::<Vec<_>>()
            .join(", ");
        let relevant = if requested.is_empty() {
            "FALSE".to_owned()
        } else {
            format!("s.attname IN ({columns})")
        };
        let relation = format!(
            "(SELECT c.oid FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public' AND c.relname={name})"
        );
        let sql = format!("SELECT c.reltuples::float8, a.attname::text, a.attnum::int, t.typname::text,
            CASE WHEN a.attlen>0 THEN a.attlen::int WHEN t.typname IN ('varchar','bpchar') AND a.atttypmod>4 THEN (a.atttypmod::bigint-4)*4 END,
            s.n_distinct::float8,s.null_frac::float8, to_json(s.most_common_vals)::text, to_json(s.most_common_freqs)::text,to_json(s.histogram_bounds)::text, a.attnotnull,
            c.relpages,s.correlation::float8,s.avg_width,
            (SELECT setting::float8 FROM pg_catalog.pg_settings WHERE name='effective_cache_size'),
            current_setting('random_page_cost')::float8,current_setting('seq_page_cost')::float8,
            current_setting('cpu_tuple_cost')::float8,current_setting('cpu_index_tuple_cost')::float8,
            current_setting('cpu_operator_cost')::float8
            FROM pg_catalog.pg_class c JOIN pg_catalog.pg_attribute a ON c.oid=a.attrelid
            JOIN pg_catalog.pg_type t ON t.oid=a.atttypid
            LEFT JOIN pg_catalog.pg_stats s ON s.schemaname='public' AND s.tablename=c.relname AND s.attname=a.attname AND s.inherited=(c.relkind='p') AND {relevant}
            WHERE c.oid={relation} AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum");
        self.query_each(&sql, 20, |r| {
            if facts.columns.is_empty() {
                facts.postgres = (|| {
                    Some(open_sdbl_plan::PostgresCosts {
                        pages: number(&r[11])?,
                        cache_pages: number(&r[14])?,
                        random_page: number(&r[15])?,
                        seq_page: number(&r[16])?,
                        cpu_tuple: number(&r[17])?,
                        cpu_index_tuple: number(&r[18])?,
                        cpu_operator: number(&r[19])?,
                        ..Default::default()
                    })
                })();
            }
            if let Some(pg) = &mut facts.postgres {
                if let Some(c) = number(&r[12]) {
                    pg.correlation.insert(text(&r[1])?, c);
                }
                if let Some(w) = number(&r[13]) {
                    pg.widths.insert(text(&r[1])?, w);
                }
            }
            facts.rows = number(&r[0]).filter(|n| *n >= 0.);
            let mut col = ColumnFacts {
                not_null: r[10] == Cell::Bool(true),
                ordinal: integer(&r[2]).unwrap_or_default(),
                ..Default::default()
            };
            let ty = r[3].as_text().unwrap_or_default();
            if matches!(
                ty,
                "int2"
                    | "int4"
                    | "int8"
                    | "float4"
                    | "float8"
                    | "bool"
                    | "date"
                    | "timestamp"
                    | "uuid"
                    | "varchar"
                    | "bpchar"
                    | "numeric"
                    | "bytea"
            ) {
                col.key_bytes = integer(&r[4]);
                // A 1C reference in bytea is variable-width in the database.
                // Its width cannot be established from the catalog type alone.
            }
            col.ordering = ordering(ty);
            col.distinct = number(&r[5]).and_then(|d| {
                if d < 0. {
                    facts.rows.map(|n| n * -d)
                } else {
                    Some(d)
                }
            });
            col.null_fraction = number(&r[6]);
            let frequencies = json_array(&r[8]);
            col.frequent = json_array(&r[7])
                .iter()
                .zip(&frequencies)
                .filter_map(|(v, f)| Some((statistic_value(ty, &json_scalar(v)?), f.as_f64()?)))
                .collect();
            let bounds = json_array(&r[9]);
            let remaining = (1.
                - col.null_fraction.unwrap_or(0.)
                - col.frequent.iter().map(|(_, f)| f).sum::<f64>())
            .max(0.);
            if bounds.len() > 1 {
                for (i, bound) in bounds.iter().enumerate() {
                    if let Some(v) = json_scalar(bound) {
                        col.histogram.push((
                            v.replace('T', " "),
                            remaining * i as f64 / (bounds.len() - 1) as f64,
                        ));
                    }
                }
            }
            facts.columns.insert(text(&r[1])?, col);
            Ok(RowFlow::Continue)
        })
        .await?;
        let sql = format!("SELECT i.relname::text, (x.indisvalid AND x.indisready AND am.amname='btree'),
            (x.indpred IS NOT NULL OR x.indexprs IS NOT NULL OR (k.ord<=x.indnkeyatts AND (NOT COALESCE(op.opcdefault,false) OR x.indcollation[k.ord::int-1]<>a.attcollation))),
            k.ord<=x.indnkeyatts, a.attname::text, (x.indisunique AND x.indimmediate),i.relpages
            FROM pg_catalog.pg_index x JOIN pg_catalog.pg_class i ON i.oid=x.indexrelid JOIN pg_catalog.pg_am am ON am.oid=i.relam
            CROSS JOIN LATERAL unnest(x.indkey) WITH ORDINALITY AS k(num,ord)
            LEFT JOIN pg_catalog.pg_attribute a ON a.attrelid=x.indrelid AND a.attnum=k.num
            LEFT JOIN pg_catalog.pg_opclass op ON op.oid=x.indclass[k.ord::int-1]
            WHERE x.indrelid={relation} ORDER BY i.oid,k.ord");
        self.read_indexes(&sql, facts).await?;
        facts.indexes_known = !facts.columns.is_empty();
        let sql = format!(
            "SELECT n_distinct::text FROM pg_catalog.pg_stats_ext WHERE schemaname='public' AND tablename={name} AND n_distinct IS NOT NULL"
        );
        self.query_each(&sql, 1, |r| {
            if let Some(values) = r[0]
                .as_text()
                .and_then(|s| serde_json::from_str::<BTreeMap<String, f64>>(s).ok())
            {
                for (attnums, ndv) in values {
                    let keys: Option<Vec<_>> = attnums
                        .split(',')
                        .map(|s| {
                            let ordinal = s.trim().parse::<usize>().ok()?;
                            facts
                                .columns
                                .iter()
                                .find(|(_, col)| col.ordinal == ordinal)
                                .map(|(key, _)| key.clone())
                        })
                        .collect();
                    if let Some(mut keys) = keys {
                        keys.sort();
                        facts.joint_distinct.insert(keys, ndv);
                    }
                }
            }
            Ok(RowFlow::Continue)
        })
        .await?;
        Ok(())
    }

    async fn read_indexes(&mut self, sql: &str, facts: &mut TableFacts) -> Result<(), DbError> {
        // Keep included columns outside the enforced key on both providers.
        let postgres = matches!(self, Self::Postgres(_));
        self.query_each(sql, if postgres { 7 } else { 6 }, |row| {
            let name = text(&row[0])?;
            if !facts.indexes.last().is_some_and(|i| i.name == name) {
                if postgres
                    && let Some(pg) = &mut facts.postgres
                    && let Some(pages) = number(&row[6])
                {
                    pg.index_pages.insert(name.clone(), pages);
                }
                facts.indexes.push(IndexFacts {
                    name,
                    usable: row[1] == Cell::Bool(true),
                    unique: row[5] == Cell::Bool(true),
                    ..Default::default()
                });
            }
            let index = facts.indexes.last_mut().expect("index just inserted");
            index.conditional |= index.usable && row[2] != Cell::Bool(false);
            if let Some(column) = row[4].as_text() {
                if row[3] == Cell::Bool(true) {
                    &mut index.keys
                } else {
                    &mut index.included
                }
                .push(column.to_owned());
            }
            Ok(RowFlow::Continue)
        })
        .await
    }

    async fn ms_statistics(
        &mut self,
        table: &str,
        requested: &BTreeSet<&str>,
        facts: &mut TableFacts,
    ) -> Result<(), DbError> {
        let qualified = format!("[dbo].[{}]", table.replace(']', "]]"));
        let name = ms_literal(&qualified);
        let object = format!("OBJECT_ID({name}, N'U')");
        let sql = format!("SELECT (SELECT SUM(CONVERT(float,p.rows)) FROM sys.partitions p WHERE p.object_id=c.object_id AND p.index_id IN (0,1)),
            c.name,c.column_id,TYPE_NAME(c.system_type_id),c.max_length,
            HAS_PERMS_BY_NAME({name},'OBJECT','VIEW DEFINITION'),
            (SELECT TOP (1) st.name FROM sys.stats st JOIN sys.stats_columns sc ON sc.object_id=st.object_id AND sc.stats_id=st.stats_id
            WHERE st.object_id=c.object_id AND sc.column_id=c.column_id AND sc.stats_column_id=1 AND st.has_filter=0 AND STATS_DATE(st.object_id,st.stats_id) IS NOT NULL ORDER BY st.stats_id), CONVERT(int,c.is_nullable)
            FROM sys.columns c WHERE c.object_id={object} ORDER BY c.column_id");
        let mut histograms = Vec::new();
        let mut visible = false;
        self.query_each(&sql, 8, |r| {
            facts.rows = number(&r[0]);
            let column = text(&r[1])?;
            visible = integer(&r[5]) == Some(1);
            let ty = text(&r[3])?;
            let key_bytes = matches!(
                ty.as_str(),
                "bit"
                    | "int"
                    | "smallint"
                    | "bigint"
                    | "tinyint"
                    | "decimal"
                    | "numeric"
                    | "float"
                    | "real"
                    | "date"
                    | "datetime"
                    | "datetime2"
                    | "uniqueidentifier"
                    | "varchar"
                    | "nvarchar"
                    | "char"
                    | "nchar"
                    | "binary"
                    | "varbinary"
            )
            .then(|| integer(&r[4]))
            .flatten();
            facts.columns.insert(
                column.clone(),
                ColumnFacts {
                    not_null: integer(&r[7]) == Some(0),
                    ordinal: integer(&r[2]).unwrap_or_default(),
                    key_bytes,
                    ordering: ordering(&ty),
                    ..Default::default()
                },
            );
            if requested.contains(column.as_str())
                && let Some(stat) = r[6].as_text()
            {
                histograms.push((column, stat.to_owned(), ty));
            }
            Ok(RowFlow::Continue)
        })
        .await?;
        let sql = format!("SELECT i.name, CONVERT(bit, CASE WHEN i.type IN (1,2) AND i.is_disabled=0 AND i.is_hypothetical=0 THEN 1 ELSE 0 END),
            CONVERT(bit,CASE WHEN i.has_filter=1 OR c.is_computed=1 THEN 1 ELSE 0 END),CONVERT(bit,CASE WHEN ic.key_ordinal>0 THEN 1 ELSE 0 END),c.name,i.is_unique
            FROM sys.indexes i JOIN sys.index_columns ic ON i.object_id=ic.object_id AND i.index_id=ic.index_id
            JOIN sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id
            WHERE i.object_id={object} AND i.index_id>0 ORDER BY i.index_id,ic.is_included_column,ic.key_ordinal,ic.index_column_id");
        self.read_indexes(&sql, facts).await?;
        facts.indexes_known = visible;
        // Cluster keys are implicitly present at nonclustered rowstore leaves.
        let cluster_sql = format!("SELECT i.name,c.name FROM sys.index_columns ic JOIN sys.columns c ON ic.object_id=c.object_id AND ic.column_id=c.column_id
            JOIN sys.indexes i ON ic.object_id=i.object_id AND ic.index_id=i.index_id WHERE i.object_id={object} AND i.type=1 AND ic.key_ordinal>0");
        for r in self.query(&cluster_sql, 2).await? {
            let clustered = text(&r[0])?;
            let key = text(&r[1])?;
            for i in &mut facts.indexes {
                i.clustered = i.name == clustered;
                if !i.keys.contains(&key) && !i.included.contains(&key) {
                    i.included.push(key.clone());
                }
            }
        }
        let multi_sql = format!("SELECT st.name,c.name FROM sys.stats st JOIN sys.stats_columns sc ON sc.object_id=st.object_id AND sc.stats_id=st.stats_id
            JOIN sys.columns c ON c.object_id=sc.object_id AND c.column_id=sc.column_id WHERE st.object_id={object} AND st.has_filter=0 AND STATS_DATE(st.object_id,st.stats_id) IS NOT NULL
            AND EXISTS (SELECT 1 FROM sys.stats_columns x WHERE x.object_id=st.object_id AND x.stats_id=st.stats_id AND x.stats_column_id=2) ORDER BY st.stats_id,sc.stats_column_id");
        let mut multi = BTreeMap::<String, Vec<String>>::new();
        for row in self.query(&multi_sql, 2).await? {
            multi
                .entry(text(&row[0])?)
                .or_default()
                .push(text(&row[1])?);
        }
        for (stat, keys) in multi {
            if !keys.iter().take(2).all(|c| requested.contains(c.as_str())) {
                continue;
            }
            let cmd = format!(
                "DBCC SHOW_STATISTICS ({name}, {}) WITH DENSITY_VECTOR, NO_INFOMSGS",
                ms_literal(&stat)
            );
            let sql = format!(
                "DECLARE @d TABLE (density float, width float, cols nvarchar(4000)); INSERT INTO @d EXEC ({}); SELECT density,cols FROM @d",
                ms_literal(&cmd)
            );
            for row in self.query(&sql, 2).await? {
                let Some(density) = number(&row[0]).filter(|n| *n > 0.) else {
                    continue;
                };
                let cols = text(&row[1])?;
                // Match against catalog spelling; a comma in an identifier is ambiguous.
                if keys.iter().any(|k| k.contains(',')) {
                    continue;
                }
                let mut prefix = cols
                    .split(',')
                    .map(|c| c.trim().to_owned())
                    .collect::<Vec<_>>();
                if prefix.len() > 1 && keys.starts_with(&prefix) {
                    prefix.sort();
                    facts.joint_distinct.insert(prefix, 1. / density);
                }
            }
        }
        for (column, stat, ty) in histograms {
            let cmd = format!(
                "DBCC SHOW_STATISTICS ({name}, {}) WITH HISTOGRAM, NO_INFOMSGS",
                ms_literal(&stat)
            );
            let bound = if matches!(ty.as_str(), "binary" | "varbinary") {
                "CONVERT(nvarchar(4000),CONVERT(varbinary(8000),v),1)"
            } else {
                "CONVERT(nvarchar(4000),v,121)"
            };
            let sql = format!(
                "DECLARE @h TABLE (v sql_variant, r float, e float, d float, a float);
                INSERT INTO @h EXEC ({}); SELECT {bound},r,e,d FROM @h ORDER BY v",
                ms_literal(&cmd)
            );
            let rows = self.query(&sql, 4).await?;
            let total: f64 = rows
                .iter()
                .map(|r| number(&r[1]).unwrap_or(0.) + number(&r[2]).unwrap_or(0.))
                .sum();
            if total <= 0. {
                continue;
            }
            let col = facts.columns.get_mut(&column).expect("catalog column");
            // A populated histogram with no NULL step reports zero observed NULLs.
            col.null_fraction = Some(0.);
            let mut distinct = 0.;
            let mut cumulative = 0.;
            for r in rows {
                let eq = number(&r[2]).unwrap_or(0.);
                let range = number(&r[1]).unwrap_or(0.);
                let Some(v) = r[0].as_text() else {
                    col.null_fraction = Some(eq / total);
                    continue;
                };
                distinct += number(&r[3]).unwrap_or(0.) + f64::from(eq > 0.);
                cumulative += range / total;
                col.histogram.push((v.to_owned(), cumulative));
                if eq > 0. {
                    col.frequent.push((statistic_value(&ty, v), eq / total));
                }
            }
            col.distinct = Some(distinct);
        }
        Ok(())
    }
}
fn number(c: &Cell) -> Option<f64> {
    c.render().parse::<f64>().ok().filter(|v| v.is_finite())
}
fn integer(c: &Cell) -> Option<usize> {
    c.render().parse().ok()
}
fn text(c: &Cell) -> Result<String, DbError> {
    c.as_text()
        .map(str::to_owned)
        .ok_or_else(|| DbError::Data("missing plan catalog identifier".into()))
}
pub(crate) fn pg_literal(table: &str) -> String {
    format!("E'{}'", table.replace('\\', "\\\\").replace('\'', "''"))
}
pub(crate) fn ms_literal(s: &str) -> String {
    format!("N'{}'", s.replace('\'', "''"))
}
fn json_array(c: &Cell) -> Vec<Value> {
    c.as_text()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default()
}
fn json_scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
        _ => None,
    }
}
fn ordering(ty: &str) -> Option<ValueOrder> {
    match ty {
        "int2" | "int4" | "int8" | "float4" | "float8" | "int" | "smallint" | "bigint"
        | "tinyint" | "numeric" | "decimal" | "float" | "real" => Some(ValueOrder::Number),
        "bool" | "bit" => Some(ValueOrder::Boolean),
        "date" | "timestamp" | "datetime" | "datetime2" => Some(ValueOrder::Date),
        "varchar" | "nvarchar" | "char" | "nchar" | "bpchar" | "text" => {
            Some(ValueOrder::CollatedText)
        }
        _ => None,
    }
}

fn statistic_value(ty: &str, v: &str) -> String {
    match (ty, v) {
        ("bit", "1") => "true".into(),
        ("bit", "0") => "false".into(),
        ("date" | "timestamp" | "datetime" | "datetime2", v) => v.replace('T', " "),
        ("bytea", v) if v.starts_with("\\x") => format!("0x{}", &v[2..]),
        ("binary" | "varbinary", v) => v.to_ascii_lowercase(),
        _ => v.to_owned(),
    }
}
