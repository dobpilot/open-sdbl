//! Ranking evidence follows the physical register window in both SQL dialects.
mod support;
use open_sdbl::query::{
    Backend, CompileOptions, MsSqlBackend, PostgresBackend, QueryCompiler, TempTablesManager,
    analysis::StageOperation,
};

/// The optional period condition narrows input without changing the rank key.
#[test]
fn captures_the_rendered_partition_and_period() {
    fn check(backend: impl Backend) {
        let snapshot = support::information_register_snapshot();
        let compiler = QueryCompiler::new(&snapshot, backend);
        for suffix in [
            "SliceFirst()",
            "SliceLast(\"2026-08-30\", ProbeAttribute IS NOT NULL)",
        ] {
            let text = format!("SELECT Period FROM InformationRegister.Prices.{suffix}");
            let (query, graph) = compiler
                .prepare(&text)
                .unwrap()
                .explain_batch(&snapshot, &CompileOptions::new(), &TempTablesManager::new())
                .unwrap();
            assert_eq!(query.unwrap(), compiler.compile(&text).unwrap());
            // The unprojected dimension still partitions the ranking window.
            let StageOperation::Source(source) = &graph.stages[0].operation else {
                unreachable!()
            };
            assert!(!source.direct);
            let key = source.slice_key.as_ref().unwrap();
            assert_eq!(key.partition, ["_fld54"]);
            assert_eq!(key.period, "_period");
            assert!(key.fixed.is_empty());
        }
    }
    check(PostgresBackend);
    check(MsSqlBackend::new(0).unwrap());
}
