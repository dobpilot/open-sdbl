use super::RelationKey;
use crate::plan::ms_literal;

// Keep partitions, allocations and statistics at their own grain until
// each aggregate has one row per table. Compatible with SQL Server 2008 R2.
pub(super) fn query(keys: &[&RelationKey]) -> String {
    let names = keys
        .iter()
        .map(|k| ms_literal(k.table()))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "WITH targets AS (
        SELECT t.object_id,t.name FROM sys.tables t
        JOIN sys.schemas s ON s.schema_id=t.schema_id
        WHERE s.name=N'dbo' AND LOWER(t.name) IN ({names})
    ), parts AS (
        SELECT i.object_id,p.partition_id,p.hobt_id,i.index_id,p.rows,i.type
        FROM targets t JOIN sys.indexes i ON i.object_id=t.object_id
        LEFT JOIN sys.partitions p ON i.object_id=p.object_id AND i.index_id=p.index_id
        WHERE i.is_hypothetical=0
    ), estimates AS (
        SELECT object_id,SUM(CAST(parts.rows AS decimal(38,0))) AS estimated
        FROM parts WHERE index_id IN (0,1) GROUP BY object_id
    ), allocations AS (
        SELECT p.object_id,p.index_id,p.partition_id,
          CASE WHEN p.type IN (0,1,2) AND COUNT(CASE WHEN a.type=1 THEN 1 END)=1
            THEN SUM(CAST(a.used_pages AS decimal(38,0))) END AS pages
        FROM parts p LEFT JOIN sys.allocation_units a ON
          (a.type IN (1,3) AND a.container_id=p.hobt_id) OR
          (a.type=2 AND a.container_id=p.partition_id)
        GROUP BY p.object_id,p.index_id,p.partition_id,p.type
    ), sizes AS (
        SELECT object_id,
          SUM(CASE WHEN index_id IN (0,1) THEN pages ELSE 0 END)*8192 AS base_bytes,
          SUM(CASE WHEN index_id>1 THEN pages ELSE 0 END)*8192 AS index_bytes
        FROM allocations GROUP BY object_id
        HAVING MIN(CASE WHEN pages IS NULL THEN 0 ELSE 1 END)=1
           AND MAX(CASE WHEN index_id IN (0,1) THEN 1 ELSE 0 END)=1
    ), dates AS (
        SELECT st.object_id,MAX(STATS_DATE(st.object_id,st.stats_id)) AS updated
        FROM targets t JOIN sys.stats st ON st.object_id=t.object_id
        GROUP BY st.object_id
    )
    SELECT t.name,CAST(NULL AS bigint),CAST(s.base_bytes AS varchar(40)),
        CAST(s.index_bytes AS varchar(40)),CAST(e.estimated AS varchar(40)),d.updated
    FROM targets t LEFT JOIN sizes s ON s.object_id=t.object_id
    LEFT JOIN estimates e ON e.object_id=t.object_id
    LEFT JOIN dates d ON d.object_id=t.object_id"
    )
}
