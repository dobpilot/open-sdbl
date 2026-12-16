//! Tests of the console `describe` module.

use std::collections::HashSet;

use open_sdbl::metadata::{LiveTable, SchemaStorage, parse_db_names, resolve_metadata};
use open_sdbl::query::{CompileOptions, PostgresBackend, QueryCompiler};

use super::*;

#[test]
fn lists_and_completes_session_temporary_tables() {
    assert!(CONSOLE_HELP.contains("\\tables"));
    assert!(CONSOLE_HELP.contains("ПОМЕСТИТЬ"));

    let mut empty = Vec::new();
    print_temporary_tables(&mut empty, &TempTablesManager::new()).unwrap();
    assert_eq!(
        String::from_utf8(empty).unwrap(),
        "No temporary tables placed.\n"
    );

    let mut helper = ConsoleHelper::for_test(
        vec!["\\tables".to_owned()],
        vec!["Справочник.Договоры".to_owned()],
        HashSet::new(),
    );
    helper.set_temporary_tables(vec!["Обороты".to_owned(), "Остатки".to_owned()]);

    let (_, sources) = helper.complete_values("ИЗ ", "ИЗ ".len());
    assert_eq!(
        sources
            .iter()
            .map(|candidate| candidate.replacement.as_str())
            .collect::<Vec<_>>(),
        ["Обороты", "Остатки", "Справочник.Договоры"]
    );

    let (_, filtered) = helper.complete_values("ИЗ обо", "ИЗ обо".len());
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].replacement, "Обороты");

    // Temporary tables are sources, not expression candidates.
    let (_, projection) = helper.complete_values("ВЫБРАТЬ обо", "ВЫБРАТЬ обо".len());
    assert!(projection.is_empty());

    let (_, commands) = helper.complete_values("\\tab", "\\tab".len());
    assert_eq!(commands[0].replacement, "\\tables");
}

#[test]
fn lists_temporary_tables_placed_in_this_session() {
    let serialized = b"{1,{b8bac76b-c91b-4d78-8a70-ffa39f8de694,\"Reference\",53}}";
    let length = u16::try_from(serialized.len()).unwrap();
    let mut compressed = vec![1];
    compressed.extend_from_slice(&length.to_le_bytes());
    compressed.extend_from_slice(&(!length).to_le_bytes());
    compressed.extend_from_slice(serialized);
    let snapshot = resolve_metadata(
        parse_db_names(&compressed).unwrap(),
        Vec::new(),
        SchemaStorage {
            tables: Vec::new(),
            anomalies: Vec::new(),
        },
        Vec::<LiveTable>::new(),
    )
    .snapshot;

    let mut temporary = TempTablesManager::new();
    QueryCompiler::new(&snapshot, PostgresBackend)
        .compile_batch(
            "ВЫБРАТЬ 1 КАК Итог, ИСТИНА КАК Флаг ПОМЕСТИТЬ Обороты;",
            &CompileOptions::new(),
            &mut temporary,
        )
        .unwrap();

    let mut listing = Vec::new();
    print_temporary_tables(&mut listing, &temporary).unwrap();
    assert_eq!(
        String::from_utf8(listing).unwrap(),
        "Обороты  Итог [Number], Флаг [Boolean]\n"
    );
}

#[test]
fn labels_temporary_table_column_kinds() {
    assert_eq!(
        column_kind_label(&ColumnKind::String { length: Some(9) }),
        "String"
    );
    assert_eq!(
        column_kind_label(&ColumnKind::Reference {
            targets: Vec::new(),
            runtime_typed: true,
        }),
        "Reference*"
    );
    assert_eq!(column_kind_label(&ColumnKind::DateTime), "DateTime");
    assert_eq!(
        column_kind_label(&ColumnKind::Unknown {
            data_type: "bytea".to_owned(),
        }),
        "Unknown"
    );
}

#[path = "../../../../tests/support/relation_statistics.rs"]
mod size_examples;

#[test]
fn verbose_tables_append_independent_measurements() {
    use crate::separator_test_support::{mssql_snapshot, snapshot};
    use open_sdbl_db::relation_stats::ByteSize;
    for (s, dialect) in [
        (snapshot(), DatabaseDialect::Postgres),
        (
            mssql_snapshot(),
            DatabaseDialect::MsSql {
                backend: Default::default(),
            },
        ),
    ] {
        let id = s
            .objects()
            .iter()
            .position(|o| {
                o.physical_table
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case("_reference53"))
            })
            .unwrap();
        let show = |facts: Option<&HashMap<usize, RelationStats>>| {
            let mut out = Vec::new();
            print_tables(&mut out, &s, facts).unwrap();
            String::from_utf8(out).unwrap()
        };
        let plain = show(None);
        let empty = show(Some(&HashMap::new()));
        assert_eq!(empty.matches('—').count(), 5);
        for observation in size_examples::growth(dialect) {
            let detailed = show(Some(&HashMap::from([(id, observation.stats)])));
            for (i, (a, b)) in plain.lines().zip(detailed.lines()).enumerate() {
                if i != 1 {
                    assert!(b.starts_with(a), "{a:?} {b:?}");
                }
            }
            let row: Vec<_> = detailed
                .lines()
                .nth(2)
                .unwrap()
                .split('|')
                .map(str::trim)
                .collect();
            assert_eq!(&row[6..], observation.cells);
        }
        let m = RelationStats {
            table_bytes: ByteSize::new(0),
            ..Default::default()
        };
        assert!(show(Some(&HashMap::from([(id, m)]))).contains("0 bytes"));
    }
}

#[test]
fn verbose_tables_discovery_and_restrictions() {
    use crate::separator_test_support::{hex, snapshot};
    use open_sdbl::metadata::{InfoBaseUser, UserRow};
    let s = snapshot();
    let helper = ConsoleHelper::from_snapshot(&s);
    assert!(
        helper
            .complete_values("\\dt", 3)
            .1
            .iter()
            .any(|p| p.replacement == "\\dt+")
    );
    assert!(CONSOLE_HELP.contains("\\dt+"));
    let mut access = AccessStore::new(&s);
    let mut restrictions = RestrictionStore::new();
    let parameters = ParameterStore::new();
    let bindings = |access: &AccessStore, restrictions: &RestrictionStore| {
        TableAccess {
            access,
            restrictions,
            parameters: &parameters,
        }
        .bindings(&s, DatabaseDialect::Postgres)
    };
    assert_eq!(bindings(&access, &restrictions).len(), 1);
    let separated = crate::separator_test_support::separators_resolved_at(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/separators"),
    )
    .snapshot;
    let visible = TableAccess {
        access: &AccessStore::new(&separated),
        restrictions: &restrictions,
        parameters: &parameters,
    }
    .bindings(&separated, DatabaseDialect::Postgres);
    assert!(visible.values().all(|key| key.table() != "_reference53"));
    let name = open_sdbl::query::object_query_name(
        &s,
        s.object_by_id(s.object_id_by_physical_table("_reference53").unwrap())
            .unwrap(),
    )
    .unwrap();
    let command = format!("\\restrict {name} ИСТИНА");
    apply_restriction_command(
        &mut restrictions,
        parse_restriction_command(&command).unwrap(),
        &s,
    )
    .unwrap();
    assert!(bindings(&access, &restrictions).is_empty());
    let data = include_str!("../../../../tests/fixtures/access/unf_v8users.tsv")
        .lines()
        .next()
        .unwrap()
        .split('|')
        .nth(7)
        .unwrap();
    let user = InfoBaseUser::new(
        UserRow {
            name: "reader",
            description: "",
            os_name: "",
            email: "",
            show_in_list: false,
            standard_authentication: false,
            administrative: false,
        },
        &hex(data),
    )
    .unwrap();
    access.set_current_user(Some(user));
    assert!(bindings(&access, &RestrictionStore::new()).is_empty());
}

#[tokio::test]
#[ignore = "requires the local PostgreSQL size fixture on OPEN_SDBL_SIZE_TEST_PORT"]
async fn verbose_tables_live() {
    use open_sdbl_db::{
        ConnectionOptions, Credentials, DatabaseConnection, Limits, PostgresConnection,
        PostgresSslMode, plan_trace,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    static READS: AtomicUsize = AtomicUsize::new(0);
    let connection = DatabaseConnection::Postgres(PostgresConnection {
        options: ConnectionOptions {
            host: "127.0.0.1".into(),
            port: std::env::var("OPEN_SDBL_SIZE_TEST_PORT")
                .unwrap()
                .parse()
                .unwrap(),
            database: "postgres".into(),
            user: std::env::var("OPEN_SDBL_SIZE_TEST_USER").unwrap_or_else(|_| "postgres".into()),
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
    let mut s = crate::separator_test_support::snapshot();
    if std::env::var_os("OPEN_SDBL_SIZE_TEST_STDIN").is_some() {
        let prepared = Prepared {
            access: AccessStore::new(&s),
            snapshot: s,
            editor: None,
        };
        let mut output = Vec::new();
        run(&mut session, prepared, None, &mut output)
            .await
            .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.matches("Stats updated").count(), 1);
        assert_eq!(text.matches("(1 objects)").count(), 2);
        session.close().await.unwrap();
        return;
    }
    let mut temporary = TempTablesManager::new();
    QueryCompiler::new(&s, PostgresBackend)
        .compile_batch(
            "ВЫБРАТЬ 1 КАК Номер ПОМЕСТИТЬ Буфер;",
            &CompileOptions::new(),
            &mut temporary,
        )
        .unwrap();
    let parameters = ParameterStore::new();
    let access = AccessStore::new(&s);
    let restrictions = RestrictionStore::new();
    for (cmd, expected) in [("\\dt", 0), ("\\dt+", 1), ("\\dt+", 2)] {
        let mut out = Vec::new();
        let context = TableAccess {
            access: &access,
            restrictions: &restrictions,
            parameters: &parameters,
        };
        plan_trace::scope(
            |kind, sql| {
                assert_eq!(kind, plan_trace::Request::Read);
                assert!(sql.contains("pg_catalog.pg_class"));
                READS.fetch_add(1, Ordering::Relaxed);
            },
            execute_meta_command(&mut session, &mut s, &temporary, context, cmd, &mut out),
        )
        .await
        .unwrap();
        assert_eq!(READS.load(Ordering::Relaxed), expected);
        assert!(!temporary.is_empty());
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.contains("Stats updated"), expected > 0);
        if expected > 0 {
            let denied = std::env::var_os("OPEN_SDBL_SIZE_TEST_DENIED").is_some();
            if !denied {
                let row = session
                    .query(
                        "SELECT pg_size_pretty(pg_table_size('public._reference53')),
                  pg_size_pretty(pg_indexes_size('public._reference53')),
                  pg_size_pretty(pg_total_relation_size('public._reference53'))",
                        3,
                    )
                    .await
                    .unwrap()
                    .remove(0);
                let actual = text
                    .lines()
                    .nth(2)
                    .unwrap()
                    .split('|')
                    .skip(6)
                    .take(3)
                    .map(str::trim)
                    .collect::<Vec<_>>();
                assert_eq!(
                    actual,
                    row.iter().map(|c| c.as_text().unwrap()).collect::<Vec<_>>()
                );
                println!("{actual:?}");
            }
            assert_eq!(
                text.matches('—').count(),
                if denied { 5 } else { 0 },
                "{text}"
            );
        }
    }
    session.close().await.unwrap();

    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["verbose_tables_live", "--ignored", "--nocapture"])
        .env("OPEN_SDBL_SIZE_TEST_STDIN", "1")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"\\dt+\n\\dt\n\\q\n")
        .unwrap();
    let result = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(result.status.success(), "{stderr}");
    assert_eq!(
        stderr.matches("warning: some table measurements").count(),
        usize::from(std::env::var_os("OPEN_SDBL_SIZE_TEST_DENIED").is_some())
    );
}
