//! Exercise EXPLAIN through the actual PostgreSQL client codec.
use super::*;

/// Check simple protocol shape and distinguish planning from an ordinary read.
#[tokio::test]
async fn simple_plan_does_not_run_the_read() {
    let harness = Harness::new(Options::default());
    let client = connect(&harness).await;
    let messages = client
        .simple_query(&format!("// план\neXpLaIn {SELECT}"))
        .await
        .unwrap();
    let mut lines = Vec::new();
    for message in &messages {
        if let SimpleQueryMessage::Row(row) = message {
            assert_eq!(row.columns()[0].name(), "QUERY PLAN");
            lines.push(row.get(0).unwrap());
        }
    }
    assert!(lines.iter().any(|line| line.contains("rows unknown")));
    {
        let j = harness.journal.lock().unwrap();
        assert_eq!(j.statistics, 1);
        assert!(j.plans.is_empty() && j.statements.is_empty());
    }
    client.simple_query(SELECT).await.unwrap();
    assert_eq!(harness.journal.lock().unwrap().statements.len(), 1);
}

/// Read binary text rows across a suspension and request each native plan only once.
#[tokio::test]
async fn bound_native_portal_is_lazy_and_resumable() {
    for (dialect, doc, expected) in [
        (
            DatabaseDialect::Postgres,
            r#"[{"Plan":{"Node Type":"Result","Plan Rows":1,"Filter":"private predicate"}}]"#,
            "Result",
        ),
        (
            DatabaseDialect::MsSql {
                backend: open_sdbl::query::MsSqlBackend::default(),
            },
            r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan"><BatchSequence><Batch><Statements><StmtSimple><QueryPlan><RelOp PhysicalOp="Constant Scan" EstimateRows="1"/></QueryPlan></StmtSimple></Statements></Batch></BatchSequence></ShowPlanXML>"#,
            "Constant Scan",
        ),
    ] {
        let harness = Harness::new(Options {
            dialect,
            ..Options::default()
        });
        harness.journal.lock().unwrap().native = Some(doc.into());
        let mut client = connect(&harness).await;
        let tx = client.transaction().await.unwrap();
        let stmt = tx
            .prepare_typed(
                &format!("EXPLAIN (db_plan) {SELECT} ГДЕ Количество >= &Порог"),
                &[Type::INT4],
            )
            .await
            .unwrap();
        assert_eq!(stmt.columns()[0].name(), "QUERY PLAN");
        assert_eq!(stmt.columns()[0].type_(), &Type::TEXT);
        let portal = tx.bind(&stmt, &[&321i32]).await.unwrap();
        assert_eq!(harness.journal.lock().unwrap().statistics, 0);
        let mut rows = tx.query_portal(&portal, 1).await.unwrap();
        assert_eq!(rows.len(), 1);
        rows.extend(tx.query_portal(&portal, 0).await.unwrap());
        let output = rows
            .iter()
            .map(|r| r.get::<_, String>(0))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(output.contains(expected), "{output}");
        assert!(output.contains("Количество >= ?"), "{output}");
        assert!(!output.contains("private") && !output.contains("321"));
        tx.commit().await.unwrap();
        let j = harness.journal.lock().unwrap();
        assert_eq!(j.statistics, 1);
        assert_eq!(j.plans.len(), 1);
        assert!(j.plans[0].contains("321"));
        assert!(j.statements.is_empty());
    }
}

/// Reject runtime options, sanitize provider failures and discard temporary definitions.
#[tokio::test]
async fn options_and_fallback_are_safe() {
    let harness = Harness::new(Options::default());
    let client = connect(&harness).await;
    for option in ["ANALYZE", "(ANALYZE)", "(VERBOSE)", "(DB_PLAN) ANALYZE"] {
        let err = client
            .simple_query(&format!("EXPLAIN {option} {SELECT}"))
            .await
            .unwrap_err();
        assert_eq!(err.code(), Some(&SqlState::FEATURE_NOT_SUPPORTED));
    }
    client
        .simple_query("EXPLAIN (DB_PLAN) ВЫБРАТЬ 1 КАК А ПОМЕСТИТЬ ВТ")
        .await
        .unwrap();
    assert!(client.simple_query("ВЫБРАТЬ А ИЗ ВТ").await.is_err());
    {
        let journal = harness.journal.lock().unwrap();
        assert_eq!(journal.plans.len(), 1);
        assert!(journal.plans[0].contains("COUNT(*)"));
        assert!(journal.statements.is_empty());
    }
    // Dropping an existing definition has no generated read and must leave it available.
    client
        .simple_query("ВЫБРАТЬ 1 КАК А ПОМЕСТИТЬ ВТ")
        .await
        .unwrap();
    client
        .simple_query("EXPLAIN (DB_PLAN) УНИЧТОЖИТЬ ВТ")
        .await
        .unwrap();
    assert_eq!(harness.journal.lock().unwrap().statistics, 1);
    client.simple_query("УНИЧТОЖИТЬ ВТ").await.unwrap();
    let rows = client
        .query("EXPLAIN (DB_PLAN) SELECT 1", &[])
        .await
        .unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, String>(0))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        output.contains("Constant") && output.contains("unavailable"),
        "{output}"
    );
    assert!(!output.contains("private"));
}

/// Check both object denial and a role with a row predicate.
#[tokio::test]
async fn authorization_precedes_evidence() {
    let harness = Harness::new(Options {
        read: false,
        ..Options::default()
    });
    let client = connect(&harness).await;
    let query = format!("EXPLAIN (DB_PLAN) {SELECT} ГДЕ Количество >= 123");
    let err = client.query(&query, &[]).await.unwrap_err();
    assert_eq!(err.code(), Some(&SqlState::INSUFFICIENT_PRIVILEGE));
    assert_eq!(harness.journal.lock().unwrap().statistics, 0);
    let harness = Harness::new(Options {
        access: Some(fixture::restricted_store(
            &fixture::snapshot(),
            "ГДЕ Категория = \"Разрешено\"",
        )),
        ..Options::default()
    });
    let client = connect(&harness).await;
    let rows = client.query(&query, &[]).await.unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, String>(0))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(output.contains("withheld") && !output.contains("Разрешено"));
    assert!(!output.contains("Condition "));
    let rows = client
        .query(
            &format!("EXPLAIN (SQL, COLLECT_STATS, DB_PLAN) {SELECT}"),
            &[],
        )
        .await
        .unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, &str>(0))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        output.contains("SQL withheld")
            && !output.contains("SQL #")
            && !output.contains("Разрешено")
    );
    let j = harness.journal.lock().unwrap();
    assert!(j.plans.is_empty() && j.statistics == 0);
}

/// Reject suspended plans exceeding the connection's row allowance.
#[tokio::test]
async fn held_lines_obey_portal_budget() {
    let harness = Harness::new(Options {
        portal_buffer_rows: 1,
        ..Options::default()
    });
    let mut client = connect(&harness).await;
    let tx = client.transaction().await.unwrap();
    let portal = tx
        .bind(&format!("EXPLAIN (DB_PLAN) {SELECT}"), &[])
        .await
        .unwrap();
    let error = tx.query_portal(&portal, 1).await.unwrap_err();
    assert_eq!(error.code(), Some(&SqlState::PROGRAM_LIMIT_EXCEEDED));
}

/// Cancel during statistics acquisition before any native request is made.
#[tokio::test]
async fn cancel_during_statistics() {
    let harness = Harness::new(Options {
        delay: Some(Duration::from_secs(30)),
        ..Options::default()
    });
    let client = connect(&harness).await;
    let token = client.cancel_token();
    let running = tokio::spawn(async move {
        client
            .simple_query(&format!("EXPLAIN (DB_PLAN) {SELECT}"))
            .await
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while harness.journal.lock().unwrap().statistics == 0 {
            tokio::task::yield_now().await;
        }
        token
            .cancel_query_raw(harness.connect(), NoTls)
            .await
            .unwrap();
        let error = running.await.unwrap().unwrap_err();
        assert_eq!(error.code(), Some(&SqlState::QUERY_CANCELED));
    })
    .await
    .unwrap();
    assert!(harness.journal.lock().unwrap().plans.is_empty());
}

/// Assert the exact completion tag, which tokio-postgres normally reduces to a count.
#[tokio::test]
async fn command_tag_and_offline_fallback() {
    use crate::tests::protocol::{logged_in, tags};
    let harness = Harness::new(Options::default());
    let mut raw = logged_in(&harness).await;
    assert_eq!(tags(&raw.query("EXPLAIN SELECT 1").await), ["EXPLAIN"]);
    let client = connect(&harness).await;
    harness.journal.lock().unwrap().fail_open_once = true;
    let rows = client
        .query(&format!("EXPLAIN (DB_PLAN, SQL) {SELECT}"), &[])
        .await
        .unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, String>(0))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        output.contains("ЗамерОстатков") && output.contains("unavailable"),
        "{output}"
    );
    assert!(output.contains("SQL #1") && !output.contains("fixture"));
    client.simple_query(SELECT).await.unwrap();
}

#[tokio::test]
async fn native_plan_maps_columns_without_returning_values() {
    let harness = Harness::new(Options::default());
    harness.journal.lock().unwrap().native = Some(r#"[{"Plan":{
        "Node Type":"Aggregate","Strategy":"Hashed","Plan Width":24,
        "Startup Cost":10.25,"Total Cost":12.5,"Workers Planned":2,
        "Group Key":["r._fld2","date_trunc('private', r._period)"],
        "Plans":[{"Node Type":"Hash Join","Join Type":"Left","Hash Cond":"(r._fld2 = x.secret)",
          "Plans":[{"Node Type":"Index Scan","Schema":"public","Relation Name":"_accumrg1","Alias":"r",
          "Index Cond":"(r._fld2 = 'private')","Filter":"(r._fld3 > 987654)"}]}]
    }}]"#.into());
    let client = connect(&harness).await;
    let rows = client.query("EXPLAIN (DB_PLAN) ВЫБРАТЬ r.Категория, r.Количество ИЗ РегистрНакопления.ЗамерОстатков КАК r", &[]).await.unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, String>(0))
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "Strategy: Hashed",
        "Startup Cost: 10.25",
        "Total Cost: 12.50",
        "Plan Width: 24 B",
        "Workers Planned: 2",
        "Join Type: Left",
        "1C #1 РегистрНакопления.ЗамерОстатков AS r",
        "Index Cond (fields): r.",
        "Filter (fields): r.",
        "Group Key: r.",
        ", expression",
        "Hash Cond (fields): r.",
    ] {
        assert!(output.contains(expected), "{expected} in {output}");
    }
    for hidden in ["private", "987654", "secret", "date_trunc"] {
        assert!(!output.contains(hidden), "{output}");
    }
}

#[tokio::test]
async fn explicit_options_are_independent_and_use_bound_sql() {
    let harness = Harness::new(Options::default());
    let client = connect(&harness).await;
    let messages = client
        .simple_query(&format!("EXPLAIN (sQl) {SELECT}"))
        .await
        .unwrap();
    let text = messages
        .iter()
        .filter_map(|m| match m {
            SimpleQueryMessage::Row(row) => row.get(0),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("SQL #1\nSELECT") && text.contains("_accumrg1"),
        "{text}"
    );
    assert!(!text.contains("Database plan") && !text.contains("maintenance"));

    let rows = client
        .query(&format!("EXPLAIN (COLLECT_STATS) {SELECT}"), &[])
        .await
        .unwrap();
    assert!(
        rows.iter()
            .any(|r| r.get::<_, &str>(0).contains("Statistics maintenance"))
    );
    assert!(!rows.iter().any(|r| r.get::<_, &str>(0).contains("SQL #")));
    {
        let journal = harness.journal.lock().unwrap();
        assert_eq!(journal.collections, 1);
        assert!(journal.plans.is_empty());
    }
    let stmt = client.prepare_typed(
        &format!("EXPLAIN (SQL, // options\n collect_stats, DB_PLAN) {SELECT} ГДЕ Количество >= &Порог"),
        &[Type::INT4],
    ).await.unwrap();
    assert_eq!(harness.journal.lock().unwrap().collections, 1);
    let rows = client.query(&stmt, &[&456i32]).await.unwrap();
    let text = rows
        .iter()
        .map(|r| r.get::<_, &str>(0))
        .collect::<Vec<_>>()
        .join("\n");
    let j = harness.journal.lock().unwrap();
    assert_eq!(j.collections, 2);
    assert_eq!(j.plans.len(), 1);
    assert!(text.contains(&j.plans[0]) && text.contains("456"), "{text}");
    assert!(text.contains("Database plan unavailable") && !text.contains("private failure"));
    assert!(j.statements.is_empty());
}

#[tokio::test]
async fn collection_respects_admin_and_read_only_transactions() {
    let harness = Harness::new(Options {
        access: Some(fixture::store_with(&fixture::snapshot(), true, |user| {
            user.administrative = false
        })),
        ..Options::default()
    });
    let client = connect(&harness).await;
    let query = format!("EXPLAIN (DB_PLAN, COLLECT_STATS, SQL) {SELECT}");
    let err = client.simple_query(&query).await.unwrap_err();
    assert_eq!(err.code(), Some(&SqlState::INSUFFICIENT_PRIVILEGE));
    assert_eq!(harness.journal.lock().unwrap().statistics, 0);

    let harness = Harness::new(Options::default());
    let mut client = connect(&harness).await;
    let tx = client.transaction().await.unwrap();
    let err = tx.query(&query, &[]).await.unwrap_err();
    assert_eq!(err.code().unwrap().code(), "25001");
    tx.rollback().await.unwrap();
    let j = harness.journal.lock().unwrap();
    assert_eq!(j.statistics, 0);
    assert!(j.plans.is_empty());
}

#[tokio::test]
async fn duplicate_and_malformed_options_do_not_acquire_statistics() {
    let harness = Harness::new(Options::default());
    let client = connect(&harness).await;
    for options in [
        "()",
        "(SQL, sql)",
        "(collect_stats,)",
        "(SQL DB_PLAN)",
        "(,SQL)",
        "(DB_PLAN, DB_PLAN)",
        "(COLLECT_STATS, collect_stats)",
    ] {
        let err = client
            .simple_query(&format!("EXPLAIN {options} {SELECT}"))
            .await
            .unwrap_err();
        assert_eq!(err.code(), Some(&SqlState::SYNTAX_ERROR), "{options}");
    }
    assert_eq!(harness.journal.lock().unwrap().statistics, 0);
}

#[tokio::test]
async fn having_disjunction_keeps_aggregate_fields_and_hides_values() {
    let harness = Harness::new(Options::default());
    let client = connect(&harness).await;
    let query = r#"EXPLAIN ВЫБРАТЬ Обороты.Категория, СУММА(Обороты.СуммаРегл) КАК Итог
        ИЗ (ВЫБРАТЬ Категория, Количество КАК СуммаРегл, Количество КАК СуммаУпр
            ИЗ РегистрНакопления.ЗамерОстатков) КАК Обороты
        ВНУТРЕННЕЕ СОЕДИНЕНИЕ (ВЫБРАТЬ Категория, Количество КАК Коэффициент
            ИЗ РегистрНакопления.ЗамерОстатков) КАК СтатьиБюджета
        ПО Обороты.Категория = СтатьиБюджета.Категория
        ГДЕ Обороты.СуммаРегл МЕЖДУ 4321 И 7654
        СГРУППИРОВАТЬ ПО Обороты.Категория
        ИМЕЮЩИЕ СУММА(ЕСТЬNULL(Обороты.СуммаРегл, 1234) * СтатьиБюджета.Коэффициент) <> 9876
          ИЛИ СУММА(ЕСТЬNULL(Обороты.СуммаУпр, 5678) * СтатьиБюджета.Коэффициент) <> &Порог"#;
    let rows = client
        .query_typed(query, &[(&9999i32, Type::INT4)])
        .await
        .unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, &str>(0))
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "Condition Обороты.СуммаРегл МЕЖДУ ? И ? (unsupported predicate)",
        "Condition СУММА(ЕСТЬNULL(Обороты.СуммаРегл, ?) * СтатьиБюджета.Коэффициент) <> ? (unsupported predicate)",
        "OR СУММА(ЕСТЬNULL(Обороты.СуммаУпр, ?) * СтатьиБюджета.Коэффициент) <> ? (unsupported predicate)",
        "rows unknown (filter estimate unavailable)",
    ] {
        assert!(output.contains(expected), "{output}");
    }
    for secret in ["4321", "7654", "1234", "9876", "5678", "&Порог", "9999"] {
        assert!(!output.contains(secret), "{output}");
    }
}

#[tokio::test]
async fn having_estimates_weighted_sums_from_a_distinct_projection() {
    use open_sdbl_plan::{ColumnFacts, TableFacts, ValueOrder};
    let harness = Harness::new(Options::default());
    let client = connect(&harness).await;
    let query = r#"EXPLAIN ВЫБРАТЬ Обороты.Категория, СУММА(Обороты.Количество) КАК Итог
        ИЗ РегистрНакопления.ЗамерОстатков КАК Обороты
        ВНУТРЕННЕЕ СОЕДИНЕНИЕ (ВЫБРАТЬ РАЗЛИЧНЫЕ Категория, Количество КАК Коэффициент
            ИЗ РегистрНакопления.ЗамерОстатков) КАК СтатьиБюджета
        ПО Обороты.Категория = СтатьиБюджета.Категория
        СГРУППИРОВАТЬ ПО Обороты.Категория
        ИМЕЮЩИЕ СУММА(ЕСТЬNULL(Обороты.Количество, 0) * СтатьиБюджета.Коэффициент) <> 0
          ИЛИ СУММА(ЕСТЬNULL(Обороты.Количество, 0) * СтатьиБюджета.Коэффициент) <> &Порог"#;
    let facts = || TableFacts {
        rows: Some(100.),
        columns: [
            (
                "_fld2".into(),
                ColumnFacts {
                    distinct: Some(50.),
                    ..Default::default()
                },
            ),
            (
                "_fld3".into(),
                ColumnFacts {
                    ordering: Some(ValueOrder::Number),
                    null_fraction: Some(0.),
                    distinct: Some(2.),
                    frequent: vec![("0".into(), 0.5)],
                    ..Default::default()
                },
            ),
        ]
        .into(),
        ..Default::default()
    };
    harness
        .journal
        .lock()
        .unwrap()
        .next_catalog
        .insert("_accumrg1".into(), facts());
    let rows = client
        .query_typed(query, &[(&0i32, Type::INT4)])
        .await
        .unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, &str>(0))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        output
            .matches("row nonzero 25.0000%, unknown group size")
            .count(),
        2,
        "{output}"
    );
    assert!(!output.contains("&Порог") && !output.contains("unsupported predicate"));
    assert!(
        output.contains("HAVING selectivity >= 25.0000%"),
        "{output}"
    );
    harness
        .journal
        .lock()
        .unwrap()
        .next_catalog
        .insert("_accumrg1".into(), facts());
    let rows=client.query("EXPLAIN SELECT Категория, SUM(Количество) AS total FROM РегистрНакопления.ЗамерОстатков GROUP BY Категория HAVING SUM(Количество) <> 0",&[]).await.unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, &str>(0))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        output.contains("HAVING selectivity 75.0000%") && output.contains("~37.5 rows"),
        "{output}"
    );
    assert!(harness.journal.lock().unwrap().statements.is_empty());
}

#[tokio::test]
async fn having_count_and_average_recognize_zero_only() {
    let harness = Harness::new(Options::default());
    let client = connect(&harness).await;
    for (condition, status) in [
        ("0 < COUNT(*)", "HAVING selectivity 100.0000%"),
        ("COUNT(*) = 0", "HAVING selectivity 0.0000%"),
        ("0.00 = AVG(Количество)", "insufficient numeric statistics"),
        ("SUM(Количество) <> 42", "unsupported predicate"),
        ("COUNT(DISTINCT Количество) <> 0", "unsupported predicate"),
    ] {
        let sql = format!(
            "EXPLAIN SELECT Категория, COUNT(*) AS n FROM РегистрНакопления.ЗамерОстатков GROUP BY Категория HAVING {condition}"
        );
        let rows = client.query(&sql, &[]).await.unwrap();
        let output = rows
            .iter()
            .map(|r| r.get::<_, &str>(0))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(output.contains(status), "{condition}: {output}");
    }
}

#[tokio::test]
async fn register_period_index_is_a_candidate_alongside_activity() {
    use open_sdbl_plan::{ColumnFacts, IndexFacts, TableFacts};
    let harness = Harness::new(Options {
        unrestricted_access: true,
        ..Default::default()
    });
    let client = connect(&harness).await;
    harness.journal.lock().unwrap().next_catalog.insert(
        "_accumrg1".into(),
        TableFacts {
            columns: ["_period", "_active", "_fld2", "_fld3"]
                .into_iter()
                .map(|name| {
                    (
                        name.into(),
                        ColumnFacts {
                            key_bytes: Some(8),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            indexes_known: true,
            indexes: vec![IndexFacts {
                name: "period_idx".into(),
                keys: vec!["_period".into()],
                included: vec!["_active".into()],
                usable: true,
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    let rows = client
        .query(
            r#"EXPLAIN ВЫБРАТЬ Обороты.Количество ИЗ РегистрНакопления.ЗамерОстатков КАК Обороты
        ГДЕ Обороты.Период МЕЖДУ "20260101" И "20260131" И Обороты.Активность"#,
            &[],
        )
        .await
        .unwrap();
    let output = rows
        .iter()
        .map(|r| r.get::<_, &str>(0))
        .collect::<Vec<_>>()
        .join("\n");
    let candidate = output
        .lines()
        .find(|line| line.contains("Candidate index period_idx"))
        .unwrap_or_else(|| panic!("{output}"));
    assert!(
        candidate.contains("Период (range)") && candidate.contains("Количество (_fld3)"),
        "{output}"
    );
    assert!(!candidate.contains("_active") && !output.contains("202601"));
    assert!(
        output.contains("Обороты.Период МЕЖДУ ? И ? (index range, selectivity unavailable)"),
        "{output}"
    );
    let journal = harness.journal.lock().unwrap();
    assert!(journal.plans.is_empty() && journal.statements.is_empty());
}

#[tokio::test]
async fn compare_period_and_projected_join_keys() {
    use open_sdbl_plan::{ColumnFacts, IndexFacts, TableFacts, ValueOrder};
    let harness = Harness::new(Options {
        unrestricted_access: true,
        ..Default::default()
    });
    let client = connect(&harness).await;
    for (joint, pairs, participating) in [(200., 2000, 300), (50., 500, 150), (1., 10, 3)] {
        harness.journal.lock().unwrap().next_catalog.insert(
            "_accumrg1".into(),
            TableFacts {
                rows: Some(1000.),
                postgres: Some(open_sdbl_plan::PostgresCosts {
                    pages: 100.,
                    index_pages: [("amount_idx".into(), 12.), ("period_idx".into(), 10.)].into(),
                    correlation: [("_period".into(), 0.99)].into(),
                    cache_pages: 80.,
                    seq_page: 1.,
                    random_page: 4.,
                    cpu_tuple: 0.01,
                    cpu_index_tuple: 0.005,
                    cpu_operator: 0.0025,
                    ..Default::default()
                }),
                columns: [
                    (
                        "_period".into(),
                        ColumnFacts {
                            ordering: Some(ValueOrder::Date),
                            distinct: Some(365.),
                            histogram: vec![("2026-01-01".into(), 0.), ("2026-04-11".into(), 1.)],
                            ..Default::default()
                        },
                    ),
                    (
                        "_fld3".into(),
                        ColumnFacts {
                            ordering: Some(ValueOrder::Number),
                            distinct: Some(100.),
                            ..Default::default()
                        },
                    ),
                    (
                        "_active".into(),
                        ColumnFacts {
                            ordering: Some(ValueOrder::Boolean),
                            distinct: Some(2.),
                            ..Default::default()
                        },
                    ),
                ]
                .into(),
                joint_distinct: [(vec!["_fld3".into(), "_period".into()], joint)].into(),
                indexes: [("amount_idx", "_fld3"), ("period_idx", "_period")]
                    .map(|(name, key)| IndexFacts {
                        name: name.into(),
                        keys: if name == "amount_idx" {
                            vec![key.into(), "_period".into()]
                        } else {
                            vec![key.into()]
                        },
                        usable: true,
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            },
        );
        harness.journal.lock().unwrap().native=Some(r#"[{"Plan":{"Node Type":"Hash Join","Join Type":"Left","Plans":[
          {"Node Type":"Hash Join","Join Type":"Inner","Plans":[
            {"Node Type":"Index Scan","Schema":"public","Relation Name":"_accumrg1","Alias":"r","Index Name":"period_idx","Index Cond":"(r._period >= 'private')"},
            {"Node Type":"Hash","Plans":[{"Node Type":"Subquery Scan","Alias":"d"}]}]},
          {"Node Type":"Seq Scan","Relation Name":"lookup"}]}}]"#.into());
        let rows=client.query(r#"EXPLAIN (DB_PLAN) SELECT КОНЕЦПЕРИОДА(r.Период, МЕСЯЦ) AS m, r.Количество, COUNT(*) AS n FROM РегистрНакопления.ЗамерОстатков AS r
        INNER JOIN (SELECT DISTINCT t.Количество AS keyname, t.Период AS coef FROM РегистрНакопления.ЗамерОстатков AS t WHERE t.Активность) AS d ON d.keyname=r.Количество
        WHERE r.Период BETWEEN "20260101" AND "20260131"
        GROUP BY КОНЕЦПЕРИОДА(r.Период, МЕСЯЦ), r.Количество HAVING COUNT(*) > 0"#,&[]).await.unwrap();
        let output = rows
            .iter()
            .map(|r| r.get::<_, &str>(0))
            .collect::<Vec<_>>()
            .join("\n");
        for expected in [
            format!("~{joint} rows (joint distinct count)"),
            format!("~{pairs} rows (subquery join"),
            format!("matching rows ~{participating}"),
            "matching rows ~300".into(),
            "selectivity 30.000000%".into(),
            "Join pair selectivity 1.00000000%".into(),
            if joint == 1. {
                "Modeled access #1 Preferred index amount_idx | Parameterized Index Scan".into()
            } else {
                "Modeled access #1 Preferred index period_idx | Independent Index Scan + Hash Join"
                    .into()
            },
            "correlation unknown, assuming 0".into(),
            "Seq Scan + Hash Join".into(),
            "index amount_idx | Parameterized Index Scan + Nested Loop".into(),
            format!("scans ~{joint} | correlation unknown"),
            format!("~{} rows (month bounds", joint.min(100.)),
            "HAVING selectivity 100.0000%".into(),
        ] {
            assert!(output.contains(&expected), "{expected}\n{output}");
        }
        let verdict = if joint == 1. { "DIFFERENT" } else { "MATCH" };
        assert!(
            output.contains(&format!("Optimizer comparison #1 | Access path {verdict}"))
                && output.contains(&format!("Join strategy {verdict}")),
            "{output}"
        );
        assert!(
            output.contains("cost ratio")
                && output.contains("reason:")
                && !output.contains("Candidate index"),
            "{output}"
        );
        if joint == 50. {
            assert!(
                output.find("Preferred index period_idx").unwrap()
                    < output.find("Alternative index amount_idx").unwrap()
            );
            assert!(output.contains("more index probes"));
        }
        assert_eq!(output.matches("Modeled access #").count(), 3);
        assert_eq!(output.matches("matching rows").count(), 2);
        assert!(!output.contains("202601") && !output.contains("private"));
    }
}
