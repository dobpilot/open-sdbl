//! Storage evidence for computed catalog flags.
mod support;
use open_sdbl::query::{
    Backend, CompileOptions, MsSqlBackend, PostgresBackend, QueryCompiler, TempTablesManager,
    analysis::*,
};
use support::corpus::{CorpusEntry, options};

/// Return the filter after checking that capture did not alter the generated SQL.
fn filter(
    snapshot: &open_sdbl::metadata::MetadataSnapshot,
    backend: impl Backend,
    condition: &str,
) -> StagePredicate {
    let entry = CorpusEntry {
        source: "computed flags".into(),
        text: format!("ВЫБРАТЬ Т.Ссылка ИЗ Справочник.ГруппыДоступа КАК Т ГДЕ {condition}"),
        parameters: vec![],
        beyond_fixture: false,
    };
    let (_, session, _) = options(&entry, snapshot);
    let options = CompileOptions::new().session(&session);
    let compiler = QueryCompiler::new(snapshot, backend);
    let (query, graph) = compiler
        .prepare(&entry.text)
        .unwrap()
        .explain_batch(snapshot, &options, &TempTablesManager::new())
        .unwrap();
    assert_eq!(
        query.unwrap(),
        compiler.compile_with(&entry.text, &options).unwrap()
    );
    // Skip session separation and inspect the user's filter only.
    graph
        .stages
        .into_iter()
        .find_map(|s| match s.operation {
            StageOperation::Filter(predicate) => Some(predicate),
            _ => None,
        })
        .unwrap()
}

/// Preserve logical truth labels while matching physical item and identifier values.
#[test]
fn computed_flags_use_their_own_storage_semantics() {
    let snapshot = support::demo_resolved_at(
        &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/demo"),
    )
    .snapshot;
    let zero = "0x00000000000000000000000000000000";
    for (condition, column, expected_op, expected_label, expected_value) in [
        ("Т.ЭтоГруппа", "_folder", "=", "true", "false"),
        ("НЕ Т.ЭтоГруппа", "_folder", "=", "false", "true"),
        ("Т.IsFolder = ЛОЖЬ", "_folder", "=", "false", "true"),
        ("ИСТИНА <> Т.ЭтоГруппа", "_folder", "=", "false", "true"),
        ("Т.Предопределенный", "_predefinedid", "<>", "false", zero),
        ("НЕ Т.Предопределённый", "_predefinedid", "=", "false", zero),
        (
            "ЛОЖЬ = Т.Предопределенный",
            "_predefinedid",
            "=",
            "false",
            zero,
        ),
    ] {
        // Check the physical key and operand independently from the displayed label.
        let StagePredicate::Compare(field, op, StageOperand::Value { label, value }) =
            filter(&snapshot, PostgresBackend, condition)
        else {
            panic!("{condition}")
        };
        assert_eq!(field.columns, [column]);
        assert_eq!(op, expected_op);
        assert_eq!(label, expected_label);
        assert_eq!(value.as_deref(), Some(expected_value));
    }
    // A SQL Server CASE and a reference hop require separate evidence.
    assert_eq!(
        filter(&snapshot, MsSqlBackend::new(0).unwrap(), "НЕ Т.ЭтоГруппа"),
        StagePredicate::Other
    );
    assert_eq!(
        filter(&snapshot, PostgresBackend, "Т.Родитель.ЭтоГруппа"),
        StagePredicate::Other
    );
}
