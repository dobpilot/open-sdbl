use super::*;
use crate::params::ParameterStore;
use crate::repl::presentation::presentation_plans;
use open_sdbl::query::{CompileOptions, PostgresBackend, QueryCompiler, TempTablesManager};
use open_sdbl_plan::{Catalog, ColumnFacts, TableFacts, ValueOrder};
use std::collections::HashMap;
use std::path::Path;

#[test]
fn unf_reference_presentation_shows_base_and_session_area_estimates() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/unf");
    let snapshot = crate::separator_test_support::demo_resolved_at(&path).snapshot;
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    let query = compiler
        .prepare("выбрать представлениессылки(ссылка) из справочник.номенклатура;")
        .unwrap();
    let plans = presentation_plans(&mut HashMap::new(), &snapshot, query.presentation_request());
    let session = ParameterStore::new().session_parameters_for_snapshot(&snapshot);
    let (sql, graph) = query
        .explain_batch(
            &snapshot,
            &CompileOptions::new()
                .presentations(&plans)
                .session(&session),
            &TempTablesManager::new(),
        )
        .unwrap();
    let StageOperation::SeparationFilter(StagePredicate::Compare(
        field,
        _,
        StageOperand::Value {
            value: Some(value), ..
        },
    )) = &graph.stages[1].operation
    else {
        panic!("expected session separator in {:?}", graph.stages)
    };
    assert_eq!(field.name, "ОбластьДанныхОсновныеДанные");
    assert_eq!(value, "0");
    let column = &field.columns[0];
    assert!(sql.unwrap().sql.contains(&format!("\"{column}\" = 0")));
    let mut catalog = Catalog::from([(
        "_reference76".into(),
        TableFacts {
            rows: Some(10_000.),
            ..Default::default()
        },
    )]);
    let show = |catalog: &Catalog| {
        let mut out = vec![];
        render(
            &graph,
            &analyze(&graph, catalog),
            &BTreeMap::new(),
            &mut out,
        )
        .unwrap();
        String::from_utf8(out).unwrap()
    };
    let text = show(&catalog);
    assert!(
        text.contains("[_reference76]  ~10000 rows (table statistics)"),
        "{text}"
    );
    assert!(text.contains("Project  rows unknown"), "{text}");
    catalog.get_mut("_reference76").unwrap().columns.insert(
        column.clone(),
        ColumnFacts {
            frequent: vec![("0".into(), 0.25)],
            ordering: Some(ValueOrder::Number),
            ..Default::default()
        },
    );
    let text = show(&catalog);
    assert!(
        text.contains(
            "Session data-separation filter ОбластьДанныхОсновныеДанные = session value  ~2500 rows"
        ),
        "{text}"
    );
    assert!(text.contains("Project  ~2500 rows"), "{text}");
    catalog.get_mut("_reference76").unwrap().rows = Some(0.);
    assert!(show(&catalog).contains("Project  ~0 rows"));
    catalog.get_mut("_reference76").unwrap().rows = None;
    let text = show(&catalog);
    assert!(
        text.contains("[_reference76]  rows unknown") && text.contains("Project  rows unknown"),
        "{text}"
    );
}

#[test]
fn unf_code_filter_uses_column_statistics_after_session_separation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/unf");
    let snapshot = crate::separator_test_support::demo_resolved_at(&path).snapshot;
    let query = QueryCompiler::new(&snapshot, PostgresBackend)
        .prepare(r#"выбрать представлениессылки(ссылка) из Справочник.Номенклатура Где Код = "99999912";"#).unwrap();
    let plans = presentation_plans(&mut HashMap::new(), &snapshot, query.presentation_request());
    let session = ParameterStore::new().session_parameters_for_snapshot(&snapshot);
    let (_, graph) = query
        .explain_batch(
            &snapshot,
            &CompileOptions::new()
                .presentations(&plans)
                .session(&session),
            &TempTablesManager::new(),
        )
        .unwrap();
    let t = TableFacts {
        rows: Some(478.),
        columns: [
            (
                "_fld405".into(),
                ColumnFacts {
                    frequent: vec![("0".into(), 1.)],
                    ..Default::default()
                },
            ),
            (
                "_code".into(),
                ColumnFacts {
                    distinct: Some(478.),
                    ..Default::default()
                },
            ),
        ]
        .into(),
        ..Default::default()
    };
    let mut catalog = Catalog::from([("_reference76".into(), t)]);
    let a = analyze(&graph, &catalog);
    assert_eq!(
        a.estimates.iter().map(|e| rows(e.rows)).collect::<Vec<_>>(),
        ["~478 rows", "~478 rows", "~1 rows", "~1 rows"]
    );
    catalog
        .get_mut("_reference76")
        .unwrap()
        .columns
        .get_mut("_fld405")
        .unwrap()
        .frequent[0]
        .1 = 0.5;
    let a = analyze(&graph, &catalog);
    assert_eq!(a.estimates[1].rows, Some(239.));
    assert_eq!(rows(a.estimates[2].rows), "~0.5 rows");
    assert_eq!(rows(a.estimates[3].rows), "~0.5 rows");
}

#[test]
fn unf_self_join_uses_the_session_key_of_each_occurrence() {
    // Compile an ordinary SDBL self-join with the session separator active on both reads.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/unf");
    let snapshot = crate::separator_test_support::demo_resolved_at(&path).snapshot;
    let query = QueryCompiler::new(&snapshot, PostgresBackend)
        .prepare(
            "ВЫБРАТЬ А.Ссылка ИЗ Справочник.Номенклатура КАК А
            ВНУТРЕННЕЕ СОЕДИНЕНИЕ Справочник.Номенклатура КАК Б
            ПО А.ОбластьДанныхОсновныеДанные = Б.ОбластьДанныхОсновныеДанные",
        )
        .unwrap();
    let session = ParameterStore::new().session_parameters_for_snapshot(&snapshot);
    let (_, graph) = query
        .explain_batch(
            &snapshot,
            &CompileOptions::new().session(&session),
            &TempTablesManager::new(),
        )
        .unwrap();

    // Four rows in each occurrence carry the session value, producing sixteen pairs.
    let catalog = Catalog::from([(
        "_reference76".into(),
        TableFacts {
            rows: Some(16.),
            columns: [(
                "_fld405".into(),
                ColumnFacts {
                    ordering: Some(ValueOrder::Number),
                    frequent: vec![("0".into(), 0.25)],
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        },
    )]);
    let mut out = vec![];
    render(
        &graph,
        &analyze(&graph, &catalog),
        &BTreeMap::new(),
        &mut out,
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("~16 rows (fixed numeric join key)"), "{text}");
}

#[test]
fn formats_structured_key_advice_using_the_logical_field_names() {
    use open_sdbl_plan::{IndexFinding, KeyColumn, KeyKind};

    // The physical column names differ from the labels shown in the console.
    let finding = IndexFinding::Suggested {
        source: "РегистрНакопления.Продажи".into(),
        table: "_accumrg42".into(),
        keys: vec![
            KeyColumn {
                field: "Склад".into(),
                column: "_fld5".into(),
                kind: KeyKind::Equality,
            },
            KeyColumn {
                field: "Период".into(),
                column: "_period".into(),
                kind: KeyKind::Range,
            },
        ],
    };
    assert_eq!(
        finding_line(&finding),
        "Suggested key on РегистрНакопления.Продажи [_accumrg42]: (Склад, Период) — equality prefix, then range"
    );
}

#[test]
fn storage_access_renders_each_native_condition_with_its_own_mapping() {
    // Native conditions with the same role can refer to different 1C fields.
    let mut op = physical::Operator {
        operation: "Index Seek".into(),
        index: Some("ix_goods".into()),
        ..Default::default()
    };
    for column in ["_period", "_warehouse"] {
        op.predicates.push(physical::Predicate {
            role: "Seek keys".into(),
            expression: column.into(),
            columns: vec![],
        });
    }
    let predicates = op
        .predicates
        .iter()
        .zip(["Период", "Склад"])
        .map(|(predicate, field)| physical::MappedPredicate {
            predicate,
            fields: vec![field.into()],
        })
        .collect();
    let lines = access_lines(
        physical::AccessEvidence {
            operator: &op,
            predicates,
        },
        &Catalog::new(),
    );
    assert!(lines[0].contains("index ix_goods"));
    assert_eq!(
        &lines[1..],
        [
            "  Seek keys: _period  (1C): Период",
            "  Seek keys: _warehouse  (1C): Склад"
        ]
    );
}

/// Replay the chained lookups of demo line 147 against both renderers without a database.
#[test]
fn compound_reference_lookups_follow_both_rendered_equalities() {
    use open_sdbl::query::{Backend, MsSqlBackend};
    use open_sdbl_plan::EstimateBasis;

    // Use real metadata so that only the catalog statistics are synthetic.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/demo");
    let snapshot = crate::separator_test_support::demo_resolved_at(&path).snapshot;
    let session = ParameterStore::new().session_parameters_for_snapshot(&snapshot);
    let options = CompileOptions::new().session(&session);
    let text = "ВЫБРАТЬ Т.Ссылка, Н.КоличествоНастроек, Д.Картинка
        ИЗ Справочник.ШаблоныОзнакомления КАК Т
        ЛЕВОЕ СОЕДИНЕНИЕ РегистрСведений.КоличествоНастроекШаблоновПроцессов КАК Н
        ПО Н.ШаблонПроцесса = Т.Ссылка
        ЛЕВОЕ СОЕДИНЕНИЕ РегистрСведений.ДоступностьШаблоновПроцессов КАК Д
        ПО Т.Ссылка = Д.Шаблон";

    // Match the physical identifier and type guard, including reversed operand order.
    fn check(
        compiler: QueryCompiler<'_, impl Backend>,
        snapshot: &open_sdbl::metadata::MetadataSnapshot,
        text: &str,
        options: &CompileOptions<'_>,
    ) {
        let (compiled, graph) = compiler
            .prepare(text)
            .unwrap()
            .explain_batch(snapshot, options, &TempTablesManager::new())
            .unwrap();
        let compiled = compiled.unwrap();
        assert_eq!(compiled, compiler.compile_with(text, options).unwrap());
        let mut catalog = Catalog::new();
        let mut joins = vec![];
        for (i, stage) in graph.stages.iter().enumerate() {
            match &stage.operation {
                StageOperation::Source(source) => {
                    let mut table = TableFacts {
                        rows: Some(3.),
                        ..Default::default()
                    };
                    // Simulate one session area and a distinct identifier for every lookup row.
                    for name in &source.columns {
                        let mut column = ColumnFacts::default();
                        if name.to_ascii_lowercase().ends_with("_rrref") {
                            column.distinct = table.rows;
                            column.null_fraction = Some(0.);
                        } else {
                            column.frequent = vec![("0".into(), 1.)];
                        }
                        table.columns.insert(name.clone(), column);
                    }
                    catalog.insert(source.storage[0].clone(), table);
                }
                StageOperation::Join(
                    _,
                    Some(StagePredicate::ReferenceJoin {
                        identifier,
                        type_column,
                        compound,
                        fixed,
                    }),
                ) => {
                    assert!(
                        compiled.sql.contains(identifier) && compiled.sql.contains(type_column)
                    );
                    assert_eq!(fixed.name, "Ссылка");
                    assert_ne!(compound.occurrence, fixed.occurrence);
                    joins.push(i);
                }
                _ => {}
            }
        }
        // Both joins must preserve the estimate and label its statistical origin.
        assert_eq!(joins.len(), 2);
        let analysis = analyze(&graph, &catalog);
        for i in joins {
            assert_eq!(analysis.estimates[i].basis, EstimateBasis::ReferenceLookup);
            assert_eq!(analysis.estimates[i].rows, Some(3.));
        }
        let mut output = Vec::new();
        render(&graph, &analysis, &BTreeMap::new(), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("Н.ШаблонПроцесса = Т.Ссылка"));
        assert!(output.contains("Д.Шаблон = Т.Ссылка"));
        assert!(output.contains("distinct reference identifiers assumed"));
    }
    check(
        QueryCompiler::new(&snapshot, PostgresBackend),
        &snapshot,
        text,
        &options,
    );
    check(
        QueryCompiler::new(&snapshot, MsSqlBackend::new(2000).unwrap()),
        &snapshot,
        text,
        &options,
    );
}

/// Hand-check the rendered access, lookup and predicate labels from both native captures.
#[test]
fn native_capture_lines_preserve_predicate_and_coverage_roles() {
    let pg = physical::postgres(include_str!(
        "../../../open-sdbl-plan/tests/fixtures/index-only.json"
    ))
    .unwrap();
    let ms = physical::mssql(include_str!(
        "../../../open-sdbl-plan/tests/fixtures/rid-lookup.xml"
    ))
    .unwrap();
    let catalog = Catalog::new();
    let mut out = vec![];
    print_ops(&pg, &catalog, "", &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("Index Only Scan  ~8 rows"));
    assert!(text.contains("index ix_mark  index-only"));
    assert!(text.contains("Index Cond: (_reference53._marked = true)"));
    // The driving seek precedes its linked base lookup.
    let mut out = vec![];
    print_ops(&ms, &catalog, "", &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("└─ Nested Loops  ~8 rows"));
    assert!(lines[1].contains("├─ Index Seek  ~8 rows"));
    assert!(lines[1].contains("noncovering; base row lookup"));
    assert!(lines[1].contains("Seek keys:"));
    assert!(lines[2].contains("└─ RID Lookup  ~1 rows"));
    assert!(lines[2].contains("base row lookup"));
}

#[test]
fn generated_statement_text_is_local_opt_in_and_escaped() {
    let mut out = vec![];
    for mode in [Mode::Logical, Mode::Native] {
        print_sql(mode, "Main", "SELECT 'private'", &mut out).unwrap();
    }
    assert!(out.is_empty());
    print_sql(Mode::NativeWithSql, "Main", "SELECT\n1", &mut out).unwrap();
    print_sql(Mode::NativeWithSql, "Items", "SELECT 2", &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "Main SQL: SELECT\\n1\nItems SQL: SELECT 2\n"
    );
}
