use super::*;
use crate::DateTimeParts;

#[test]
fn independent_metrics_and_time_basis() {
    assert_eq!(ByteSize::new(-1), None);
    let mut m = RelationStats {
        table_bytes: ByteSize::new(0),
        ..Default::default()
    };
    assert_eq!(m.total_bytes(), None);
    m.index_bytes = ByteSize::new(i64::MAX);
    assert_eq!(m.total_bytes(), m.index_bytes);
    m.table_bytes = ByteSize::new(1);
    assert_eq!(m.total_bytes(), None);
    let t = DateTimeParts::from_unix_days(0, 61);
    assert_eq!(
        StatisticsTimestamp::Utc(t).to_string(),
        "1970-01-01T00:01:01Z"
    );
    assert_eq!(
        StatisticsTimestamp::ServerLocal(t).to_string(),
        "1970-01-01T00:01:01"
    );
}

use crate::DatabaseDialect;
use crate::test_support as support;
use open_sdbl::metadata::resolve_metadata;

#[test]
fn single_storage_only() {
    let s = support::tabular_section_snapshot();
    let owner = s.object_id_by_physical_table("_document53").unwrap();
    let r = RelationResolver::new(&s, DatabaseDialect::Postgres);
    let part = Some("ГрафикНачислений");
    assert_eq!(r.resolve(owner, None).unwrap().table(), "_document53");
    assert_eq!(
        r.resolve(owner, part).unwrap().table(),
        "_document53_vt54x1"
    );
    assert!(r.resolve(owner, Some("missing")).is_none());
    let mut ds = s.descriptors().to_vec();
    ds.push(
        ds.iter()
            .find(|d| d.name == "ГрафикНачислений")
            .unwrap()
            .clone(),
    );
    for (descriptors, live) in [
        (ds, s.live_tables().to_vec()),
        (s.descriptors().to_vec(), Vec::new()),
        (
            s.descriptors().to_vec(),
            s.live_tables()
                .iter()
                .cloned()
                .chain([support::live_table("_document53_vt54", &["_id"])])
                .collect(),
        ),
    ] {
        let altered =
            resolve_metadata(s.db_names().clone(), descriptors, s.schema().clone(), live).snapshot;
        assert!(
            RelationResolver::new(&altered, DatabaseDialect::Postgres)
                .resolve(owner, part)
                .is_none()
        );
    }
    let sep = support::separators_resolved_at(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/separators"),
    )
    .snapshot;
    let owner = sep.object_id_by_physical_table("_reference53").unwrap();
    assert!(
        RelationResolver::new(&sep, DatabaseDialect::Postgres)
            .resolve(owner, None)
            .is_none()
    );
}

#[test]
fn postgres_13_size_boundaries() {
    for (n, s) in [
        (0, "0 bytes"),
        (10239, "10239 bytes"),
        (10240, "10 kB"),
        (10752, "11 kB"),
        (-10752, "-11 kB"),
        (10485760, "10 MB"),
        (10737418240, "10 GB"),
        (10995116277760, "10 TB"),
        (i64::MAX, "8388608 TB"),
        (i64::MIN, "-9223372036854775808 bytes"),
    ] {
        assert_eq!(pretty_size(n), s);
    }
}

fn key(i: usize) -> RelationKey {
    RelationKey {
        schema: "public",
        table: format!("_reference{i}"),
    }
}

#[tokio::test]
async fn bounded_requests_preserve_complete_batches() {
    let targets = (0..1000).chain([5]).map(key).collect();
    for (input, failure, expected, calls) in [
        (&BTreeSet::new(), false, 0, 0),
        (&targets, false, 1000, 2),
        (&targets, true, 512, 2),
        (&(0..10000).map(key).collect(), false, 10000, 20),
    ] {
        struct Reader {
            count: usize,
            failure: bool,
        }
        impl BatchReader for Reader {
            async fn read_batch(
                &mut self,
                keys: &[&RelationKey],
            ) -> Result<Option<Batch>, DbError> {
                self.count += 1;
                if self.failure && self.count == 2 {
                    return Ok(None);
                }
                Ok(Some(
                    keys.iter()
                        .map(|k| (k.table.clone(), Some(RelationStats::default())))
                        .collect(),
                ))
            }
        }
        let mut reader = Reader { count: 0, failure };
        let result = read_batches(input, DatabaseDialect::Postgres, &mut reader)
            .await
            .unwrap();
        assert_eq!(reader.count, calls);
        assert_eq!(result.iter().len(), expected);
        assert_eq!(!result.issues().is_empty(), failure);
    }
}

#[test]
fn missing_and_out_of_range_fields_are_independent() {
    let n = |s: &str| Cell::Number(s.into());
    let row = [
        Cell::Text("x".into()),
        n("-1"),
        n("0"),
        n("9223372036854775808"),
        n("-1"),
        Cell::Null,
    ];
    assert_eq!(
        decode(&row, DatabaseDialect::Postgres),
        RelationStats {
            table_bytes: ByteSize::new(0),
            ..Default::default()
        }
    );
}

#[test]
fn provider_catalog_reads() {
    let target = key(53);
    for sql in [postgres::query(&[&target]), mssql::query(&[&target])] {
        let upper = sql.to_ascii_uppercase();
        assert!(upper.contains("PG_CATALOG.") || upper.contains("SYS."));
        for forbidden in [
            "ANALYZE ",
            "UPDATE STATISTICS",
            "CREATE STATISTICS",
            "COUNT(*)",
            "FROM _REFERENCE",
            "FROM DBO.",
            "FROM PUBLIC.",
        ] {
            assert!(!upper.contains(forbidden), "{sql}");
        }
    }
    let sql = mssql::query(&[&target]);
    assert!(
        sql.contains("a.container_id=p.hobt_id") && sql.contains("a.container_id=p.partition_id")
    );
    assert!(sql.contains("MAX(STATS_DATE("));
    let parts = DateTimeParts::from_unix_days(50, 5);
    let row = [
        Cell::Text("x".into()),
        Cell::Null,
        Cell::Text("65536".into()),
        Cell::Text("32768".into()),
        Cell::Text("10".into()),
        Cell::DateTime(parts),
    ];
    let facts = decode(
        &row,
        DatabaseDialect::MsSql {
            backend: Default::default(),
        },
    );
    assert_eq!(facts.main_bytes, None);
    assert_eq!(facts.total_bytes(), ByteSize::new(98304));
    assert_eq!(facts.estimated_rows, Some(10));
    assert_eq!(
        facts.stats_updated,
        Some(StatisticsTimestamp::ServerLocal(parts))
    );
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database with the relation size fixtures"]
async fn postgres_size_reference() {
    use crate::{
        ConnectionOptions, Credentials, DatabaseConnection, Limits, PostgresConnection,
        PostgresSslMode,
    };
    let connection = DatabaseConnection::Postgres(PostgresConnection {
        options: ConnectionOptions {
            host: "127.0.0.1".into(),
            port: std::env::var("OPEN_SDBL_SIZE_TEST_PORT")
                .unwrap()
                .parse()
                .unwrap(),
            database: "postgres".into(),
            user: "postgres".into(),
            socks5_proxy: None,
        },
        sslmode: PostgresSslMode::Disable,
        trust_ca_file: None,
    });
    let mut session = DatabaseSession::connect(
        &connection,
        &Credentials::new(std::env::var("PGPASSWORD").ok(), None, None),
        Limits::default(),
    )
    .await
    .unwrap();
    let targets = (53..=56).map(key).collect();
    let report = session.relation_statistics(&targets).await.unwrap();
    assert!(report.issues().is_empty(), "{report:?}");
    for k in &targets {
        let m = report.get(k).unwrap();
        let sql=format!("SELECT pg_relation_size(c.oid),pg_table_size(c.oid),pg_indexes_size(c.oid),pg_total_relation_size(c.oid),reltuples::bigint,last_analyze AT TIME ZONE 'UTC',last_autoanalyze AT TIME ZONE 'UTC'
            FROM pg_class c LEFT JOIN pg_stat_user_tables s ON c.oid=s.relid
            WHERE c.oid='public.{}'::regclass",k.table());
        let row = session.query(&sql, 7).await.unwrap().remove(0);
        for (i, b) in [m.main_bytes, m.table_bytes, m.index_bytes, m.total_bytes()]
            .iter()
            .enumerate()
        {
            assert_eq!(b.unwrap().bytes().to_string(), row[i].render());
        }
        assert_eq!(m.estimated_rows, row[4].render().parse().ok());
        let latest = row[5..]
            .iter()
            .filter_map(|c| match c {
                Cell::DateTime(t) => Some(StatisticsTimestamp::Utc(*t).to_string()),
                _ => None,
            })
            .max();
        assert_eq!(m.stats_updated.map(|t| t.to_string()), latest);
    }
    assert!(report.get(&key(53)).unwrap().table_bytes > report.get(&key(53)).unwrap().main_bytes);
    assert_eq!(report.get(&key(54)).unwrap().table_bytes, ByteSize::new(0));
    assert_eq!(report.get(&key(55)).unwrap().table_bytes, ByteSize::new(0));
    // Exercise the same joins against synthetic allocation rows independently of TDS.
    check_rowstore_aggregates(&mut session).await;
    session.cancel_query(session.cancellation()).await.unwrap();
    assert!(!session.is_dead());
    session.close().await.unwrap();
}

// The catalog inputs are synthetic, so missing allocations and duplicate
// partition counts can be reproduced without altering the server's schema.
async fn check_rowstore_aggregates(session: &mut DatabaseSession) {
    let targets: Vec<_> = (53..=58).map(key).collect();
    let sql = mssql::query(&targets.iter().collect::<Vec<_>>())
        .replace("sys.", "mock_")
        .replace("STATS_DATE(st.object_id,st.stats_id)", "st.updated")
        .replacen(
            "WITH targets",
            "WITH
        mock_schemas(schema_id,name) AS (SELECT 1,'dbo'),
        mock_tables(schema_id,object_id,name) AS (
          SELECT 1,53,'_reference53' UNION ALL SELECT 1,54,'_reference54'
          UNION ALL SELECT 1,55,'_reference55' UNION ALL SELECT 1,56,'_reference56'
          UNION ALL SELECT 1,57,'_reference57' UNION ALL SELECT 2,58,'_reference58'),
        mock_indexes(object_id,index_id,type,is_hypothetical) AS (
          SELECT 53,1,1,0 UNION ALL SELECT 53,2,2,0 UNION ALL SELECT 54,0,0,0
          UNION ALL SELECT 55,1,5,0 UNION ALL SELECT 56,0,0,0
          UNION ALL SELECT 56,2,2,0 UNION ALL SELECT 57,0,0,0),
        mock_partitions(object_id,index_id,partition_id,hobt_id,rows) AS (
          SELECT 53,1,11,101,6 UNION ALL SELECT 53,1,12,102,4
          UNION ALL SELECT 53,2,13,103,10 UNION ALL SELECT 54,0,14,104,11
          UNION ALL SELECT 55,1,15,105,19 UNION ALL SELECT 56,0,16,106,0
          UNION ALL SELECT 57,0,17,107,0),
        mock_allocation_units(type,container_id,used_pages) AS (
          SELECT 1,101,2 UNION ALL SELECT 3,101,1 UNION ALL SELECT 1,102,2
          UNION ALL SELECT 2,12,3 UNION ALL SELECT 1,103,4 UNION ALL SELECT 0,101,99
          UNION ALL SELECT 1,104,3 UNION ALL SELECT 1,105,7 UNION ALL SELECT 1,106,0
          UNION ALL SELECT 2,17,8),
        mock_stats(object_id,updated) AS (
          SELECT 53,'2024-01-01' UNION ALL SELECT 53,'2025-01-01' UNION ALL SELECT 53,NULL),
        targets",
            1,
        );
    let rows = session.query(&sql, 6).await.unwrap();
    let result: BTreeMap<_, _> = rows.iter().map(|r| (r[0].render(), r)).collect();
    assert_eq!(result.len(), 5);
    let row = result["_reference53"];
    assert_eq!(row[2].render(), "65536");
    assert_eq!(row[3].render(), "32768");
    assert_eq!(row[4].render(), "10");
    assert_eq!(row[5].render(), "2025-01-01");
    assert_eq!(result["_reference54"][2].render(), "24576");
    assert_eq!(result["_reference54"][3].render(), "0");
    for name in ["_reference55", "_reference56", "_reference57"] {
        assert!(matches!(result[name][2], Cell::Null));
        assert!(matches!(result[name][3], Cell::Null));
    }
}
