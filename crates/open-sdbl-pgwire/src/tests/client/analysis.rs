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

const BATCH: &str = "SELECT 1 AS X INTO T1; SELECT X INTO T2 FROM T1; SELECT X INTO T3 FROM T2; SELECT X INTO T4 FROM T3; SELECT SUM(X) AS ResultQty FROM (SELECT X FROM T4 UNION ALL SELECT X FROM T2) AS Combined";
async fn report(client: &Client, query: &str) -> Value {
    call(
        client,
        "SELECT onec_explain_query($1)",
        &[&json!({"query":query,"native_plan":true}).to_string()],
    )
    .await
}
#[tokio::test]
async fn structured_batch() {
    for dialect in dialects() {
        let harness = Harness::new(Options {
            dialect,
            unrestricted_access: true,
            ..Default::default()
        });
        let client = connect(&harness).await;
        let result = report(&client, BATCH).await;
        assert_eq!(result["columns"][0]["label"], "ResultQty", "{result}");
        assert_eq!(
            result["roots"],
            json!([result["statement_roots"][4]["stage"]])
        );
        assert_eq!(result["statement_roots"][4]["dependencies"], json!([1, 3]));
        assert_eq!(result["statement_roots"][1]["role"], "placement");
        assert_eq!(result["statement_roots"][4]["role"], "result");
        assert!(result["native_plan"].is_null() || result["native_plan"].is_array());
        for q in ["SELECT 1 AS X INTO T1", "SELECT 1 AS X; SELECT 2 AS Y"] {
            let error = report(&client, q).await;
            assert_eq!(error["error"], "single_report_required", "{error}");
        }
        let error = report(&client, &BATCH.replace("1 AS X", "&N AS X")).await;
        assert_eq!(error["error"], "compilation", "{error}");
        assert_eq!(error["line"], 1);
        assert_eq!(
            report(&client, &"a".repeat(65537)).await["error"],
            "report_too_large"
        );
        assert!(harness.statements().is_empty());
    }
}

#[tokio::test]
async fn batch_access_and_isolation() {
    let q = format!("ВЫБРАТЬ Количество ПОМЕСТИТЬ Temp ИЗ {REG}; SELECT * FROM Temp");
    for restricted in [true, false] {
        let harness = Harness::new(Options {
            allow_compare: true,
            access: Some(if restricted {
                fixture::restricted_store(&fixture::snapshot(), "ГДЕ Категория = \"Разрешено\"")
            } else {
                fixture::store_with(&fixture::snapshot(), false, |_| {})
            }),
            ..Default::default()
        });
        let client = connect(&harness).await;
        let v = report(&client, &q).await;
        if restricted {
            assert_eq!(v["withheld"], true, "{v}");
            assert!(
                v["stages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|s| s["estimated_rows"].is_null())
            );
            assert_eq!(v["tables"], json!([]));
            let result = call(&client, COMPARE, &[&q, &q, r#"{"compare_rows":true}"#]).await;
            assert_eq!(result["comparison"]["status"], "restricted_source");
        } else {
            assert_eq!(v["error"], "compilation", "{v}")
        }
        assert_eq!(
            report(&client, "SELECT * FROM Temp").await["error"],
            "compilation"
        );
        assert_eq!(harness.journal.lock().unwrap().statistics, 0);
        assert!(harness.statements().is_empty());
    }
}

#[tokio::test]
async fn batch_cancel_preserves_session() {
    let harness = Harness::new(Options {
        delay: Some(Duration::from_secs(30)),
        ..Default::default()
    });
    let client = Arc::new(connect(&harness).await);
    let running = client.clone();
    let q = format!(
        "EXPLAIN (FORMAT JSON, DB_PLAN) ВЫБРАТЬ Количество ПОМЕСТИТЬ TmpCancel ИЗ {REG}; SELECT * FROM TmpCancel"
    );
    let handle = tokio::spawn(async move { running.simple_query(&q).await });
    tokio::time::timeout(Duration::from_secs(5), async {
        while harness.journal.lock().unwrap().statistics == 0 {
            tokio::task::yield_now().await
        }
        client
            .cancel_token()
            .cancel_query_raw(harness.connect(), NoTls)
            .await
            .unwrap();
        assert_eq!(
            handle.await.unwrap().unwrap_err().code(),
            Some(&SqlState::QUERY_CANCELED)
        );
        assert_eq!(
            report(&client, "SELECT * FROM TmpCancel").await["error"],
            "compilation"
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn batch_compare() {
    for dialect in dialects() {
        for enabled in [true, false] {
            let harness = Harness::new(Options {
                dialect,
                allow_compare: enabled,
                responder: Arc::new(|_, _| Ok(vec![vec![Cell::Text("row-sentinel".into())]])),
                ..Default::default()
            });
            let client = connect(&harness).await;
            let v = call(&client, COMPARE, &[BATCH, BATCH, "{}"]).await;
            assert_eq!(v["columns_match"], true, "{v}");
            assert_eq!(v["comparison"]["status"], "not_requested");
            let changed = BATCH.replace("ResultQty", "OtherQty");
            let mismatch = call(&client, COMPARE, &[BATCH, &changed, "{}"]).await;
            assert_eq!(mismatch["columns_match"], false);
            assert!(harness.statements().is_empty());
            let v = call(
                &client,
                COMPARE,
                &[BATCH, BATCH, r#"{"compare_rows":true}"#],
            )
            .await;
            if enabled {
                assert_eq!(v["comparison"]["status"], "observed", "{v}");
                assert!(!v.to_string().contains("row-sentinel"));
                assert!(harness.journal.lock().unwrap().events.contains(&"rollback"));
            } else {
                assert_eq!(v["error"], "comparison_disabled")
            }
            assert_eq!(
                report(&client, "SELECT * FROM T1").await["error"],
                "compilation"
            );
        }
    }
}

#[tokio::test]
async fn compact_description() {
    let h = Harness::new(Options {
        unrestricted_access: true,
        ..Default::default()
    });
    let c = connect(&h).await;
    let sql = "SELECT onec_describe_object($1)";
    let mut args = json!({"name":REG,"offset":1,"limit":2});
    let full = call(&c, sql, &[&args.to_string()]).await;
    args["compact"] = true.into();
    let small = call(&c, sql, &[&args.to_string()]).await;
    assert_eq!(small["total"], full["total"]);
    assert_eq!(small["offset"], 1);
    assert!(full["indexes"].is_array() || full["indexes"].is_null());
    assert!(small.get("indexes").is_none() && small.get("table").is_none());
    for i in 0..2 {
        let f = &small["attributes"][i];
        assert_eq!(f["name"], full["attributes"][i]["name"]);
        assert_eq!(
            f["reference_targets"],
            full["attributes"][i]["reference_targets"]
        );
        assert!(f["types"].is_array() && f.get("columns").is_none());
    }
}

fn enumeration_fixture(visible: bool, members: bool) -> Options {
    use open_sdbl::metadata::{Guid, resolve_metadata};
    let sample = support::enumeration_value_snapshot();
    let mut ds = sample.descriptors().to_vec();
    let owner = ds[0].object_guid.clone();
    if members {
        for (i, name) in ["Продажи", "Возврат"].iter().enumerate() {
            let mut d = ds[1].clone();
            d.name = name.to_string();
            d.object_guid = format!("d2f8bde9-fadd-4be8-9022-249e3a1ac4b{i}")
                .parse()
                .unwrap();
            ds.push(d);
        }
    } else {
        ds.truncate(1)
    }
    let snapshot = resolve_metadata(
        sample.db_names().clone(),
        ds,
        sample.schema().clone(),
        sample.live_tables().to_vec(),
    )
    .snapshot;
    let base = fixture::snapshot();
    let mut access = AccessStore::new(&snapshot);
    access.set_users(fixture::store(&base, true).users().unwrap().to_vec());
    let mut rights = fixture::rights(&base, false);
    rights.objects[0].object = owner;
    access.insert_rights(fixture::ROLE.parse::<Guid>().unwrap(), rights);
    Options {
        snapshot: Some(snapshot),
        access: Some(access),
        unrestricted_access: visible,
        ..Default::default()
    }
}

#[tokio::test]
async fn enum_pages() {
    for (visible, members) in [(true, true), (false, true), (true, false)] {
        let harness = Harness::new(enumeration_fixture(visible, members));
        let client = connect(&harness).await;
        let mut args = json!({"name":"Перечисление.бит_ВидыСтатусовОбъектов","limit":2});
        let sql = "SELECT onec_list_enum_values($1)";
        let v = call(&client, sql, &[&args.to_string()]).await;
        if !visible {
            assert_eq!(v, json!({"error":"unknown_object"}));
        } else if !members {
            assert_eq!(v["available"], false);
            assert!(v["total"].is_null());
        } else {
            assert_eq!(v["values"], json!(["Статус", "Продажи"]), "{v}");
            assert_eq!(v["total"], 3);
            assert_eq!(
                call(
                    &client,
                    "SELECT onec_describe_object($1)",
                    &[&args.to_string()]
                )
                .await["total"],
                2
            );
            args["offset"] = v["next_offset"].clone();
            let page = call(&client, sql, &[&args.to_string()]).await;
            assert_eq!(page["values"], json!(["Возврат"]));
            assert!(page["next_offset"].is_null());
        }
    }
}

#[tokio::test]
async fn membership_lists() {
    let harness = Harness::new(enumeration_fixture(true, true));
    let client = connect(&harness).await;
    let object = "Перечисление.бит_ВидыСтатусовОбъектов";
    let query = format!("SELECT 1 AS N FROM {object} AS E WHERE E.Ссылка IN (&Kinds)");
    let a = json!({"type":"reference","object":object,"hex":"11".repeat(16)});
    let b = json!({"type":"reference","object":object,"hex":"22".repeat(16)});
    let params = |items: Value| json!([{"name":"Kinds","value":{"type":"list","items":items}}]);
    let valid = params(json!([a, b]));
    let stmt = "SELECT onec_explain_query($1)";
    let send = |q: &str, p: Value| json!({"query":q,"parameters":p}).to_string();
    let v = call(&client, stmt, &[&send(&query, valid.clone())]).await;
    assert!(v["stages"].is_array(), "{v}");
    let canonical =
        json!({"type":"reference","object":object,"uuid":"22222222-2222-2222-2222-222222222222"});
    let mixed = params(json!([a, canonical]));
    assert_eq!(call(&client, stmt, &[&send(&query, mixed)]).await, v);
    let wrong =
        json!({"type":"reference","object":object,"hex":"00112233-4455-6677-8899-aabbccddeeff"});
    let error = call(&client, stmt, &[&send(&query, params(json!([a, wrong])))]).await;
    assert_eq!(error["reason"], "invalid_reference_format");
    assert_eq!(error["parameter"], "Kinds");
    assert!(!error.to_string().contains("00112233"));
    assert!(!v.to_string().contains(&"11".repeat(16)));
    let compare = call(
        &client,
        COMPARE,
        &[&query, &query, &json!({"parameters":valid}).to_string()],
    )
    .await;
    assert_eq!(compare["columns_match"], true, "{compare}");
    assert_eq!(
        call(&client, stmt, &[&send("SELECT &Kinds AS X", valid)]).await["error"],
        "compilation"
    );
    let mut other = b.clone();
    other["object"] = "Перечисление.Другое".into();
    for items in [
        json!([]),
        json!([a, other]),
        json!([a,{"type":"boolean","value":false}]),
        json!([{"type":"date","year":2024,"month":2,"day":30}]),
        json!(vec![a.clone(); 101]),
        json!([{"type":"list","items":[]}]),
        json!([{"type":"null"}]),
    ] {
        let error = call(&client, stmt, &[&send(&query, params(items))]).await;
        assert!(
            matches!(
                error["error"].as_str(),
                Some("invalid_parameter" | "invalid_input")
            ),
            "{error}"
        );
    }
    assert!(harness.statements().is_empty());
}
