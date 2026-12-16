use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use open_sdbl::metadata::{MetadataSnapshot, RoleRights};

use super::*;

#[path = "report_live.rs"]
mod report_live;

const LINK: &str =
    "e1cib/data/Справочник.ДополнительныеОтчетыИОбработки?ref=93fe02d78b8d8e9911f1eb613e006f9e";
const FIND: &str = "SELECT * FROM onec_find_external($1, $2)";
const SHOW: &str = "SELECT onec_show_external($1, $2)";
const DCS: &str = "SELECT * FROM onec_dcs_queries(onec_show_external($1, $2))";
const VARIANT_SQL: &str = "
    SELECT * FROM onec_dcs_queries(
        CASE onec_ref_type(onec_get_attribute_text($1, 'Отчет'))
            WHEN 'Справочник.ДополнительныеОтчетыИОбработки' THEN
                onec_show_external(onec_get_attribute_text($1, 'Отчет'), $2)
            WHEN 'Справочник.ИдентификаторыОбъектовМетаданных' THEN
                onec_show_metadata(onec_get_metadata_ref(
                    onec_get_attribute_text($1, 'Отчет.ПолноеИмя'),
                    'ОсновнаяСхемаКомпоновкиДанных'))
            ELSE NULL
        END
    )";
const EXTERNAL_VARIANT: &str =
    "e1cib/data/Справочник.ВариантыОтчетов?ref=93fe02d78b8d8e9911f1eb702409a1a0";
const CONFIG_VARIANT: &str =
    "e1cib/data/Справочник.ВариантыОтчетов?ref=a2633c7c3fc28cd011ee2aea73c84b73";
const ROOT: &str = "ВнешнийОтчет.ExternalProbe";
const FORM: &str = "ВнешнийОтчет.ExternalProbe.Формы.ProbeForm";
const FORM_MODULE: &str = "ВнешнийОтчет.ExternalProbe.Формы.ProbeForm.Модуль.bsl";
const SCHEMA: &str = "ВнешнийОтчет.ExternalProbe.Макеты.Schema";
const BLOB: &str = "ВнешнийОтчет.ExternalProbe.Макеты.Blob";
const STORED: &[u8] =
    include_bytes!("../../../../../tests/fixtures/pgwire-external-report/stored.bin");
const REPLACEMENT: &[u8] =
    include_bytes!("../../../../../tests/fixtures/pgwire-external-report/replacement.bin");

fn snapshot() -> &'static MetadataSnapshot {
    static SNAPSHOT: OnceLock<MetadataSnapshot> = OnceLock::new();
    SNAPSHOT.get_or_init(|| {
        let base =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/unf");
        support::demo_resolved_at(&base).snapshot
    })
}

fn access(adjust: impl FnOnce(&mut RoleRights)) -> AccessStore {
    let base = fixture::snapshot();
    let mut rights = fixture::rights(&base, true);
    let owner = open_sdbl::query::find_metadata_object(
        snapshot(),
        "Справочник.ДополнительныеОтчетыИОбработки",
    )
    .unwrap();
    rights.objects[0].object = owner.guid.clone();
    rights.set_for_attributes_by_default = true;
    adjust(&mut rights);
    let mut access = AccessStore::new(snapshot());
    access.set_users(fixture::store(&base, true).users().unwrap().to_vec());
    access.insert_rights(fixture::ROLE.parse().unwrap(), rights);
    access
}

fn operator() -> SessionParameters {
    let mut operator = SessionParameters::new();
    for separator in snapshot()
        .separators()
        .filter_map(|field| field.separation.as_ref())
    {
        if let Some(constant) = &separator.conditional_separation {
            operator.set_separation_condition(constant.clone(), false);
        }
    }
    operator
}

fn storage_reference() -> Cell {
    let mut bytes = vec![0; 64];
    bytes[..7].copy_from_slice(b"STORHDR");
    bytes[16..32].fill(0x12);
    bytes[32..40].copy_from_slice(&(STORED.len() as u64).to_le_bytes());
    Cell::Bytes(bytes)
}

fn variant_access(adjust: impl FnOnce(&mut RoleRights)) -> AccessStore {
    access(|rights| {
        for name in [
            "Справочник.ВариантыОтчетов",
            "Справочник.ИдентификаторыОбъектовМетаданных",
        ] {
            let mut read = rights.objects[0].clone();
            read.object = open_sdbl::query::find_metadata_object(snapshot(), name)
                .unwrap()
                .guid
                .clone();
            rights.objects.push(read);
        }
        adjust(rights);
    })
}

const EDITED_ID: &str = "93fe02d78b8d8e9911f1eb702409a1a2";

fn variant_harness() -> Harness {
    use crate::inspection::fixture::REPORT_PATH;
    let edited = AtomicBool::new(false);
    let harness = Harness::new(Options {
        snapshot: Some(snapshot().clone()),
        access: Some(variant_access(|_| {})),
        operator: operator(),
        responder: Arc::new(move |sql, width| {
            if sql.contains("_reference25") {
                if sql.contains("__restricted") {
                    assert!(sql.contains("00000000000000000000000000000000"), "{sql}");
                    return Ok(Vec::new());
                }
                assert_eq!(width, 3, "{sql}");
                assert!(
                    sql.contains("_fld665_rtref") && sql.contains("_fld665_rrref"),
                    "{sql}"
                );
                let (type_number, id) = if sql.contains(EDITED_ID) {
                    // Model a committed edit immediately after the first projection.
                    if edited.swap(true, Ordering::Relaxed) {
                        (57u32, "00000000000000000000000000000101")
                    } else {
                        (49u32, LINK.split_once("?ref=").unwrap().1)
                    }
                } else if sql.contains("93fe02d78b8d8e9911f1eb702409a1a0") {
                    (49u32, LINK.split_once("?ref=").unwrap().1)
                } else if sql.contains("a2633c7c3fc28cd011ee2aea73c84b73") {
                    (57u32, "00000000000000000000000000000101")
                } else {
                    return Ok(Vec::new());
                };
                let mut bytes = type_number.to_be_bytes().to_vec();
                bytes.extend(crate::values::decode_hex(id).unwrap());
                return Ok(vec![vec![
                    Cell::Bytes(vec![open_sdbl::query::TypeValue::TAG_REFERENCE]),
                    Cell::Text(String::new()),
                    Cell::Bytes(bytes),
                ]]);
            }
            assert_eq!(width, 1, "{sql}");
            if sql.contains("_reference49") {
                assert!(sql.contains("_fld989"), "{sql}");
                let package = if sql.contains("0000000000000000000000000000ab12") {
                    include_bytes!(
                        "../../../../../tests/fixtures/pgwire-external-report/processor.bin"
                    )
                    .as_slice()
                } else {
                    STORED
                };
                Ok(vec![vec![Cell::Bytes(package.to_vec())]])
            } else {
                assert!(
                    sql.contains("_reference57") && sql.contains("_fld1170"),
                    "{sql}"
                );
                Ok(vec![vec![Cell::Text(REPORT_PATH.to_owned())]])
            }
        }),
        ..Options::default()
    });
    harness.state.replace(variant_state(variant_access(|_| {})));
    harness
}

fn variant_state(access: AccessStore) -> GatewayState {
    GatewayState::from_parts(snapshot().clone(), access, DatabaseDialect::Postgres)
        .with_inspection(crate::inspection::fixture::report_index())
}

// This cross-package test runs the real HTTP tool router against this gateway
// without linking the database client or production server to a test engine.
#[tokio::test]
#[ignore = "starts the synthetic gateway on loopback and runs the MCP fixture client"]
async fn mcp_report_roundtrip() {
    let harness = variant_harness();
    let server = crate::tests::psql::Server::start(&harness).await;
    let port = server.port();
    let output = tokio::task::spawn_blocking(move || {
        std::process::Command::new(env!("CARGO"))
            .args([
                "test",
                "--locked",
                "-p",
                "open-sdbl-mcp",
                "--",
                "--ignored",
                "--exact",
                "tests::gateway_fixture_client",
            ])
            .env("SDBL_MCP_PGWIRE_HOST", "127.0.0.1")
            .env("SDBL_MCP_PGWIRE_PORT", port.to_string())
            .env("SDBL_MCP_PGWIRE_INSECURE_LOOPBACK", "1")
            .env("SDBL_MCP_PGWIRE_USER", USER)
            .env_remove("SDBL_MCP_PGWIRE_PASSWORD_FILE")
            .env("SDBL_MCP_PGWIRE_PASSWORD", PASSWORD)
            .env("MCP_TEST_VARIANT", EXTERNAL_VARIANT)
            .env("MCP_TEST_BUILTIN", CONFIG_VARIANT)
            .env(
                "MCP_TEST_PROCESSOR",
                format!(
                    "{}?ref=0000000000000000000000000000ab12",
                    LINK.split_once("?ref=").unwrap().0
                ),
            )
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    assert!(
        output.status.success() && !harness.statements().is_empty(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn report_variants_choose_only_the_selected_source() {
    use crate::inspection::fixture::REPORT_PATH;
    let harness = variant_harness();
    let mut client = connect(&harness).await;
    let stmt = client.prepare(VARIANT_SQL).await.unwrap();
    assert_eq!(stmt.params(), &[Type::TEXT; 2]);
    assert_eq!(
        stmt.columns().iter().map(|c| c.name()).collect::<Vec<_>>(),
        ["name", "query"]
    );
    assert!(harness.statements().is_empty());

    for (link, selected_table, count) in [
        (EXTERNAL_VARIANT, "_reference49", 1),
        (CONFIG_VARIANT, "_reference57", 0),
    ] {
        let before = harness.statements().len();
        let simple = client
            .simple_query(
                &VARIANT_SQL
                    .replace("$1", &format!("'{link}'"))
                    .replace("$2", "'Макеты.Schema'"),
            )
            .await
            .unwrap();
        let simple: Vec<_> = simple
            .iter()
            .filter_map(|msg| match msg {
                SimpleQueryMessage::Row(row) => Some((row.get(0).unwrap(), row.get(1).unwrap())),
                _ => None,
            })
            .collect();
        assert_eq!(simple.len(), count);
        let transaction = client.transaction().await.unwrap();
        let portal = transaction
            .bind(&stmt, &[&link, &"Макеты.Schema"])
            .await
            .unwrap();
        let rows = transaction.query_portal(&portal, 1).await.unwrap();
        assert!(
            transaction
                .query_portal(&portal, 1)
                .await
                .unwrap()
                .is_empty()
        );
        transaction.commit().await.unwrap();
        assert_eq!(
            rows.iter()
                .map(|r| (r.get::<_, &str>(0), r.get::<_, &str>(1)))
                .collect::<Vec<_>>(),
            simple,
        );
        if count == 1 {
            assert_eq!(simple, [("Probe", "ВЫБРАТЬ 1 КАК Значение")]);
        }
        let statements = harness.statements();
        let reads_per_query = &statements[before..];
        assert_eq!(reads_per_query.len(), 4);
        for reads in reads_per_query.chunks_exact(2) {
            assert!(reads[0].contains("_reference25"));
            assert!(reads[1].contains(selected_table), "{reads:?}");
        }
    }
    let before = harness.statements().len();
    let edited_link = format!(
        "{}?ref={EDITED_ID}",
        EXTERNAL_VARIANT.split_once("?ref=").unwrap().0
    );
    for expected_count in [1, 0] {
        let rows = client
            .query(&stmt, &[&edited_link, &"Макеты.Schema"])
            .await
            .unwrap();
        assert_eq!(rows.len(), expected_count);
    }
    assert_eq!(harness.statements().len(), before + 4);
    let before = harness.statements().len();
    let missing = EXTERNAL_VARIANT.replace("09a1a0", "09a1a1");
    assert!(
        client
            .query(&stmt, &[&missing, &"Макеты.Schema"])
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(harness.statements().len(), before + 1);

    use open_sdbl_pgwire_client::{GatewayReport, InspectionError};
    let report = GatewayReport::resolve(&client, EXTERNAL_VARIANT)
        .await
        .unwrap();
    assert_eq!(report.root(), ROOT);
    assert!(report.source(ROOT).await.unwrap().contains("Возврат 1;"));
    assert!(
        report
            .source("Формы.ProbeForm.Модуль.bsl")
            .await
            .unwrap()
            .contains("ProbeForm")
    );
    assert_eq!(
        report
            .source("Отчет.Чужой.МодульОбъекта.bsl")
            .await
            .unwrap_err(),
        InspectionError::NotFound
    );
    assert!(matches!(
        report.datasets(None).await,
        Err(InspectionError::SelectTemplate)
    ));
    let (path, queries) = report.datasets(Some("Макеты.Schema")).await.unwrap();
    assert_eq!(path, SCHEMA);
    assert_eq!(queries[0].query, "ВЫБРАТЬ 1 КАК Значение");
    let built_in = GatewayReport::resolve(&client, CONFIG_VARIANT)
        .await
        .unwrap();
    assert_eq!(built_in.root(), REPORT_PATH);
    assert_eq!(
        built_in.main_schema(),
        Some(crate::inspection::fixture::REPORT_SCHEMA)
    );
    let (path, queries) = built_in.datasets(None).await.unwrap();
    assert_eq!(path, crate::inspection::fixture::REPORT_SCHEMA);
    assert!(queries.is_empty());
    assert!(matches!(
        GatewayReport::resolve(&client, &missing).await,
        Err(InspectionError::NotFound)
    ));
    assert!(matches!(
        GatewayReport::resolve(&client, "Справочник.Секрет").await,
        Err(InspectionError::InvalidTarget)
    ));
    let before = harness.statements().len();
    harness
        .state
        .replace(variant_state(variant_access(|rights| {
            let mut restriction = fixture::sample_restriction();
            restriction.condition =
                "ГДЕ Ссылка = ЗНАЧЕНИЕ(Справочник.ВариантыОтчетов.ПустаяСсылка)".into();
            restriction.fields.clear();
            rights.objects[1].rights[0].restrictions.push(restriction);
        })));
    assert!(
        client
            .query(&stmt, &[&EXTERNAL_VARIANT, &"Макеты.Schema"])
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(harness.statements().len(), before + 1);
    assert!(matches!(
        GatewayReport::resolve(&client, EXTERNAL_VARIANT).await,
        Err(InspectionError::NotFound)
    ));

    harness
        .state
        .replace(variant_state(variant_access(deny_storage_field)));
    let error = client
        .query(&stmt, &[&EXTERNAL_VARIANT, &"Макеты.Schema"])
        .await
        .unwrap_err();
    assert_eq!(error.code(), Some(&SqlState::INSUFFICIENT_PRIVILEGE));
    assert_eq!(harness.statements().len(), before + 3);
    assert!(matches!(
        GatewayReport::resolve(&client, EXTERNAL_VARIANT).await,
        Err(InspectionError::Denied)
    ));
}

#[tokio::test]
async fn registered_report_discovery_and_text_read() {
    let inline = Arc::new(AtomicBool::new(false));
    let harness = Harness::new(Options {
        snapshot: Some(snapshot().clone()),
        access: Some(access(|_| {})),
        operator: operator(),
        responder: Arc::new({
            let inline = inline.clone();
            move |sql, cols| {
                assert_eq!(cols, 1, "{sql}");
                assert!(!sql.contains("e1cib/") && !sql.contains("onec_"), "{sql}");
                if sql.contains("FROM binarydata") {
                    assert!(sql.contains("12121212121212121212121212121212"));
                    assert!(sql.ends_with("ORDER BY f_off"));
                    return Ok(STORED
                        .chunks(1024)
                        .map(|part| vec![Cell::Bytes(part.to_vec())])
                        .collect());
                }
                assert!(
                    sql.contains("_reference49") && sql.contains("_fld989"),
                    "{sql}"
                );
                if !sql.contains("93fe02d78b8d8e9911f1eb613e006f9e") {
                    return Ok(Vec::new());
                }
                let value = if inline.load(Ordering::Relaxed) {
                    Cell::Bytes(REPLACEMENT.to_vec())
                } else {
                    storage_reference()
                };
                Ok(vec![vec![value]])
            }
        }),
        ..Options::default()
    });
    let mut client = connect(&harness).await;
    let simple = client
        .simple_query(&format!("SELECT * FROM onec_find_external('{LINK}');"))
        .await
        .unwrap();
    let mut paths = simple
        .iter()
        .filter_map(|message| match message {
            SimpleQueryMessage::Row(row) => row.get("metadata_path"),
            _ => None,
        })
        .collect::<Vec<_>>();
    paths.sort_unstable();
    assert_eq!(paths, [ROOT, BLOB, SCHEMA, FORM, FORM_MODULE]);

    for filter in ["NULL", "$1", "CASE 'x' WHEN 'x' THEN NULL END"] {
        let sql = format!("SELECT * FROM onec_find_external('{LINK}', {filter})");
        let null: Option<&str> = None;
        let params: &[&(dyn tokio_postgres::types::ToSql + Sync)] =
            if filter == "$1" { &[&null] } else { &[] };
        let rows = client.query(&sql, params).await.unwrap();
        let mut found = rows
            .iter()
            .map(|row| row.get::<_, &str>(0))
            .collect::<Vec<_>>();
        found.sort_unstable();
        assert_eq!(found, paths);
    }

    let find = client.prepare(FIND).await.unwrap();
    assert_eq!(find.params(), &[Type::TEXT; 2]);
    assert_eq!(find.columns()[0].type_(), &Type::TEXT);
    assert_eq!(find.columns()[0].name(), "metadata_path");
    let transaction = client.transaction().await.unwrap();
    let portal = transaction.bind(&find, &[&LINK, &"мАкЕтЫ"]).await.unwrap();
    for path in [SCHEMA, BLOB] {
        let rows = transaction.query_portal(&portal, 1).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get::<_, &str>(0), path);
    }
    transaction.commit().await.unwrap();

    let show = client.prepare(SHOW).await.unwrap();
    assert_eq!(show.columns()[0].type_(), &Type::TEXT);
    for (path, expected) in [
        (ROOT, "Функция Probe()"),
        (FORM_MODULE, "Процедура ProbeForm()"),
        ("фОРМЫ.ProbeForm.Модуль.bsl", "Процедура ProbeForm()"),
    ] {
        let text: String = client
            .query_one(&show, &[&LINK, &path])
            .await
            .unwrap()
            .get(0);
        assert!(text.contains(expected));
    }
    for path in [SCHEMA, "мАКЕТЫ.Schema"] {
        let rows = client.query(DCS, &[&LINK, &path]).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get::<_, &str>("name"), "Probe");
        assert_eq!(rows[0].get::<_, &str>("query"), "ВЫБРАТЬ 1 КАК Значение");
    }
    for (path, code) in [
        (BLOB, "0A000"),
        ("Макеты.Blob", "0A000"),
        (FORM, "0A000"),
        ("Формы.ProbeForm", "0A000"),
        ("ВнешнийОтчет.Other.Макеты.Schema", "42704"),
        ("Макеты.ОсновнаяСхемаКомпоновкиДанных", "42704"),
        ("Unknown", "42704"),
    ] {
        let error = client.query(&show, &[&LINK, &path]).await.unwrap_err();
        assert_eq!(error.code().unwrap().code(), code);
        if path == FORM || path == "Формы.ProbeForm" {
            assert!(error.as_db_error().unwrap().message().contains(FORM_MODULE));
        }
    }

    // Replace the part-backed ERF with a different inline ERF on the same link.
    inline.store(true, Ordering::Relaxed);
    let before = harness.statements().len();
    let rows = client.query(&find, &[&LINK, &None::<&str>]).await.unwrap();
    let replacement_root = "ВнешнийОтчет.ReplacementProbe";
    let layout = "ВнешнийОтчет.ReplacementProbe.Формы.LayoutOnly";
    let replacement_schema = "ВнешнийОтчет.ReplacementProbe.Макеты.Schema";
    let duplicate_schema = "ВнешнийОтчет.ReplacementProbe.Макеты.schema";
    let mut paths: Vec<&str> = rows.iter().map(|row| row.get(0)).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            replacement_root,
            replacement_schema,
            duplicate_schema,
            layout
        ]
    );
    assert_eq!(harness.statements().len(), before + 1);
    let module = client
        .query_one(&show, &[&LINK, &replacement_root])
        .await
        .unwrap();
    assert!(module.get::<_, &str>(0).contains("Возврат 2;"));
    for path in [layout, "Формы.LayoutOnly"] {
        let form = client.query_one(&show, &[&LINK, &path]).await.unwrap();
        assert_eq!(form.get::<_, &str>(0), r#"<Form name="LayoutOnly"/>"#);
    }
    for path in [replacement_schema, "Макеты.Schema"] {
        let error = client.query(&show, &[&LINK, &path]).await.unwrap_err();
        assert_eq!(error.code(), Some(&SqlState::AMBIGUOUS_FUNCTION));
    }
    let absent_module = format!("{layout}.Модуль.bsl");
    for path in [ROOT, SCHEMA, "Формы.ProbeForm", &absent_module] {
        let error = client.query(&show, &[&LINK, &path]).await.unwrap_err();
        assert_eq!(error.code(), Some(&SqlState::UNDEFINED_OBJECT));
    }

    let missing = LINK.replace("93fe", "93ff");
    assert!(
        client
            .query(&find, &[&missing, &""])
            .await
            .unwrap()
            .is_empty()
    );
    let row = client.query_one(&show, &[&missing, &ROOT]).await.unwrap();
    assert_eq!(row.get::<_, Option<&str>>(0), None);
    assert!(
        client
            .query(DCS, &[&missing, &SCHEMA])
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn registered_report_bounds_inline_bytes_in_the_authorized_query() {
    let budget = 8192;
    let harness = Harness::new(Options {
        snapshot: Some(snapshot().clone()),
        access: Some(access(|_| {})),
        operator: operator(),
        limits: GatewayLimits {
            catalog_allocation_bytes: budget,
            ..GatewayLimits::default()
        },
        responder: Arc::new(move |sql, cols| {
            assert_eq!(cols, 1);
            assert!(
                sql.contains("_reference49") && sql.contains("_fld989"),
                "{sql}"
            );
            let length = sql
                .strip_prefix("SELECT SUBSTRING(c0, 1, ")
                .and_then(|tail| tail.split_once(") FROM ("))
                .and_then(|(length, _)| length.parse::<usize>().ok())
                .unwrap();
            assert!(length <= budget + 1);
            Ok(vec![vec![Cell::Bytes(vec![0; length])]])
        }),
        ..Options::default()
    });
    let client = connect(&harness).await;
    for (sql, argument) in [(FIND, ""), (SHOW, ROOT)] {
        let error = client.query(sql, &[&LINK, &argument]).await.unwrap_err();
        assert_eq!(error.code(), Some(&SqlState::PROGRAM_LIMIT_EXCEEDED));
    }
    assert_eq!(harness.statements().len(), 2);
}

#[tokio::test]
async fn registered_report_with_denied_field_access_never_reads_the_blob() {
    let harness = Harness::new(Options {
        snapshot: Some(snapshot().clone()),
        operator: operator(),
        access: Some(access(deny_storage_field)),
        responder: Arc::new(|sql, _| panic!("unexpected database query: {sql}")),
        ..Options::default()
    });
    let client = connect(&harness).await;
    let error = client.query(SHOW, &[&LINK, &ROOT]).await.unwrap_err();
    assert_eq!(error.code(), Some(&SqlState::INSUFFICIENT_PRIVILEGE));
    assert!(harness.statements().is_empty());
}

fn deny_storage_field(rights: &mut RoleRights) {
    let measured = open_sdbl::metadata::parse_role_rights(include_bytes!(
        "../../../../../tests/fixtures/access/unf_76702e9e-fa7a-4b98-befa-f9b37db2dae0.0.deflate"
    ))
    .unwrap();
    let owner = &rights.objects[0];
    let mut field = measured
        .objects
        .into_iter()
        .find(|entry| !entry.members.is_empty())
        .unwrap();
    field.object = owner.object.clone();
    field.members.truncate(1);
    field.members[0].id = "bc6a47a1-a3f3-4d7e-9dad-099bd3dba751".parse().unwrap();
    field.rights = owner.rights.clone();
    field.rights[0].allowed = false;
    rights.objects.push(field);
}

#[tokio::test]
async fn registered_report_filtered_by_rls_and_separation_never_reads_the_blob() {
    let harness = Harness::new(Options {
        snapshot: Some(snapshot().clone()),
        operator: operator(),
        access: Some(access(|rights| {
            let mut restriction = fixture::sample_restriction();
            restriction.condition =
                "ГДЕ Ссылка = ЗНАЧЕНИЕ(Справочник.ДополнительныеОтчетыИОбработки.ПустаяСсылка)"
                    .into();
            restriction.fields.clear();
            rights.objects[0].rights[0].restrictions.push(restriction);
        })),
        responder: Arc::new(|sql, _| {
            assert!(sql.contains("_reference49"), "{sql}");
            assert!(sql.contains("_fld405\" = 0"), "{sql}");
            assert!(sql.contains("00000000000000000000000000000000"), "{sql}");
            Ok(Vec::new())
        }),
        ..Options::default()
    });
    let client = connect(&harness).await;
    assert!(client.query(FIND, &[&LINK, &""]).await.unwrap().is_empty());
    let row = client.query_one(SHOW, &[&LINK, &ROOT]).await.unwrap();
    assert_eq!(row.get::<_, Option<&str>>(0), None);
    assert_eq!(harness.statements().len(), 2);
}

#[tokio::test]
#[ignore = "requires PostgreSQL UNF with the measured report, psql and the matching local ERF"]
async fn registered_report_live_unf() {
    use std::process::Command;

    // Use the normal test login and rights, then send its compiled reads to UNF.
    // psql obtains the database credential from its usual environment or pgpass.
    let user = std::env::var("OPEN_SDBL_SERVE_PG_USER").expect("database user");
    let host = std::env::var("OPEN_SDBL_SERVE_PG_HOST").expect("database host");
    let database = std::env::var("OPEN_SDBL_SERVE_PG_DATABASE").expect("database name");
    let filename = std::env::var("OPEN_SDBL_UNF_REPORT_ERF").expect("local ERF path");
    let package = std::fs::read(filename).unwrap();
    let expected = open_sdbl::metadata::ExternalReport::parse(&package, 16 * 1024 * 1024).unwrap();
    let harness = Harness::new(Options {
        snapshot: Some(snapshot().clone()),
        operator: operator(),
        access: Some(access(|_| {})),
        responder: Arc::new(move |sql, width| {
            assert_eq!(width, 1);
            let output = Command::new("psql")
                .args([
                    "-XwAtq", "-h", &host, "-U", &user, "-d", &database, "-c", sql,
                ])
                .env(
                    "PGOPTIONS",
                    "-c default_transaction_read_only=on -c statement_timeout=15000",
                )
                .output()
                .expect("psql is installed");
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            Ok(std::str::from_utf8(&output.stdout)
                .unwrap()
                .lines()
                .map(|line| {
                    let hex = line.strip_prefix("\\x").expect("a bytea value");
                    vec![Cell::Bytes(crate::values::decode_hex(hex).unwrap())]
                })
                .collect())
        }),
        ..Options::default()
    });
    let client = connect(&harness).await;
    let rows = client.query(FIND, &[&LINK, &""]).await.unwrap();
    let paths: Vec<&str> = rows.iter().map(|row| row.get(0)).collect();
    let root = "ВнешнийОтчет.ВнешнийОтчетДляУНФ";
    let schema = format!("{root}.Макеты.ОсновнаяСхемаКомпоновкиДанных");
    assert_eq!(paths, [root, &schema]);
    for path in paths {
        let row = client.query_one(SHOW, &[&LINK, &path]).await.unwrap();
        assert_eq!(
            row.get::<_, &str>(0),
            crate::inspection::external::show(&expected, path, 16 * 1024 * 1024).unwrap()
        );
    }
    let rows = client.query(DCS, &[&LINK, &schema.as_str()]).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<_, &str>("name"), "НаборДанных1");
    assert!(rows[0].get::<_, &str>("query").starts_with("ВЫБРАТЬ"));
}

#[tokio::test]
async fn registered_processor_discovery_bsl_and_schema() {
    let harness = Harness::new(Options {
        snapshot: Some(snapshot().clone()),
        access: Some(access(|_| {})),
        operator: operator(),
        responder: Arc::new(|sql, width| {
            assert_eq!(width, 1);
            assert!(sql.contains("_reference49") && sql.contains("_fld989"));
            Ok(vec![vec![Cell::Bytes(
                include_bytes!(
                    "../../../../../tests/fixtures/pgwire-external-report/processor.bin"
                )
                .to_vec(),
            )]])
        }),
        ..Options::default()
    });
    let client = connect(&harness).await;
    let paths = client.query(FIND, &[&LINK, &""]).await.unwrap();
    let root = "ВнешняяОбработка.ExternalProbe";
    assert!(paths.iter().any(|r| r.get::<_, &str>(0) == root));
    let module = client.query_one(SHOW, &[&LINK, &root]).await.unwrap();
    assert!(module.get::<_, &str>(0).contains("Возврат 1;"));
    let dataset = client
        .query_one(DCS, &[&LINK, &"Макеты.Schema"])
        .await
        .unwrap();
    assert_eq!(dataset.get::<_, &str>(1), "ВЫБРАТЬ 1 КАК Значение");
}
