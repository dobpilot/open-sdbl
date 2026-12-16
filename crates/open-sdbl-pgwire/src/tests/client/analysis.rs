use super::*;
use serde_json::{Value, json};

const REG: &str = "РегистрНакопления.ЗамерОстатков";
const COMPARE: &str = "SELECT onec_compare_queries($1,$2,$3)";
const QUERY: &str = "ВЫБРАТЬ 1 КАК Число";
fn dialects() -> [DatabaseDialect; 2] {
    [
        DatabaseDialect::Postgres,
        DatabaseDialect::MsSql {
            backend: open_sdbl::query::MsSqlBackend::default(),
        },
    ]
}
async fn call(client: &Client, sql: &str, params: &[&str]) -> Value {
    use futures_util::TryStreamExt;
    let rows = client.query_raw(sql, params.iter().copied()).await.unwrap();
    tokio::pin!(rows);
    let row = rows.try_next().await.unwrap().unwrap();
    assert!(rows.try_next().await.unwrap().is_none());
    serde_json::from_str(row.get(0)).unwrap()
}

#[tokio::test]
async fn metadata_and_storage_follow_visibility() {
    for dialect in dialects() {
        for read in [true, false] {
            let harness = Harness::new(Options {
                access: Some(fixture::store_with(&fixture::snapshot(), read, |u| {
                    u.administrative = read
                })),
                measurements: Some(crate::tests::catalog::size_fixture()),
                dialect,
                ..Options::default()
            });
            let client = connect(&harness).await;
            let expected = if read {
                Some(if dialect == DatabaseDialect::Postgres {
                    8192i64
                } else {
                    16384
                })
            } else {
                None
            };
            let size = client
                .query_one(
                    "SELECT pg_catalog.pg_database_size(current_database())",
                    &[],
                )
                .await
                .unwrap();
            assert_eq!(size.get::<_, Option<i64>>(0), expected);
            let overview = call(&client, "SELECT onec_database_overview()", &[]).await;
            assert_eq!(overview["total_bytes"], json!(expected));
            assert_eq!(overview["compare_enabled"], false);
            harness
                .journal
                .lock()
                .unwrap()
                .measurement
                .as_mut()
                .unwrap()
                .estimated_rows = Some(137);
            let args = json!({"names":[REG,REG]}).to_string();
            let stats = call(&client, "SELECT onec_relation_statistics($1)", &[&args]).await;
            assert_eq!(stats["relations"][0]["available"], read, "{stats}");
            assert_eq!(harness.journal.lock().unwrap().measured, usize::from(read));
            if read {
                assert_eq!(stats["relations"][0]["estimated_rows"], 137);
            }
            for key in ["fields", "indexes", "dependencies"] {
                let info = call(&client, &format!("SELECT onec_metadata_{key}($1)"), &[REG]).await;
                if read {
                    if key == "fields" {
                        assert!(
                            info.as_array()
                                .is_some_and(|a| a.iter().any(|f| f["name"] == "Количество")),
                            "{info}"
                        );
                    } else {
                        assert!(info.is_array() || info.is_null(), "{info}");
                    }
                } else {
                    assert_eq!(info["error"], "unknown_object")
                }
            }
        }
    }
}

#[tokio::test]
async fn partition_window_and_switchable_key_compile_for_both_dialects() {
    for dialect in dialects() {
        let harness = Harness::new(Options {
            dialect,
            unrestricted_access: true,
            ..Options::default()
        });
        let client = connect(&harness).await;
        for enabled in [false, true] {
            let args = json!({
                "query":format!("ВЫБРАТЬ Д.Период КАК Дата, Д.Количество КАК Количество ИЗ {REG} КАК Д ГДЕ Д.Период МЕЖДУ &С И &До И (НЕ &ИспользоватьКлюч ИЛИ Д.Категория = &Категория)"),
                "parameters":[
                    {"name":"С","value":{"type":"date","year":2026,"month":4,"day":1}},
                    {"name":"До","value":{"type":"date","year":2026,"month":4,"day":7,"hour":23,"minute":59,"second":59}},
                    {"name":"ИспользоватьКлюч","value":{"type":"boolean","value":enabled}},
                    {"name":"Категория","value":{"type":"string","value":"sample-not-for-output"}}
                ],
                "native_plan":true
            }).to_string();
            let plan = call(&client, "SELECT onec_explain_query($1)", &[&args]).await;
            assert_eq!(plan["withheld"], false, "{plan}");
            assert!(
                plan["stages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|s| s["operation"] == "filter")
            );
            assert!(!plan.to_string().contains("sample-not-for-output"));
        }
    }
}

#[tokio::test]
async fn filter_selectivity_uses_visible_input_rows() {
    use open_sdbl_plan::{ColumnFacts, TableFacts, ValueOrder};
    for dialect in dialects() {
        let harness = Harness::new(Options {
            dialect,
            ..Options::default()
        });
        let client = connect(&harness).await;
        for rows in [Some(100.), Some(0.), None] {
            harness.journal.lock().unwrap().next_catalog.insert(
                "_accumrg1".into(),
                TableFacts {
                    rows,
                    columns: [(
                        "_fld3".into(),
                        ColumnFacts {
                            ordering: Some(ValueOrder::Number),
                            distinct: Some(4.),
                            null_fraction: Some(0.),
                            frequent: vec![("7".into(), 0.25)],
                            ..Default::default()
                        },
                    )]
                    .into(),
                    ..Default::default()
                },
            );
            let args = json!({"query":format!("{SELECT} ГДЕ Количество = 7")}).to_string();
            let plan = call(&client, "SELECT onec_explain_query($1)", &[&args]).await;
            let stages = plan["stages"].as_array().unwrap();
            let filter = stages.iter().find(|s| s["operation"] == "filter").unwrap();
            let term = &filter["predicate_estimates"][0];
            assert_eq!(term["fraction"], json!(0.25), "{plan}");
            assert_eq!(term["basis"], "observed value frequency");
            assert!(!term["condition"].as_str().unwrap().contains('7'));
            assert_eq!(filter["estimated_input_rows"], json!(rows), "{plan}");
            assert_eq!(
                filter["estimated_rows"],
                json!(rows.map(|n| n * 0.25)),
                "{plan}"
            );
            assert_eq!(
                filter["estimated_selectivity"],
                json!(rows.filter(|n| *n > 0.).map(|_| 0.25)),
                "{plan}"
            );
            assert!(
                stages
                    .iter()
                    .filter(|s| s["operation"] != "filter")
                    .all(|s| s.get("estimated_selectivity").is_none())
            );
        }
    }
}

#[tokio::test]
async fn structured_plan_and_authorization() {
    for dialect in dialects() {
        let harness = Harness::new(Options {
            dialect,
            ..Options::default()
        });
        let client = connect(&harness).await;
        let value = call(
            &client,
            &format!("EXPLAIN (FORMAT JSON, DB_PLAN) {SELECT} ГДЕ Количество >= 1234567"),
            &[],
        )
        .await;
        assert_eq!(value["withheld"], false);
        assert_eq!(value["storage_withheld"], true);
        assert_eq!(value["tables"], json!([]));
        assert!(!value.to_string().contains("1234567"));
        assert!(
            value["stages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["operation"] == "filter")
        );
        assert!(
            client
                .simple_query(&format!("EXPLAIN (FORMAT JSON, COLLECT_STATS) {SELECT}"))
                .await
                .is_err()
        );
        assert_eq!(harness.journal.lock().unwrap().collections, 0);
        assert!(harness.statements().is_empty());
        let invalid = call(&client, COMPARE, &[QUERY, "secret-value", "{}"]).await;
        assert_eq!(invalid["input"], "candidate");
        assert!(!invalid.to_string().contains("secret-value"));
        let disabled = call(
            &client,
            COMPARE,
            &[QUERY, QUERY, r#"{"compare_rows":true}"#],
        )
        .await;
        assert_eq!(disabled["error"], "comparison_disabled");
        let typed=json!({"query":"ВЫБРАТЬ &Код КАК Код","parameters":[{"name":"Код","value":{"type":"string","value":"sentinel"}}]}).to_string();
        let bound = call(&client, "SELECT onec_explain_query($1)", &[&typed]).await;
        assert_eq!(bound["columns"][0]["label"], "Код", "{bound}");
        assert!(!bound.to_string().contains("sentinel"));
        let harness = Harness::new(Options {
            dialect,
            allow_compare: true,
            access: Some(fixture::restricted_store(
                &fixture::snapshot(),
                "ГДЕ Категория = \"Разрешено\"",
            )),
            ..Options::default()
        });
        let client = connect(&harness).await;
        let restricted = call(
            &client,
            COMPARE,
            &[SELECT, SELECT, r#"{"compare_rows":true}"#],
        )
        .await;
        assert_eq!(restricted["original"]["withheld"], true, "{restricted}");
        let scoped = call(
            &client,
            &format!("EXPLAIN (FORMAT JSON) {SELECT} ГДЕ Количество = 7"),
            &[],
        )
        .await;
        assert_eq!(scoped["withheld"], true);
        assert!(scoped["stages"].as_array().unwrap().iter().all(|s| {
            s["estimated_input_rows"].is_null()
                && s["estimated_selectivity"].is_null()
                && s["predicate_estimates"].is_null()
        }));
        assert_eq!(restricted["comparison"]["status"], "restricted_source");
        assert!(!restricted.to_string().contains("Разрешено"));
        assert_eq!(harness.journal.lock().unwrap().statistics, 0);
        assert!(harness.statements().is_empty());
    }
}

#[tokio::test]
async fn comparison_needs_both_opt_ins_and_rolls_back() {
    for dialect in dialects() {
        for count in [2, 10001] {
            let harness = Harness::new(Options {
                dialect,
                allow_compare: true,
                responder: Arc::new(move |_, _| {
                    Ok(vec![vec![Cell::Text("row-sentinel".into())]; count])
                }),
                ..Options::default()
            });
            let client = connect(&harness).await;
            let check = call(&client, COMPARE, &[QUERY, QUERY, "{}"]).await;
            assert_eq!(check["columns_match"], true, "{check}");
            assert_eq!(check["comparison"]["status"], "not_requested");
            let mismatch = call(
                &client,
                COMPARE,
                &[QUERY, "ВЫБРАТЬ 1 КАК Другое", r#"{"compare_rows":true}"#],
            )
            .await;
            assert_eq!(mismatch["columns_match"], false);
            assert!(harness.statements().is_empty());
            let result = call(
                &client,
                COMPARE,
                &[QUERY, QUERY, r#"{"compare_rows":true}"#],
            )
            .await;
            assert!(!result.to_string().contains("row-sentinel"));
            let status = if count == 2 {
                "observed"
            } else {
                "limit_exceeded"
            };
            assert_eq!(result["comparison"]["status"], status, "{result}");
            assert_eq!(
                result["comparison"]["rows_equal"],
                if count == 2 { json!(true) } else { Value::Null }
            );
            assert!(harness.journal.lock().unwrap().events.contains(&"rollback"));
        }
    }
}
