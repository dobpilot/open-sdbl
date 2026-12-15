//! Compiler evidence for comparisons with metadata references.
mod support;
use open_sdbl::metadata::MetadataSnapshot;
use open_sdbl::query::{
    Backend, CompileOptions, MsSqlBackend, PostgresBackend, QueryCompiler, TempTablesManager,
    analysis::*,
};

/// Verify unchanged SQL and extract the condition captured for the analyzer.
fn condition(snapshot: &MetadataSnapshot, backend: impl Backend, query: &str) -> StagePredicate {
    let compiler = QueryCompiler::new(snapshot, backend);
    let (sql, graph) = compiler
        .prepare(query)
        .unwrap()
        .explain_batch(snapshot, &CompileOptions::new(), &TempTablesManager::new())
        .unwrap();
    assert_eq!(sql.unwrap(), compiler.compile(query).unwrap());
    graph
        .stages
        .into_iter()
        .find_map(|s| match s.operation {
            StageOperation::Filter(p) => Some(p),
            _ => None,
        })
        .unwrap()
}

/// Compare both operand orders using the physical byte order and the original metadata label.
#[test]
fn literal_references_are_storage_keys() {
    fn check(backend: impl Backend) {
        let cases = [
            (
                support::snapshot(),
                "Catalog.OpenSdblMetadataProbe",
                "VALUE(Catalog.OpenSdblMetadataProbe.EmptyRef)",
                "0x00000000000000000000000000000000",
            ),
            (
                support::enumeration_value_snapshot(),
                "Перечисление.бит_ВидыСтатусовОбъектов",
                "ЗНАЧЕНИЕ(Перечисление.бит_ВидыСтатусовОбъектов.Статус)",
                "0x9022249e3a1ac4b94be8faddd2f8bde9",
            ),
        ];
        for (snapshot, source, literal, expected) in cases {
            for (predicate, op) in [
                (format!("Т.Ссылка = {literal}"), "="),
                (format!("{literal} <> Т.Ссылка"), "<>"),
            ] {
                let text = format!("ВЫБРАТЬ Т.Ссылка ИЗ {source} КАК Т ГДЕ {predicate}");
                let StagePredicate::Compare(field, actual, StageOperand::Value { label, value }) =
                    condition(&snapshot, backend, &text)
                else {
                    panic!("{text}")
                };
                assert!(field.direct_key);
                assert_eq!(field.columns, ["_idrref"]);
                assert_eq!(actual, op);
                assert_eq!(label, literal);
                assert_eq!(value.as_deref(), Some(expected));
            }
        }
    }
    check(PostgresBackend);
    check(MsSqlBackend::new(0).unwrap());
}

/// A lookup remains searchable without treating its predefined ID as a stored key.
#[test]
fn lookup_equality_is_searchable_but_compound_discriminator_remains_opaque() {
    fn check(backend: impl Backend) {
        let snapshot = support::catalog_value_snapshot();
        let text = "SELECT Code FROM Catalog.OpenSdblMetadataProbe WHERE ID = VALUE(Catalog.OpenSdblMetadataProbe.Утвержден)";
        let StagePredicate::LookupEquality(field) = condition(&snapshot, backend, text) else {
            panic!("missing lookup key")
        };
        assert_eq!(field.columns, ["_idrref"]);
        assert_eq!(
            condition(&snapshot, backend, &text.replace(" = ", " <> ")),
            StagePredicate::Unsupported("ID <> ?".into())
        );
        let snapshot = support::mixed_composite_snapshot();
        let text = "ВЫБРАТЬ Ссылка ИЗ Справочник.OpenSdblMetadataProbe КАК Т ГДЕ Т.ProbeAttribute = ЗНАЧЕНИЕ(Справочник.OpenSdblMetadataProbe.ПустаяСсылка)";
        assert_eq!(
            condition(&snapshot, backend, text),
            StagePredicate::Unsupported("Т.ProbeAttribute = ?".into())
        );
    }
    check(PostgresBackend);
    check(MsSqlBackend::new(0).unwrap());
}

#[test]
fn compound_equality_uses_the_rendered_type_and_identifier() {
    let snapshot = support::presentation_reference_snapshot(true);
    let text = "SELECT ProbeAttribute FROM Catalog.OpenSdblMetadataProbe WHERE ProbeAttribute = VALUE(Catalog.OpenSdblMetadataProbe.EmptyRef)";
    let StagePredicate::CompoundEquality(key, ty, id) = condition(&snapshot, PostgresBackend, text)
    else {
        panic!("missing pair")
    };
    assert_eq!(key.columns, ["_fld54_rtref", "_fld54_rrref"]);
    assert_eq!(ty, "0x00000035");
    assert_eq!(id.as_deref(), Some("0x00000000000000000000000000000000"));
}
