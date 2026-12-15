//! Compiler provenance for the offline plan analyzer.
mod support;
use open_sdbl::query::{
    CompileOptions, PostgresBackend, QueryCompiler, TempTablesManager, analysis::*,
};

#[test]
fn self_join_has_distinct_occurrences_and_columns() {
    let snapshot = support::snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    let query = "SELECT L.Code AS A, R.Code AS B FROM Catalog.OpenSdblMetadataProbe AS L LEFT JOIN Catalog.OpenSdblMetadataProbe AS R ON L.Ссылка = R.Ссылка";
    let p = compiler.prepare(query).unwrap();
    let (sql, graph) = p
        .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
        .unwrap();
    assert_eq!(sql.unwrap(), compiler.compile(query).unwrap());
    let sources = graph
        .stages
        .iter()
        .filter_map(|s| {
            if let StageOperation::Source(src) = &s.operation {
                Some(src)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(sources.len(), 2);
    assert_ne!(sources[0].occurrence, sources[1].occurrence);
    assert_eq!(sources[0].object, sources[1].object);
    assert_eq!(sources[0].storage, ["_reference53"]);
    let StageOperation::Join(_, Some(StagePredicate::Compare(l, _, StageOperand::Field(r)))) =
        &graph.stages[2].operation
    else {
        panic!("missing resolved join")
    };
    assert_eq!(
        (l.occurrence, r.occurrence),
        (sources[0].occurrence, sources[1].occurrence)
    );
}
#[test]
fn virtual_table_keeps_arguments_and_generated_storage() {
    let snapshot = support::accumulation_register_snapshot();
    let p = QueryCompiler::new(&snapshot, PostgresBackend)
        .prepare("ВЫБРАТЬ О.Номенклатура КАК Н ИЗ РегистрНакопления.Остатки.Остатки(\"2026-09-01\") КАК О")
        .unwrap();
    let (_, graph) = p
        .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
        .unwrap();
    let StageOperation::Source(s) = &graph.stages[0].operation else {
        panic!("missing virtual source")
    };
    assert_eq!(s.name, "РегистрНакопления.Остатки.Остатки(\"2026-09-01\")");
    assert_eq!(s.storage, ["_accumrg53", "_accumrgt56"]);
    assert!(
        s.storage_aliases
            .contains(&("_accumrg53".into(), "__movement_base".into()))
    );
    assert!(!s.direct);
}
#[test]
fn explaining_a_batch_preserves_temporary_state_and_dependencies() {
    let snapshot = support::snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    let mut temp = TempTablesManager::new();
    compiler
        .compile_batch(
            "SELECT Code INTO Existing FROM Catalog.OpenSdblMetadataProbe",
            &CompileOptions::new(),
            &mut temp,
        )
        .unwrap();
    let original = temp.clone();
    let p = compiler
        .prepare_with(
            "SELECT Code INTO Local FROM Existing; SELECT Code FROM Local;",
            &temp,
        )
        .unwrap();
    let (_, graph) = p
        .explain_batch(&snapshot, &CompileOptions::new(), &temp)
        .unwrap();
    assert_eq!(original, temp);
    assert_eq!(graph.roots.len(), 2);
    assert!(graph.stages.iter().any(
        |s| matches!(&s.operation,StageOperation::Source(src) if src.name=="Local")
            && s.inputs == [graph.roots[0].1]
    ));
}

#[test]
fn nested_tabular_section_depends_on_selected_owners() {
    let snapshot = support::tabular_section_snapshot();
    let p = QueryCompiler::new(&snapshot, PostgresBackend)
        .prepare("ВЫБРАТЬ Д.Ссылка, Д.ГрафикНачислений ИЗ Документ.бит_ДополнительныеУсловияПоДоговору КАК Д;")
        .unwrap();
    let (compiled, graph) = p
        .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
        .unwrap();
    let compiled = compiled.unwrap();
    let [(label, root)] = graph.nested.as_slice() else {
        panic!("expected section graph");
    };
    assert_eq!(label, &compiled.nested[0].label);
    let node = &graph.stages[*root];
    assert!(matches!(node.operation, StageOperation::Section));
    assert!(node.inputs.contains(&graph.roots[0].1));
}

#[test]
fn bound_parameters_and_restrictions_use_the_execution_compiler() {
    use open_sdbl::query::{
        AccessRestriction, ParameterValue, QueryParameter, find_metadata_object,
    };
    let snapshot = support::snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    let query =
        "SELECT ALLOWED D.Code FROM Catalog.OpenSdblMetadataProbe AS D WHERE D.Code = &Code";
    let p = compiler.prepare(query).unwrap();
    let object = find_metadata_object(&snapshot, "Catalog.OpenSdblMetadataProbe").unwrap();
    let restrictions = [AccessRestriction::new(
        open_sdbl::metadata::ObjectId::from(&object.guid),
        "Код = Код",
    )];
    let params = [QueryParameter::new(
        "Code",
        ParameterValue::String("ABC".into()),
    )];
    let options = CompileOptions::new()
        .restrictions(&restrictions)
        .parameters(&params);
    let (compiled, graph) = p
        .explain_batch(&snapshot, &options, &TempTablesManager::new())
        .unwrap();
    assert_eq!(
        compiled.unwrap(),
        compiler.compile_with(query, &options).unwrap()
    );
    assert!(graph.stages.iter().any(|stage| matches!(&stage.operation,
        StageOperation::Filter(StagePredicate::Compare(f, _, StageOperand::Value {value:Some(v), ..})) if f.trimmed_text_equality && !f.direct_key && v=="ABC")));
}

#[test]
fn drop_only_has_no_sql_and_presentations_remain_runtime_work() {
    let snapshot = support::snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    let mut temp = TempTablesManager::new();
    compiler
        .compile_batch(
            "SELECT Code INTO Existing FROM Catalog.OpenSdblMetadataProbe",
            &CompileOptions::new(),
            &mut temp,
        )
        .unwrap();
    let p = compiler
        .prepare_with("УНИЧТОЖИТЬ Existing;", &temp)
        .unwrap();
    let (query, graph) = p
        .explain_batch(&snapshot, &CompileOptions::new(), &temp)
        .unwrap();
    assert!(query.is_none() && graph.roots.is_empty() && temp.contains("Existing"));
    let snapshot = support::universal_dereferenced_presentation_snapshot();
    let p = QueryCompiler::new(&snapshot, PostgresBackend).prepare("ВЫБРАТЬ ПРЕДСТАВЛЕНИЕССЫЛКИ(Д.ДоговорКонтрагента) КАК П ИЗ Документ.бит_ДополнительныеУсловияПоДоговору КАК Д").unwrap();
    let (query, graph) = p
        .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
        .unwrap();
    assert!(!query.unwrap().deferred_presentations.is_empty());
    assert_eq!(graph.roots.len(), 1);
}

#[test]
fn generated_separator_columns_are_required_for_coverage() {
    use open_sdbl::query::{ParameterValue, QueryParameter, SessionParameters};
    let snapshot = support::separators_snapshot();
    let mut session = SessionParameters::new();
    session.set(QueryParameter::new(
        "ИспользованиеРазделителя",
        ParameterValue::Boolean(true),
    ));
    session.set(QueryParameter::new(
        "ЗначениеРазделителя",
        ParameterValue::Number {
            unscaled: 7,
            scale: 0,
        },
    ));
    let p = QueryCompiler::new(&snapshot, PostgresBackend)
        .prepare("ВЫБРАТЬ Т.Ссылка ИЗ Справочник.Товары КАК Т ГДЕ Т.Артикул = \"x\"")
        .unwrap();
    let (_, graph) = p
        .explain_batch(
            &snapshot,
            &CompileOptions::new().session(&session),
            &TempTablesManager::new(),
        )
        .unwrap();
    let StageOperation::Source(s) = &graph.stages[0].operation else {
        unreachable!()
    };
    let StageOperation::SeparationFilter(StagePredicate::And(_, _)) = &graph.stages[1].operation
    else {
        panic!("expected both active session separators");
    };
    assert_eq!(graph.stages[1].inputs, [0]);
    for column in ["_fld56", "_fld57", "_idrref", "_fld54"] {
        assert!(s.columns.iter().any(|c| c == column), "{s:?}");
    }
}

/// UNF corpus line 18 stores zero rows but returns a single placement count.
#[test]
fn placement_count_is_only_the_final_result() {
    fn check<B: open_sdbl::query::Backend>(backend: B) {
        let snapshot = support::snapshot();
        let compiler = QueryCompiler::new(&snapshot, backend);
        let placement = "ВЫБРАТЬ ПЕРВЫЕ 0 1 КАК Н ПОМЕСТИТЬ ВТ";
        // Keep the zero limit below the scalar result in both dialects.
        let (sql, graph) = compiler
            .prepare(placement)
            .unwrap()
            .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
            .unwrap();
        assert!(sql.unwrap().sql.contains("COUNT(*)"));
        let root = &graph.stages[graph.roots[0].1];
        assert_eq!(root.operation, StageOperation::Aggregate(vec![]));
        assert_eq!(
            graph.stages[root.inputs[0]].operation,
            StageOperation::Limit(0)
        );
        // Reading the same definition in a later statement sees the empty relation.
        let batch = format!("{placement}; ВЫБРАТЬ ВТ.Н ИЗ ВТ");
        let (_, graph) = compiler
            .prepare(&batch)
            .unwrap()
            .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
            .unwrap();
        assert_eq!(
            graph.stages[graph.roots[0].1].operation,
            StageOperation::Limit(0)
        );
        assert!(
            !graph
                .stages
                .iter()
                .any(|s| matches!(s.operation, StageOperation::Aggregate(_)))
        );
    }
    check(PostgresBackend);
    check(open_sdbl::query::MsSqlBackend::new(2000).unwrap());
}

/// Only known SQL NULLs exclude a strict comparison, including reversed operands.
#[test]
fn postgres_null_predicates_preserve_binding_and_comparison_kind() {
    use open_sdbl::query::{ParameterValue, QueryParameter};
    let snapshot = support::snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    let params = [QueryParameter::new("x", ParameterValue::Null)];
    let condition = |predicate: &str, bound: bool| {
        let text =
            format!("SELECT D.Code FROM Catalog.OpenSdblMetadataProbe AS D WHERE {predicate}");
        let prepared = compiler.prepare(&text).unwrap();
        let options = if bound {
            CompileOptions::new().parameters(&params)
        } else {
            CompileOptions::new()
        };
        let (_, g) = prepared
            .explain_batch(&snapshot, &options, &TempTablesManager::new())
            .unwrap();
        g.stages
            .into_iter()
            .find_map(|s| {
                if let StageOperation::Filter(p) = s.operation {
                    Some(p)
                } else {
                    None
                }
            })
            .unwrap()
    };
    // Null binding and literal are distinct from an absent binding or a null test.
    assert!(
        matches!(condition("D.Code = &x",true),StagePredicate::NullComparison(_,op,label) if op=="=" && label=="&x")
    );
    assert!(matches!(
        condition("NULL <> D.Code", false),
        StagePredicate::NullComparison(..)
    ));
    let missing = compiler
        .prepare("SELECT D.Code FROM Catalog.OpenSdblMetadataProbe AS D WHERE D.Code = &x")
        .unwrap()
        .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
        .unwrap_err();
    assert_eq!(
        missing.kind(),
        open_sdbl::query::QueryDiagnosticKind::Parameter
    );
    assert_eq!(condition("D.Code IS NULL", false), StagePredicate::Other);
    assert_eq!(condition("FALSE", false), StagePredicate::False);
}

/// DISTINCT preserves every resolved projected field.
#[test]
fn distinct_projection_keeps_scalar_and_tuple_keys() {
    // Use identical input scopes for both shapes.
    let snapshot = support::snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    for (fields, single) in [("Т.Ссылка", true), ("Т.Ссылка, Т.Code", false)] {
        // Compare the analytical and ordinary compiler paths.
        let text = format!("ВЫБРАТЬ РАЗЛИЧНЫЕ {fields} ИЗ Справочник.OpenSdblMetadataProbe КАК Т");
        let (sql, graph) = compiler
            .prepare(&text)
            .unwrap()
            .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
            .unwrap();
        assert_eq!(sql.unwrap(), compiler.compile(&text).unwrap());
        match &graph.stages[graph.roots[0].1].operation {
            StageOperation::DistinctField(key) if single => assert_eq!(key.columns, ["_idrref"]),
            StageOperation::DistinctFields(keys) if !single => assert_eq!(keys.len(), 2),
            other => panic!("unexpected projection {other:?}"),
        }
    }
}

/// A PostgreSQL filter and its negation use opposite values of the same column.
#[test]
fn postgres_boolean_truth_tests_keep_storage_identity() {
    // The accumulation register exposes a stored activity flag.
    let snapshot = support::accumulation_register_snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    for (prefix, truth) in [("", "true"), ("НЕ ", "false")] {
        // Require an explicit boolean value and the physical flag in the graph.
        let text =
            format!("ВЫБРАТЬ Т.Период ИЗ РегистрНакопления.Остатки КАК Т ГДЕ {prefix}Т.Активность");
        let (sql, graph) = compiler
            .prepare(&text)
            .unwrap()
            .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
            .unwrap();
        assert_eq!(sql.unwrap(), compiler.compile(&text).unwrap());
        assert!(graph.stages.iter().any(|stage| matches!(&stage.operation,
            StageOperation::Filter(StagePredicate::Compare(field, op, StageOperand::Value {value:Some(value),..}))
            if op=="=" && value==truth && field.columns==["_active"])));
    }
}

/// Retain the scalar sum only when the renderer actually drops every grouping key.
#[test]
fn register_rollup_respects_dimensions_and_period_splits() {
    // Both dialects use the same stage boundary after rendering the register.
    fn check(backend: impl open_sdbl::query::Backend) {
        let snapshot = support::accumulation_register_snapshot();
        let compiler = QueryCompiler::new(&snapshot, backend);
        for (field, table, scalar) in [
            ("КоличествоОборот", "Обороты()", true),
            ("КоличествоОстаток", "Остатки()", true),
            ("Номенклатура", "Обороты()", false),
            ("КоличествоОборот", "Обороты(, , День, )", false),
        ] {
            // Confirm provenance and preserve executable SQL for each grain.
            let text = format!("ВЫБРАТЬ О.{field} ИЗ РегистрНакопления.Остатки.{table} КАК О");
            let (query, graph) = compiler
                .prepare(&text)
                .unwrap()
                .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
                .unwrap();
            assert_eq!(query.unwrap(), compiler.compile(&text).unwrap());
            assert!(matches!(
                graph.stages[0].operation,
                StageOperation::Source(_)
            ));
            assert_eq!(
                matches!(&graph.stages[1].operation, StageOperation::Aggregate(keys) if keys.is_empty()),
                scalar,
                "{text}"
            );
            assert_eq!(graph.stages[1].inputs, [0]);
        }
    }
    check(PostgresBackend);
    check(open_sdbl::query::MsSqlBackend::new(2000).unwrap());
}

/// Only retained physical dimensions of unrestricted movement reads are eligible.
#[test]
fn movement_group_provenance_matches_generated_filters() {
    // Exercise both activity literal encodings without changing the execution compiler.
    fn check(backend: impl open_sdbl::query::Backend, active: &str) {
        let snapshot = support::accumulation_register_snapshot();
        let compiler = QueryCompiler::new(&snapshot, backend);
        for (relation, eligible) in [
            ("Обороты()", true),
            ("ОстаткиИОбороты()", true),
            ("Остатки()", false),
            ("Обороты(, , День, )", false),
            ("Обороты(\"2026-09-01\", , , )", false),
            ("Обороты(, , , Номенклатура ЕСТЬ NULL)", false),
        ] {
            // Compare SQL and check that activity statistics are requested for eligible reads.
            let text =
                format!("ВЫБРАТЬ О.Номенклатура ИЗ РегистрНакопления.Остатки.{relation} КАК О");
            let (query, graph) = compiler
                .prepare(&text)
                .unwrap()
                .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
                .unwrap();
            assert_eq!(query.unwrap(), compiler.compile(&text).unwrap());
            let StageOperation::Source(source) = &graph.stages[0].operation else {
                unreachable!()
            };
            assert!(!source.direct);
            assert_eq!(source.movement_groups.is_some(), eligible, "{text}");
            if let Some(groups) = &source.movement_groups {
                assert_eq!(groups.dimensions.len(), 1);
                assert!(
                    groups.dimensions[0]
                        .iter()
                        .all(|key| source.columns.contains(key))
                );
                assert!(source.columns.iter().any(|name| name == "_active"));
                assert_eq!(
                    groups.equalities,
                    [("_active".to_owned(), active.to_owned())]
                );
            }
        }
    }
    check(PostgresBackend, "true");
    check(open_sdbl::query::MsSqlBackend::new(2000).unwrap(), "0x01");
}

/// Periodic grouping retains only physical columns and tracks derived time levels separately.
#[test]
fn periodic_register_keys_follow_the_rendered_grain() {
    // Check that neither dialect changes its executable SQL when analysis is enabled.
    fn check(backend: impl open_sdbl::query::Backend) {
        let snapshot = support::accumulation_register_snapshot();
        let compiler = QueryCompiler::new(&snapshot, backend);
        for (fields, relation, line, derived) in [
            (
                "О.КоличествоОборот",
                "Обороты(,,Регистратор,)",
                false,
                false,
            ),
            ("О.КоличествоОборот", "Обороты(,,Запись,)", true, false),
            (
                "О.Регистратор, О.ПериодМесяц",
                "Обороты(,,Авто,)",
                false,
                true,
            ),
            (
                "О.Регистратор, О.ПериодМесяц, О.НомерСтроки",
                "ОстаткиИОбороты(,,Авто,,)",
                true,
                true,
            ),
        ] {
            // Explicit and automatic splits have different raw period requirements.
            let text = format!("ВЫБРАТЬ {fields} ИЗ РегистрНакопления.Остатки.{relation} КАК О");
            let (query, graph) = compiler
                .prepare(&text)
                .unwrap()
                .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
                .unwrap();
            assert_eq!(query.unwrap(), compiler.compile(&text).unwrap());
            let StageOperation::Source(source) = &graph.stages[0].operation else {
                unreachable!()
            };
            let groups = source.movement_groups.as_ref().unwrap();
            assert_eq!(groups.derived_period, derived);
            assert!(groups.recorder.iter().any(|name| name == "_recorderrref"));
            assert_eq!(
                groups.recorder.iter().any(|name| name == "_period"),
                !derived
            );
            assert_eq!(
                groups
                    .dimensions
                    .iter()
                    .flatten()
                    .any(|name| name == "_lineno"),
                line
            );
            assert!(!groups.recorder.iter().any(|name| name == "_PeriodMonth"));
        }
    }
    check(PostgresBackend);
    check(open_sdbl::query::MsSqlBackend::new(2000).unwrap());
}

/// A truncated timestamp or bounded interval cannot reuse unfiltered recorder statistics.
#[test]
fn periodic_registers_leave_unsupported_populations_unknown() {
    // All cases use the same physical table but require different filter or expression evidence.
    let snapshot = support::accumulation_register_snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    for (fields, relation) in [
        ("О.ПериодМесяц", "Обороты(,,Авто,)"),
        ("О.Регистратор", "Обороты(\"2026-09-01\",,Регистратор,)"),
        ("О.Регистратор", "Обороты(,,Запись,Номенклатура ЕСТЬ NULL)"),
    ] {
        // Keep the virtual relation visible while withholding movement group evidence.
        let text = format!("ВЫБРАТЬ {fields} ИЗ РегистрНакопления.Остатки.{relation} КАК О");
        let (_, graph) = compiler
            .prepare(&text)
            .unwrap()
            .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
            .unwrap();
        let StageOperation::Source(source) = &graph.stages[0].operation else {
            unreachable!()
        };
        assert!(source.movement_groups.is_none(), "{text}");
    }
}

/// Resolve truth parameters without changing executable SQL or inlining their values in labels.
#[test]
fn bound_truth_predicates_preserve_three_valued_logic() {
    use open_sdbl::query::{ParameterValue, QueryParameter};

    // Both backends support typed Boolean parameters. Only PostgreSQL accepts a bare SQL NULL.
    fn check(backend: impl open_sdbl::query::Backend, postgres: bool) {
        let snapshot = support::snapshot();
        let compiler = QueryCompiler::new(&snapshot, backend);
        for (binding, expected) in [
            (ParameterValue::Boolean(true), Some(true)),
            (ParameterValue::Boolean(false), Some(false)),
            (ParameterValue::Null, None),
        ] {
            let parameters = [QueryParameter::new("enabled", binding)];
            let options = CompileOptions::new().parameters(&parameters);
            // Negation must preserve SQL NULL and invert only known Boolean values.
            for prefix in ["", "NOT "] {
                let label = format!("{prefix}&enabled");
                let text =
                    format!("SELECT D.Code FROM Catalog.OpenSdblMetadataProbe AS D WHERE {label}");
                let (query, graph) = compiler
                    .prepare(&text)
                    .unwrap()
                    .explain_batch(&snapshot, &options, &TempTablesManager::new())
                    .unwrap();
                assert_eq!(
                    query.unwrap(),
                    compiler.compile_with(&text, &options).unwrap()
                );
                let predicate = if !postgres && expected.is_none() {
                    StagePredicate::Other
                } else {
                    StagePredicate::Truth {
                        label,
                        value: expected.map(|v| v == prefix.is_empty()),
                    }
                };
                assert!(
                    graph.stages.iter().any(
                        |s| matches!(&s.operation, StageOperation::Filter(p) if p == &predicate)
                    )
                );
            }
        }
    }
    check(PostgresBackend, true);
    check(open_sdbl::query::MsSqlBackend::new(2000).unwrap(), false);
}

/// Only an unlimited section owner subquery may drop its final ordering.
#[test]
fn section_owner_selection_preserves_order_and_limit_together() {
    fn check(backend: impl open_sdbl::query::Backend, limit_sql: &str) {
        let snapshot = support::tabular_section_snapshot();
        let compiler = QueryCompiler::new(&snapshot, backend);
        for (limit, ordering) in [
            ("ПЕРВЫЕ 1", " УПОРЯДОЧИТЬ ПО Д.Ссылка УБЫВ"),
            ("ПЕРВЫЕ 1", ""),
            ("", " УПОРЯДОЧИТЬ ПО Д.Ссылка УБЫВ"),
            ("", ""),
        ] {
            let text = format!(
                "ВЫБРАТЬ {limit} Д.Ссылка, Д.ГрафикНачислений ИЗ Документ.бит_ДополнительныеУсловияПоДоговору КАК Д{ordering}"
            );
            let query = compiler.compile(&text).unwrap();
            let nested = &query.nested[0].sql;
            // Keep the outer section ordering separate from the owner's ordering.
            assert_eq!(
                nested.matches(" ORDER BY ").count(),
                1 + usize::from(!limit.is_empty() && !ordering.is_empty())
            );
            if !limit.is_empty() {
                assert!(query.sql.contains(limit_sql));
                assert!(
                    nested.contains(&format!("FROM ({}) AS ", query.sql)),
                    "{nested}"
                );
            } else {
                assert!(!nested.contains(limit_sql));
                assert!(!nested.contains(" DESC"));
            }
            // Explain must compile exactly the executable owner and section statements.
            let (explained, _) = compiler
                .prepare(&text)
                .unwrap()
                .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
                .unwrap();
            assert_eq!(explained.unwrap(), query);
        }
    }
    check(PostgresBackend, "LIMIT 1");
    check(
        open_sdbl::query::MsSqlBackend::new(2000).unwrap(),
        "TOP (1)",
    );
}

#[test]
fn lookup_filter_follows_compiled_reference_join() {
    let snapshot = support::chained_reference_snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    for (path, supported) in [
        ("Т.Организация.Код", true),
        ("Т.Организация.Организация.Код", false),
    ] {
        let query = format!(
            r#"ВЫБРАТЬ Т.Код ИЗ Справочник.OpenSdblMetadataProbe КАК Т ГДЕ {path} = "secret""#
        );
        let (sql, graph) = compiler
            .prepare(&query)
            .unwrap()
            .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
            .unwrap();
        assert_eq!(sql.unwrap(), compiler.compile(&query).unwrap());
        let StageOperation::Filter(StagePredicate::ReferenceFilter {
            path: label,
            lookup,
            ..
        }) = &graph.stages[1].operation
        else {
            panic!("{graph:?}")
        };
        assert_eq!(label, path);
        assert_eq!(lookup.is_some(), supported);
        if let Some(l) = lookup {
            assert_eq!(l.key.columns, ["_fld54"]);
            assert_eq!(l.table, "_reference57");
            assert_eq!(l.identifier, "_idrref");
            assert_eq!(l.column, "_code");
        }
    }
}

#[test]
fn bound_reference_code_in_a_conjunction() {
    use open_sdbl::query::{ParameterValue, QueryParameter};
    let snapshot = support::chained_reference_snapshot();
    let compiler = QueryCompiler::new(&snapshot, PostgresBackend);
    let params = [QueryParameter::new(
        "Code",
        ParameterValue::String("ABC".into()),
    )];
    let options = CompileOptions::new().parameters(&params);
    let query = r#"ВЫБРАТЬ Т.Код ИЗ Справочник.OpenSdblMetadataProbe КАК Т ГДЕ &Code = Т.Организация.Код И Т.Код = "001""#;
    let (sql, graph) = compiler
        .prepare(query)
        .unwrap()
        .explain_batch(&snapshot, &options, &TempTablesManager::new())
        .unwrap();
    assert_eq!(
        sql.unwrap(),
        compiler.compile_with(query, &options).unwrap()
    );
    let StageOperation::Filter(StagePredicate::And(left, _)) = &graph.stages[1].operation else {
        panic!("{graph:?}")
    };
    assert!(
        matches!(left.as_ref(),StagePredicate::ReferenceFilter{lookup:Some(l),..} if l.value=="ABC")
    );
}
