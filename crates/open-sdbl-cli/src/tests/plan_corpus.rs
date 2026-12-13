//! Offline inventory and compilation preflight for paired explain runs.
use crate::repl::{
    prepare::{BatchResult, PreparedQuery},
    presentation::presentation_plans,
};
use crate::separator_test_support::{corpus, demo_resolved_at};
use open_sdbl::metadata::MetadataSnapshot;
use open_sdbl::query::{
    Backend, CompileOptions, MsSqlBackend, PostgresBackend, QueryCompiler, QueryDiagnostic,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Write, path::Path};

#[path = "../../../../tests/support/plan_matrix.rs"]
mod matrix;
pub(super) use matrix::{INPUTS, providers};

/// Fingerprint private inputs without writing query text or values to the report.
pub(super) fn digest(data: impl AsRef<[u8]>) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

/// Read the same pinned corpus for both backends.
pub(super) fn input(name: &str, count: usize, hash: &str) -> String {
    let text = fs::read_to_string(root(name).join("corpus.jsonl")).unwrap();
    assert_eq!(text.lines().count(), count, "{name}");
    assert_eq!(digest(&text), hash, "{name}");
    text
}

/// Locate fixtures independently of the test process working directory.
pub(super) fn root(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// Catch dropped or edited records even when live tests are disabled.
#[test]
fn pinned_workload() {
    assert_eq!(
        INPUTS
            .iter()
            .map(|(name, n, _)| n * providers(name).len())
            .sum::<usize>(),
        2108
    );
    assert_eq!(providers("buh"), ["postgres"]);
    for (name, count, hash) in INPUTS {
        input(name, count, hash);
    }
}

/// Route typed corpus inputs through the same command dispatcher as the console.
impl From<open_sdbl::query::Prepared<PostgresBackend>> for PreparedQuery {
    fn from(query: open_sdbl::query::Prepared<PostgresBackend>) -> Self {
        Self::Postgres(query)
    }
}
impl From<open_sdbl::query::Prepared<MsSqlBackend>> for PreparedQuery {
    fn from(query: open_sdbl::query::Prepared<MsSqlBackend>) -> Self {
        Self::MsSql(query)
    }
}

/// Prepare each batch with the same presentation rules as the console.
pub(super) fn prepare<B: Backend>(
    backend: B,
    snapshot: &MetadataSnapshot,
    entry: &corpus::CorpusEntry,
) -> Result<(Option<super::CompiledQuery>, super::QueryStages), QueryDiagnostic>
where
    PreparedQuery: From<open_sdbl::query::Prepared<B>>,
{
    // Restore typed table parameters before resolving the query.
    let (params, session, tables) = corpus::options(entry, snapshot);
    let compiler = QueryCompiler::new(snapshot, backend);
    let mut manager = corpus::temporary_tables(&compiler, &session, &tables)?;
    let prepared = PreparedQuery::from(compiler.prepare_with(&entry.text, &manager)?);
    let plans = presentation_plans(
        &mut Default::default(),
        snapshot,
        prepared.presentation_request(),
    );
    let options = CompileOptions::new()
        .parameters(&params)
        .session(&session)
        .presentations(&plans)
        .totals_level(true);
    // Compare every temporary definition even when compilation returns a diagnostic.
    let before = manager.clone();
    let result = prepared.compile_batch(snapshot, &options, &mut manager, true);
    assert!(manager == before, "explain changed a temporary definition");
    match result? {
        BatchResult::Explain(query, graph) => Ok((query, graph)),
        BatchResult::Run(_) => panic!("explain entered the execution path"),
    }
}

/// Record SQL fingerprints without persisting user data.
fn compile<B: Backend>(
    backend: B,
    snapshot: &MetadataSnapshot,
    entry: &corpus::CorpusEntry,
) -> Result<Vec<String>, QueryDiagnostic>
where
    PreparedQuery: From<open_sdbl::query::Prepared<B>>,
{
    // Include nested statements in emission order, keeping no-SQL batches distinct.
    let (query, _) = prepare(backend, snapshot, entry)?;
    Ok(query
        .into_iter()
        .flat_map(|q| {
            std::iter::once(digest(q.sql)).chain(q.nested.into_iter().map(|n| digest(n.sql)))
        })
        .collect())
}

/// Produce one ledger entry for every provider and input, including diagnostics.
#[test]
#[ignore = "compiles the full paired workload and writes a local JSONL ledger"]
fn preflight() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plan-quality");
    fs::create_dir_all(&dir).unwrap();
    let mut output = fs::File::create(dir.join("preflight.jsonl")).unwrap();
    for (name, count, hash) in INPUTS {
        // Resolve metadata once per corpus and retain the binding context in the fingerprint.
        let text = input(name, count, hash);
        let snapshot = demo_resolved_at(&root(name)).snapshot;
        let mut counts = BTreeMap::new();
        for (index, line) in text.lines().enumerate() {
            let entry = corpus::CorpusEntry::read(line);
            let bindings = corpus::options(&entry, &snapshot);
            let fingerprint = digest(format!("{:?}|{bindings:?}", entry.text));
            let group = digest(&entry.source);
            // Keep backend diagnostics independent so one failure cannot hide its pair.
            for &engine in providers(name) {
                let outcome = match engine {
                    "postgres" => compile(PostgresBackend, &snapshot, &entry),
                    "mssql" => compile(MsSqlBackend::new(2000).unwrap(), &snapshot, &entry),
                    _ => unreachable!(),
                };
                let (status, sql) = match outcome {
                    Ok(sql) if sql.is_empty() => ("no_sql".to_owned(), sql),
                    Ok(sql) => ("compiled".to_owned(), sql),
                    Err(e) => (format!("{:?}", e.kind()), vec![]),
                };
                *counts.entry((engine, status.clone())).or_insert(0usize) += 1;
                writeln!(
                    output,
                    "{}",
                    json!({
                        "corpus":name,"sha256":hash,"line":index+1,
                        "source":entry.source,"holdout":group.starts_with(['0','1','2']),
                        "input":fingerprint,"fixture_gap":entry.beyond_fixture,"engine":engine,
                        "status":status,"sql_sha256":sql
                    })
                )
                .unwrap();
            }
        }
        assert_eq!(
            counts.values().sum::<usize>(),
            providers(name).len() * count
        );
        eprintln!("{name}: {counts:?}");
    }
}
