use super::RelationKey;
use crate::plan::pg_literal;

pub(super) fn query(keys: &[&RelationKey]) -> String {
    let names = keys
        .iter()
        .map(|k| pg_literal(k.table()))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "SELECT c.relname::text,
        pg_catalog.pg_relation_size(c.oid),
        pg_catalog.pg_table_size(c.oid),
        pg_catalog.pg_indexes_size(c.oid),
        CASE WHEN c.reltuples >= 0 THEN c.reltuples::bigint END,
        GREATEST(s.last_analyze,s.last_autoanalyze) AT TIME ZONE 'UTC'
        FROM pg_catalog.pg_class c
        JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
        LEFT JOIN pg_catalog.pg_stat_user_tables s ON s.relid=c.oid
        WHERE n.nspname='public' AND c.relkind IN ('r','p')
          AND lower(c.relname) IN ({names})"
    )
}
