//! Tests of the `mssql live` module.

use crate::connection::{ConnectionOptions, MsSqlConnection};
use crate::credentials::{Credentials, EnvironmentSecret};
use crate::db::mssql::MsSqlSession;
use crate::limits::Limits;
use crate::progress::NoProgress;
use open_sdbl::metadata::{FieldId, MetadataSnapshot, StandardFieldId};
use open_sdbl::query::{
    CompiledQuery, MsSqlBackend, PresentationExpression, PresentationPlan, QueryCompiler,
};
use zeroize::Zeroizing;

fn compile_mssql_test_query(
    source: &str,
    snapshot: &MetadataSnapshot,
    year_offset: i32,
) -> CompiledQuery {
    let backend = MsSqlBackend::new(year_offset).expect("test MSSQL year offset must be valid");
    let prepared = QueryCompiler::new(snapshot, backend)
        .prepare(source)
        .unwrap();
    let plans = prepared
        .presentation_request()
        .targets
        .iter()
        .map(|target| {
            let description = FieldId::Standard(StandardFieldId::Description);
            let code = FieldId::Standard(StandardFieldId::Code);
            PresentationPlan {
                object: target.object,
                fields: vec![description, code],
                expression: PresentationExpression::Concat(vec![
                    PresentationExpression::Field(description),
                    PresentationExpression::Literal(" (".to_owned()),
                    PresentationExpression::Field(code),
                    PresentationExpression::Literal(")".to_owned()),
                ]),
            }
        })
        .collect::<Vec<_>>();
    prepared.compile(snapshot, &plans).unwrap()
}

fn mssql_test_connection() -> MsSqlConnection {
    let user = std::env::var("OPEN_SDBL_MSSQL_TEST_USER")
        .expect("OPEN_SDBL_MSSQL_TEST_USER must name a SELECT-only SQL login");
    MsSqlConnection {
        options: ConnectionOptions {
            host: std::env::var("OPEN_SDBL_MSSQL_TEST_HOST")
                .unwrap_or_else(|_| "192.168.122.222".to_owned()),
            port: std::env::var("OPEN_SDBL_MSSQL_TEST_PORT")
                .map_or(1433, |value| value.parse().expect("invalid test port")),
            database: std::env::var("OPEN_SDBL_MSSQL_TEST_DATABASE")
                .unwrap_or_else(|_| "demo".to_owned()),
            user,
            socks5_proxy: None,
        },
        trust_server_certificate: std::env::var_os("OPEN_SDBL_MSSQL_TEST_TRUST_CERTIFICATE")
            .is_some(),
        trust_ca_file: None,
        dialect_level: None,
    }
}

fn mssql_test_credentials() -> Credentials {
    Credentials {
        postgres: EnvironmentSecret::Missing,
        mssql: EnvironmentSecret::Present(Zeroizing::new(
            std::env::var("MSSQL_PASSWORD").expect("MSSQL_PASSWORD is required"),
        )),
        socks5: EnvironmentSecret::Missing,
    }
}

#[tokio::test]
#[ignore = "requires OPEN_SDBL_MSSQL_TEST_USER, MSSQL_PASSWORD, and a live 1C database"]
async fn reads_metadata_from_the_mssql_demo_database() {
    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    assert!(!snapshot.objects().is_empty());
    assert!(!snapshot.live_tables().is_empty());
    session.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires OPEN_SDBL_MSSQL_TEST_* pointing at a SQL Server 2008 R2 base"]
async fn compiles_begin_of_period_on_a_sql_server_2008_base() {
    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();
    let backend = session.backend();
    assert_eq!(
        backend.dialect_level(),
        open_sdbl::query::MsSqlDialectLevel::Sql2008,
        "{}",
        session.server_description()
    );
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let document = snapshot
        .objects()
        .iter()
        .find(|object| {
            object.kind == Some(open_sdbl::metadata::MetadataKind::Document)
                && object.live
                && object.name.is_some()
        })
        .expect("a base has at least one live document");
    let compiled = QueryCompiler::new(&snapshot, backend)
        .compile(&format!(
            "ВЫБРАТЬ ПЕРВЫЕ 3 НАЧАЛОПЕРИОДА(Дата, МЕСЯЦ), НАЧАЛОПЕРИОДА(Дата, ДЕКАДА) ИЗ Документ.{};",
            document.name.as_deref().unwrap()
        ))
        .unwrap();
    assert!(!compiled.sql.contains("DATETIME2FROMPARTS"));
    let rows = session
        .query(&compiled.sql, compiled.columns.len())
        .await
        .unwrap();
    assert!(rows.len() <= 3);
    session.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires OPEN_SDBL_MSSQL_TEST_* pointing at a platform 8.2 base without PartNo"]
async fn reads_metadata_from_a_legacy_mssql_base_without_part_numbers() {
    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();
    let layout = session.storage_layout().await.unwrap();
    assert!(
        !layout.config_parts,
        "the configured base has PartNo: {layout:?}"
    );
    assert!(!layout.params_parts);
    assert!(!layout.extension_store);
    assert!(!layout.extension_restructure);
    assert!(layout.schema_storage);

    let backend = session.backend();
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    assert!(!snapshot.objects().is_empty());
    let catalog = snapshot
        .objects()
        .iter()
        .find(|object| {
            object.kind == Some(open_sdbl::metadata::MetadataKind::Catalog)
                && object.live
                && object.name.is_some()
        })
        .expect("a legacy base has at least one live catalog");
    let compiled = QueryCompiler::new(&snapshot, backend)
        .compile(&format!(
            "ВЫБРАТЬ ПЕРВЫЕ 1 Ссылка, УНИКАЛЬНЫЙИДЕНТИФИКАТОР(Ссылка) ИЗ Справочник.{};",
            catalog.name.as_deref().unwrap()
        ))
        .unwrap();
    let rows = session
        .query(&compiled.sql, compiled.columns.len())
        .await
        .unwrap();
    assert!(rows.len() <= 1);
    session.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the MSSQL demo database and its _ДемоЗаказПокупателя document"]
async fn reads_native_rowversion_from_the_mssql_demo_database() {
    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();
    let backend = session.backend();
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let compiled = QueryCompiler::new(&snapshot, backend)
        .compile(
            "SELECT Version FROM Документ._ДемоЗаказПокупателя WHERE Version > 0x00000000000007D6;",
        )
        .unwrap();

    assert!(
        compiled
            .sql
            .contains("\"__src\".\"_Version\" AS \"Version\"")
    );
    assert!(
        !compiled
            .sql
            .contains("CONVERT(nvarchar(max), \"__src\".\"_Version\")")
    );
    assert!(
        compiled
            .sql
            .contains("(\"__src\".\"_Version\" > 0x00000000000007D6)")
    );
    let rows = session
        .query(&compiled.sql, compiled.columns.len())
        .await
        .unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        let version = row[0].render();
        assert!(version.as_ref() > "0x00000000000007D6");
        assert_eq!(version.len(), 18);
    }
    session.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the MSSQL demo database and its _Reference18X1 extension table"]
async fn reads_dereferences_and_presents_the_mssql_demo_extension_table() {
    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let direct = compile_mssql_test_query(
        "SELECT TOP 3 ID, Code, Description FROM Catalog._ДемоНоменклатура;",
        &snapshot,
        session.backend().year_offset(),
    );
    assert!(direct.sql.contains("FROM \"_Reference18X1\""));
    let direct_rows = session
        .query(&direct.sql, direct.columns.len())
        .await
        .unwrap();
    assert_eq!(direct_rows.len(), 3);
    assert!(direct_rows.iter().all(|row| {
        row[2]
            .as_text()
            .is_some_and(|description| !description.trim().is_empty())
    }));

    let dereference = compile_mssql_test_query(
        "SELECT TOP 3 Номенклатура.Наименование FROM РегистрНакопления._ДемоОстаткиТоваровВМестахХранения.Остатки();",
        &snapshot,
        session.backend().year_offset(),
    );
    assert!(dereference.sql.contains("FROM \"_Reference18X1\""));
    let dereference_rows = session
        .query(&dereference.sql, dereference.columns.len())
        .await
        .unwrap();
    assert_eq!(dereference_rows.len(), 3);
    assert!(dereference_rows.iter().all(|row| {
        row[0]
            .as_text()
            .is_some_and(|description| !description.trim().is_empty())
    }));

    let presentations = compile_mssql_test_query(
        "SELECT Номенклатура, ПредставлениеСсылки(Номенклатура), Представление(Номенклатура), КоличествоОстаток FROM РегистрНакопления._ДемоОстаткиТоваровВМестахХранения.Остатки();",
        &snapshot,
        session.backend().year_offset(),
    );
    assert!(presentations.sql.contains("FROM \"_Reference18X1\""));
    let presentation_rows = session
        .query(&presentations.sql, presentations.columns.len())
        .await
        .unwrap();
    assert!(!presentation_rows.is_empty());
    assert!(presentation_rows.iter().all(|row| {
        let reference = row[1].as_text();
        let value = row[2].as_text();
        reference == value
            && reference.is_some_and(|presentation| {
                !presentation.trim().is_empty() && presentation != " ()"
            })
    }));
    session.close().await.unwrap();
}

/// A denied target must return no row of that table from the server, not
/// merely carry a predicate in the SQL text.
#[tokio::test]
#[ignore = "requires OPEN_SDBL_MSSQL_TEST_USER, MSSQL_PASSWORD, and a live 1C database"]
async fn a_denied_target_returns_no_row_from_the_server() {
    use open_sdbl::query::{
        AccessDecision, CompileOptions, ParameterValue, PrepareOptions, QueryCompiler,
        QueryParameter, RestrictionTarget, SessionParameters,
    };

    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let catalog = snapshot
        .objects()
        .iter()
        .find(|object| {
            object.kind == Some(open_sdbl::metadata::MetadataKind::Catalog)
                && object.live
                && object.name.is_some()
        })
        .expect("a base has at least one live catalog");
    let source = format!(
        "ВЫБРАТЬ ПЕРВЫЕ 10 Ссылка ИЗ Справочник.{}",
        catalog.name.as_deref().unwrap()
    );
    let backend = session.backend();
    let prepared = QueryCompiler::new(&snapshot, backend)
        .prepare_with_options(&source, &PrepareOptions::new().restricted())
        .unwrap();
    let targets = prepared.restriction_request().targets.clone();
    assert!(!targets.is_empty(), "the source must be a target");

    // A separated base needs the data-area value before any table
    // compiles; the value itself is irrelevant to what is being tested.
    let mut values = SessionParameters::new();
    for name in [
        "ОбластьДанныхЗначение",
        "ОбластьДанныхОсновныеДанные",
        "ОбластьДанныхВспомогательныеДанные",
    ] {
        values.set(QueryParameter::new(
            name,
            ParameterValue::Number {
                unscaled: 0,
                scale: 0,
            },
        ));
    }

    // Allowed: the server returns whatever the table holds.
    let allowed = targets
        .iter()
        .map(|target| AccessDecision::unrestricted(target.clone()))
        .collect::<Vec<_>>();
    let compiled = prepared
        .compile_with(
            &snapshot,
            &CompileOptions::new().decisions(&allowed).session(&values),
        )
        .unwrap();
    let rows = session
        .query(&compiled.sql, compiled.columns.len())
        .await
        .unwrap();

    // Denied: the same query returns nothing at all.
    let denied = targets
        .iter()
        .map(|target| {
            AccessDecision::denied(RestrictionTarget {
                object: target.object,
                table_part: target.table_part.clone(),
            })
        })
        .collect::<Vec<_>>();
    let compiled = prepared
        .compile_with(
            &snapshot,
            &CompileOptions::new().decisions(&denied).session(&values),
        )
        .unwrap();
    let denied_rows = session
        .query(&compiled.sql, compiled.columns.len())
        .await
        .unwrap();
    assert!(
        denied_rows.is_empty(),
        "a denied target returned {} rows from the server",
        denied_rows.len()
    );
    assert!(
        !rows.is_empty(),
        "the allowed read returned nothing, so the denial proves nothing"
    );
    session.close().await.unwrap();
}

/// Stopping a streaming read early must end the statement on the server.
/// SQL Server is given no execution limit by this crate, so the only way
/// to end a running statement is to drop what carries it — which is what
/// the session does, and what this test observes.
#[tokio::test]
#[ignore = "requires OPEN_SDBL_MSSQL_TEST_USER, MSSQL_PASSWORD, and a live 1C database"]
async fn stopping_a_streaming_read_ends_the_statement() {
    use crate::cells::RowFlow;

    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();

    // A cross join of the catalog views produces far more rows than the
    // reader takes, so the statement is still running when it stops.
    let sql = "SELECT TOP 1000000 o1.name FROM sys.all_objects AS o1 \
               CROSS JOIN sys.all_objects AS o2";
    let mut seen = 0_usize;
    session
        .query_each(sql, 1, |_| {
            seen += 1;
            Ok(if seen == 5 {
                RowFlow::Stop
            } else {
                RowFlow::Continue
            })
        })
        .await
        .unwrap();

    assert_eq!(seen, 5, "exactly the rows the reader asked for");
    assert!(
        session.is_dead(),
        "the connection carrying the statement must be dropped, which is \
         what ends the statement on the server"
    );

    // And the caller can carry on after reconnecting.
    session.cancel_and_reconnect().await.unwrap();
    assert!(!session.is_dead());
    let rows = session.query("SELECT 1", 1).await.unwrap();
    assert_eq!(rows.len(), 1);
    session.close().await.unwrap();
}

/// The fingerprint statement must be stable across two reads of a base
/// nobody wrote to, and must cost one round trip.
#[tokio::test]
#[ignore = "requires OPEN_SDBL_MSSQL_TEST_USER, MSSQL_PASSWORD, and a live 1C database"]
async fn the_configuration_fingerprint_is_stable_across_reads() {
    use open_sdbl::metadata::MsSqlMetadataQueries;

    let mut session = MsSqlSession::connect(
        &mssql_test_connection(),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();

    async fn read(session: &mut MsSqlSession) -> Vec<String> {
        let rows = session
            .query(MsSqlMetadataQueries::CONFIG_FINGERPRINT, 3)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1, "one row, one round trip");
        rows[0]
            .iter()
            .map(|cell| cell.render().into_owned())
            .collect::<Vec<_>>()
    }
    let first = read(&mut session).await;
    let second = read(&mut session).await;
    assert_eq!(first, second, "an unchanged base answers the same value");
    assert_ne!(
        first[0], "0",
        "the base must carry Config resources for this to mean anything"
    );
    assert_ne!(first[2], "0", "the digest sum is not empty");

    // Sensitivity: two payloads of equal length must fold to different
    // values, which is what `CONFIG_TOTALS` cannot see. Checked on the
    // server against literals, so the base is not written to.
    let probe = "SELECT CONVERT(numeric(38, 0), CONVERT(bigint, CONVERT(binary(8),                  HASHBYTES(N'MD5', CONVERT(varbinary(max), 0x0102030405))))),                  CONVERT(numeric(38, 0), CONVERT(bigint, CONVERT(binary(8),                  HASHBYTES(N'MD5', CONVERT(varbinary(max), 0x0102030406)))))";
    let rows = session.query(probe, 2).await.unwrap();
    let left = rows[0][0].render().into_owned();
    let right = rows[0][1].render().into_owned();
    assert_ne!(
        left, right,
        "a rewrite of the same length must change the digest"
    );
    session.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a stable 1C base with eligible rowstore tables and DMV read permission"]
async fn mssql_size_reference() {
    use crate::{
        Cell, DatabaseConnection, DatabaseSession,
        relation_stats::{RelationResolver, StatisticsTimestamp},
    };
    use open_sdbl::metadata::ObjectId;
    use std::collections::{BTreeMap, BTreeSet};

    let mut session = DatabaseSession::connect(
        &DatabaseConnection::MsSql(mssql_test_connection()),
        &mssql_test_credentials(),
        Limits::default(),
    )
    .await
    .unwrap();
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let resolver = RelationResolver::new(&snapshot, session.dialect());
    let targets: BTreeSet<_> = snapshot
        .objects()
        .iter()
        .filter_map(|object| resolver.resolve(ObjectId::from(&object.guid), None))
        .collect();
    assert!(!targets.is_empty(), "expected eligible live tables");
    let report = session.relation_statistics(&targets).await.unwrap();
    assert!(report.issues().is_empty(), "{:?}", report.issues());

    // Only the independent reference query requires DMV permissions.
    let rows = session
        .query(
            "SELECT t.name,
        SUM(CASE WHEN p.index_id IN (0,1) THEN p.used_page_count ELSE 0 END)*8192,
        SUM(CASE WHEN p.index_id>1 THEN p.used_page_count ELSE 0 END)*8192,
        SUM(CASE WHEN p.index_id IN (0,1) THEN p.row_count ELSE 0 END),
        (SELECT TOP (1) STATS_DATE(s.object_id,s.stats_id) FROM sys.stats s
         WHERE s.object_id=t.object_id ORDER BY STATS_DATE(s.object_id,s.stats_id) DESC)
        FROM sys.dm_db_partition_stats p JOIN sys.tables t ON p.object_id=t.object_id
        WHERE t.schema_id=SCHEMA_ID(N'dbo')
          AND NOT EXISTS (SELECT 1 FROM sys.indexes i WHERE i.object_id=t.object_id
                          AND i.type NOT IN (0,1,2) AND i.is_hypothetical=0)
        GROUP BY t.object_id,t.name",
            5,
        )
        .await
        .unwrap();
    let reference: BTreeMap<_, _> = rows
        .iter()
        .map(|r| (r[0].as_text().unwrap().to_ascii_lowercase(), r))
        .collect();
    let mut compared = 0;
    for (key, facts) in report.iter() {
        let table = key.table();
        assert_eq!(facts.main_bytes, None);
        let Some(row) = reference.get(table) else {
            assert_eq!(facts.total_bytes(), None, "{table}");
            continue;
        };
        assert_eq!(
            facts.table_bytes.map(|n| n.bytes()),
            Some(row[1].render().parse().unwrap()),
            "{table}"
        );
        assert_eq!(
            facts.index_bytes.map(|n| n.bytes()),
            Some(row[2].render().parse().unwrap()),
            "{table}"
        );
        assert_eq!(
            facts.estimated_rows,
            Some(row[3].render().parse().unwrap()),
            "{table}"
        );
        assert_eq!(
            facts.stats_updated,
            match row[4] {
                Cell::Null => None,
                Cell::DateTime(time) => Some(StatisticsTimestamp::ServerLocal(time)),
                _ => panic!("unexpected STATS_DATE type"),
            },
            "{table}"
        );
        compared += 1;
    }
    assert!(compared > 0, "expected visible rowstore reference results");
    println!("Verified {compared} rowstore tables against sys.dm_db_partition_stats");
    session.close().await.unwrap();
}
