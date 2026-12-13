//! Opt-in paired observations on a disposable corpus database.
use super::{display, plan_corpus::*};
use crate::{auth::pgpass::resolve_credentials, separator_test_support::corpus};
use open_sdbl::query::PostgresBackend;
use open_sdbl_db::*;
use serde_json::json;
use std::{cell::RefCell, collections::BTreeMap, env, fs, io::Write, path::Path};
#[path = "../../../open-sdbl-plan/tests/support/plan_operators.rs"]
mod operators;
#[path = "plan_reference.rs"]
mod reference;
#[path = "plan_snapshot.rs"]
mod snapshot;

/// Retain typed observations only for the current asynchronous command.
#[derive(Default)]
struct Trace {
    maintenance: usize,
    catalog_reads: usize,
    driver_plans: Vec<String>,
    writes: usize,
    terminal_hash: String,
    fallbacks: usize,
    statements: Vec<String>,
    warnings: usize,
    logical: Vec<Option<f64>>,
    basis: Vec<&'static str>,
    requests: Vec<(usize, String)>,
    documents: BTreeMap<usize, String>,
    attached: BTreeMap<(usize, usize), f64>,
}
tokio::task_local! { static TRACE: RefCell<Trace>; }

/// Capture row estimates before terminal rounding.
pub(super) fn observe_analysis(a: &open_sdbl_plan::Analysis) {
    let _ = TRACE.try_with(|t| {
        let mut trace = t.borrow_mut();
        trace.logical = a.estimates.iter().map(|e| e.rows).collect();
        trace.basis = a
            .estimates
            .iter()
            .map(|e| super::basis_label(e.basis))
            .collect();
    });
}

/// Count attempts even when the provider rejects the plan request.
pub(super) fn observe_request(i: usize, sql: &str) {
    let _ = TRACE.try_with(|t| t.borrow_mut().requests.push((i, digest(sql))));
}

/// Retain native evidence only until the statement is scored.
pub(super) fn observe_document(i: usize, doc: &str) {
    let _ = TRACE.try_with(|t| assert!(t.borrow_mut().documents.insert(i, doc.into()).is_none()));
}

/// Record the optimizer estimate at the stage actually displayed.
pub(super) fn observe_attachment(i: usize, id: usize, rows: Option<f64>) {
    let _ = TRACE.try_with(|t| t.borrow_mut().attached.insert((i, id), rows.unwrap()));
}

/// Observe the driver boundary independently of CLI plan requests.
fn observe_driver(kind: plan_trace::Request, sql: &str) {
    TRACE.with(|trace| {
        let mut t = trace.borrow_mut();
        match kind {
            plan_trace::Request::Estimate => t.driver_plans.push(digest(sql)),
            plan_trace::Request::Read => {
                // Refuse to dispatch a compiled read through an ordinary query method.
                assert!(
                    !t.statements.contains(&digest(sql)),
                    "attempted statement execution"
                );
                assert!(
                    sql.contains("pg_catalog.")
                        || sql.contains("sys.")
                        || sql.contains("DBCC SHOW_STATISTICS"),
                    "unexpected read during explain"
                );
                t.catalog_reads += 1;
            }
            plan_trace::Request::Maintenance => {
                assert!(
                    ["ANALYZE ", "CREATE STATISTICS ", "UPDATE STATISTICS "]
                        .iter()
                        .any(|prefix| sql.starts_with(prefix))
                );
                t.writes += 1;
            }
        }
    });
}

/// Retain only sanitized counters and fingerprints after verifying the output.
fn evidence(t: &Trace) -> serde_json::Value {
    json!({"output":t.terminal_hash,"reads":t.catalog_reads,"plans":t.driver_plans,
        "maintenance_requests":t.writes,"fallbacks":t.fallbacks,"stages":t.logical.len()})
}

/// Verify each reachable stage in its own output block, including shared subgraphs.
fn check_terminal(text: &str, graph: &super::QueryStages, trace: &Trace) {
    let mut seen = std::collections::BTreeSet::new();
    for (name, root) in graph.roots.iter().chain(&graph.nested) {
        assert!(text.contains(&crate::output::escape_field(name)));
        let mut pending = vec![*root];
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                assert!(text.contains(&format!("see stage #{}", id + 1)));
                continue;
            }
            let stage = &graph.stages[id];
            let label = crate::output::escape_field(&super::stage_label(&stage.operation));
            let expected = format!(
                "#{} {label}  {} ({})",
                id + 1,
                super::rows(trace.logical[id]),
                trace.basis[id]
            );
            assert!(
                text.lines().any(|line| line.ends_with(&expected)),
                "missing stage {}",
                id + 1
            );
            pending.extend(stage.inputs.iter().copied());
        }
    }
}

/// Exercise production acquisition and formatting, keeping diagnostics out of the ledger.
async fn capture(
    session: &mut DatabaseSession,
    query: &super::CompiledQuery,
    graph: &super::QueryStages,
    flag: bool,
) -> Trace {
    capture_batch(session, Some(query), graph, flag).await
}

/// Parse both one-shot commands and check database traffic even for SQL-free batches.
async fn capture_batch(
    session: &mut DatabaseSession,
    query: Option<&super::CompiledQuery>,
    graph: &super::QueryStages,
    flag: bool,
) -> Trace {
    let command = if flag {
        r"\explain --db-plan"
    } else {
        r"\explain"
    };
    let mode = super::command(command).unwrap().unwrap();
    let statements = query
        .into_iter()
        .flat_map(|q| std::iter::once(&q.sql).chain(q.nested.iter().map(|n| &n.sql)))
        .map(digest)
        .collect();
    TRACE
        .scope(
            RefCell::new(Trace {
                statements,
                ..Default::default()
            }),
            async {
                let mut output = vec![];
                plan_trace::scope(
                    observe_driver,
                    display(session, query, graph, mode, &mut output),
                )
                .await
                .unwrap();
                let mut trace = TRACE.with(RefCell::take);
                let text = String::from_utf8(output).unwrap();
                assert!(!text.is_empty());
                check_terminal(&text, graph, &trace);
                trace.terminal_hash = digest(&text);
                trace.fallbacks = text
                    .lines()
                    .filter(|l| l.contains(" — database plan unavailable: "))
                    .count();
                assert_eq!(text.contains("No SQL to plan."), query.is_none());
                // Record only event counts in the shared ledger. Keep database identifiers local.
                trace.maintenance = text
                    .lines()
                    .filter(|line| line.starts_with("Statistics maintenance:"))
                    .count();
                trace.warnings = text
                    .lines()
                    .filter(|line| line.starts_with("Statistics unavailable:"))
                    .count();
                if env::var_os("PLAN_TRACE_STATS").is_some() {
                    for line in text.lines().filter(|line| line.starts_with("Statistics ")) {
                        eprintln!("{line}");
                    }
                }
                // Assert the exact ordered request list even when the server denies SHOWPLAN.
                let expected = trace
                    .statements
                    .iter()
                    .filter(|_| flag)
                    .cloned()
                    .collect::<Vec<_>>();
                assert_eq!(trace.driver_plans, expected);
                assert_eq!(
                    trace.requests,
                    expected.iter().cloned().enumerate().collect::<Vec<_>>()
                );
                let rendered = text
                    .lines()
                    .filter(|l| l.ends_with(" — database plan"))
                    .count();
                assert_eq!(rendered + trace.fallbacks, expected.len());
                if !flag {
                    assert!(trace.documents.is_empty() && !text.contains(" — database plan"));
                }
                // Match every rendered physical node to the corresponding native preorder.
                check_physical_lines(&text, &trace);
                for rows in trace.attached.values() {
                    assert!(
                        text.contains(&format!("Optimizer output: {}", super::rows(Some(*rows))))
                    );
                }
                trace
            },
        )
        .await
}

/// Check physical labels and row rounding independently from logical attachments.
fn check_physical_lines(text: &str, trace: &Trace) {
    let mut lines = text.lines();
    for i in 0..trace.driver_plans.len() {
        let header = lines
            .by_ref()
            .find(|line| line.contains(" — database plan"))
            .expect("missing plan outcome");
        let unavailable = header.contains(" — database plan unavailable: ");
        let Some(doc) = trace.documents.get(&i) else {
            assert!(unavailable, "provider failure missing from output");
            continue;
        };
        let ops = if doc.trim_start().starts_with('[') {
            operators::postgres(&operators::read_json(doc.as_bytes()).unwrap())
        } else {
            operators::mssql(doc)
        };
        // SQL Server can return an XML envelope without any executable operator.
        if ops.is_empty() {
            assert!(unavailable, "empty plan must be reported");
            continue;
        }
        assert!(header.ends_with(" — database plan"));
        for node in ops {
            let line = lines.next().expect("missing operator line");
            let (op, rows, roles) = node.display_evidence();
            let label = crate::output::escape_field(op);
            assert!(
                line.contains(&format!("{label}  {}", super::rows(rows))),
                "physical output differs"
            );
            for role in roles {
                assert!(
                    line.contains(&format!("{role}: ")),
                    "predicate role missing"
                );
            }
        }
    }
}

/// Separate propagated root labels from the independently attributed scan.
/// The raw estimated and executed trees must agree before reading the scan counter.
fn scan_observation(
    trace: &Trace,
    graph: &super::QueryStages,
    statement: usize,
    root: usize,
    execution: Option<&operators::Execution>,
    comparison: Option<&serde_json::Value>,
) -> Option<serde_json::Value> {
    use super::StageOperation::*;
    let mut boundary = root;
    // Projection and ordering above a boundary share its estimate.
    while matches!(graph.stages[boundary].operation, Project | Sort) {
        boundary = *graph.stages[boundary].inputs.first()?;
    }
    let kind = match graph.stages[boundary].operation {
        Limit(_) => "limit",
        Aggregate(_) => "aggregate",
        _ => return None,
    };
    let mut candidates = trace.attached.range((statement, 0)..(statement, boundary));
    let (&(_, id), &estimate) = candidates.next()?;
    assert!(candidates.next().is_none());
    let scope = match graph.stages[id].operation {
        Source(_) => "source",
        Filter(_) => "filter",
        SeparationFilter(_) => "separator",
        _ => panic!("unexpected scan target"),
    };
    let actual = execution.and_then(|e| e.scan_rows(estimate, comparison?));
    Some(
        json!({"boundary":kind,"scope":scope,"stage":id,"logical":trace.logical[id],"attached":estimate,"actual":actual}),
    )
}

/// Open independent display and reference transports to the configured test database.
async fn sessions(
    engine: &str,
) -> (
    DatabaseConnection,
    Credentials,
    DatabaseSession,
    reference::Reader,
) {
    let var = |key: &str| env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
    let options = ConnectionOptions {
        host: var("PLAN_HOST"),
        port: var("PLAN_PORT").parse().unwrap(),
        database: var("PLAN_DATABASE"),
        user: var("PLAN_USER"),
        socks5_proxy: None,
    };
    let conn = match engine {
        "postgres" => DatabaseConnection::Postgres(PostgresConnection {
            options,
            sslmode: PostgresSslMode::Disable,
            trust_ca_file: None,
        }),
        "mssql" => DatabaseConnection::MsSql(MsSqlConnection {
            options,
            trust_server_certificate: env::var_os("PLAN_TRUST_CERT").is_some(),
            trust_ca_file: None,
            dialect_level: None,
        }),
        _ => panic!("unsupported provider"),
    };
    let credentials = resolve_credentials(
        &conn,
        &Credentials::new(
            env::var("PGPASSWORD").ok(),
            env::var("MSSQL_PASSWORD").ok(),
            None,
        ),
    )
    .unwrap();
    let session = DatabaseSession::connect(
        &conn,
        &credentials,
        Limits {
            query_timeout: std::time::Duration::from_secs(360),
            ..Limits::default()
        },
    )
    .await
    .unwrap();
    let reference = reference::Reader::connect(&conn, &credentials).await;
    (conn, credentials, session, reference)
}

/// Cross-check an unrestricted aggregate input against a separately compiled projection.
#[tokio::test]
#[ignore = "executes two controlled reads on the PostgreSQL UNF test database"]
async fn unf_aggregate_scan() {
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let compile = |projection: &str| {
        let entry = corpus::CorpusEntry {
            source: "aggregate smoke".into(),
            text: format!("ВЫБРАТЬ {projection} КАК Число ИЗ Справочник.Номенклатура КАК Т"),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        (query.unwrap(), graph)
    };
    // Read the same population without the aggregate or a limiting consumer.
    let (projection, _) = compile("1");
    let expected = reference.actual(&projection.sql).await.unwrap().rows;
    let (aggregate, graph) = compile("КОЛИЧЕСТВО(*)");
    let plain = capture(&mut session, &aggregate, &graph, false).await;
    let flagged = capture(&mut session, &aggregate, &graph, true).await;
    assert_eq!(plain.logical, flagged.logical);
    let root = graph.roots[0].1;
    let actual = reference.actual(&aggregate.sql).await.unwrap();
    let comparison = operators::compare(&flagged.documents[&0], Some(&actual));
    let scan =
        scan_observation(&flagged, &graph, 0, root, Some(&actual), Some(&comparison)).unwrap();
    // Require a genuine multirow input so a mistaken root attachment fails.
    assert!(expected > 1.);
    assert_eq!(actual.rows, 1.);
    assert_eq!(plain.logical[root], Some(1.));
    assert_eq!(scan["actual"], expected);
    eprintln!("aggregate input {scan}");
    session.close().await.unwrap();
}

/// Require an explicit target and credentials outside the test binary.
#[tokio::test]
#[ignore = "can persist statistics and executes compiled reads on a named disposable database"]
async fn paired_roots() {
    let var = |key: &str| env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
    let engine = var("PLAN_ENGINE");
    let (name, count, hash) = INPUTS
        .into_iter()
        .find(|x| x.0 == var("PLAN_CORPUS"))
        .unwrap();
    assert!(
        providers(name).contains(&engine.as_str()),
        "unsupported provider and corpus pair"
    );
    let text = input(name, count, hash);
    let (conn, credentials, mut session, mut reference) = sessions(&engine).await;
    let mut context = reference.context().await;
    let initial = reference.snapshot().await;
    let build = snapshot::build_identity();
    context["state"] = initial.clone();
    context["year_offset"] = match session.dialect() {
        DatabaseDialect::Postgres => json!(0),
        DatabaseDialect::MsSql { backend } => json!(backend.year_offset()),
    };
    context["access"] = json!("corpus bindings without added restrictions");
    context["cache"] = json!("existing caches, no reset");
    context["login"] = json!(digest(var("PLAN_USER")));
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    // Measure whether this deployment shares the same metadata identities.
    let fixture =
        crate::separator_test_support::demo_resolved_at(&super::plan_corpus::root(name)).snapshot;
    let ids = snapshot
        .objects()
        .iter()
        .map(|o| &o.guid)
        .collect::<std::collections::HashSet<_>>();
    let tables = fixture
        .objects()
        .iter()
        .filter(|o| o.physical_table.is_some())
        .collect::<Vec<_>>();
    context["fixture_tables"] = json!(tables.len());
    context["matching_guids"] = json!(tables.iter().filter(|o| ids.contains(&o.guid)).count());
    context["live_objects"] = json!(ids.len());
    eprintln!("{engine} {name} {context}");
    // Only create a new ledger so an interrupted rerun cannot destroy previous evidence.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plan-quality");
    fs::create_dir_all(&dir).unwrap();
    let stem = format!(
        "{engine}-{name}-{}",
        var("PLAN_RUN").parse::<u32>().unwrap()
    );
    let mut out = fs::File::create_new(dir.join(format!("{stem}.jsonl"))).unwrap();
    let reverse = env::var_os("PLAN_REVERSE").is_some();
    let limit = env::var("PLAN_LIMIT").map_or(count, |s| s.parse().unwrap());
    // Isolate one regression without renumbering its original corpus position.
    let only = env::var("PLAN_LINE")
        .ok()
        .map(|value| value.parse::<usize>().unwrap());
    assert!(only.is_none_or(|line| (1..=limit.min(count)).contains(&line)));
    for (index, line) in text.lines().take(limit).enumerate() {
        if only.is_some_and(|line| line != index + 1) {
            continue;
        }
        let entry = corpus::CorpusEntry::read(line);
        let mut record =
            json!({"engine":engine,"corpus":name,"line":index+1,"sha256":hash,"context":context});
        // Hash the full recorded input, including typed parameters and source grouping.
        record["case"] = json!(digest(line));
        record["source_hash"] = json!(digest(&entry.source));
        record["bindings"] = json!(digest(format!("{:?}", corpus::options(&entry, &snapshot))));
        let compile = || match session.dialect() {
            DatabaseDialect::Postgres => prepare(PostgresBackend, &snapshot, &entry),
            DatabaseDialect::MsSql { backend } => prepare(backend, &snapshot, &entry),
        };
        // Exercise independent compilation for each mode and compare the entire graph.
        match (compile(), compile()) {
            (Err(a), Err(b)) => {
                assert_eq!(a.kind(), b.kind());
                record["status"] = json!(format!("{:?}", a.kind()));
            }
            (Ok((query, graph)), Ok((other, second))) => {
                assert!(graph == second, "different stage graphs");
                let statements = |q: &Option<super::CompiledQuery>| {
                    q.iter()
                        .flat_map(|q| {
                            std::iter::once(&q.sql).chain(q.nested.iter().map(|n| &n.sql))
                        })
                        .map(digest)
                        .collect::<Vec<_>>()
                };
                assert_eq!(statements(&query), statements(&other));
                record["graph"] = json!(digest(format!("{graph:?}")));
                let (plain, flagged) = if reverse {
                    let flagged = capture_batch(&mut session, other.as_ref(), &second, true).await;
                    (
                        capture_batch(&mut session, query.as_ref(), &graph, false).await,
                        flagged,
                    )
                } else {
                    let plain = capture_batch(&mut session, query.as_ref(), &graph, false).await;
                    (
                        plain,
                        capture_batch(&mut session, other.as_ref(), &second, true).await,
                    )
                };
                record["trace"] = json!([evidence(&plain), evidence(&flagged)]);
                record["maintenance"] = json!([plain.maintenance, flagged.maintenance]);
                record["statistics_warnings"] = json!([plain.warnings, flagged.warnings]);
                assert_eq!(plain.logical, flagged.logical);
                assert_eq!(plain.basis, flagged.basis);
                let Some(query) = query else {
                    record["status"] = json!("no_sql");
                    writeln!(out, "{record}").unwrap();
                    assert!(!session.is_dead());
                    continue;
                };
                let mut results = vec![];
                // Pair roots only when the compiler guarantees equivalent result rows.
                for (i, sql) in std::iter::once(&query.sql)
                    .chain(query.nested.iter().map(|n| &n.sql))
                    .enumerate()
                {
                    let root = if i == 0 {
                        graph.roots.last()
                    } else {
                        graph.nested.get(i - 1)
                    };
                    let Some((label, id)) = root.filter(|_| query.forbidden_row_column.is_none())
                    else {
                        results.push(json!({"status":"ambiguous"}));
                        continue;
                    };
                    assert_eq!(flagged.driver_plans[i], digest(sql));
                    let actual = reference.actual(sql).await;
                    // Do not reuse a TDS transport after partial results or failed cleanup.
                    if matches!(reference, reference::Reader::Closed) {
                        reference = reference::Reader::connect(&conn, &credentials).await;
                    }
                    let native = flagged
                        .documents
                        .get(&i)
                        .and_then(|doc| operators::estimate(doc));
                    // Separate native decoder fidelity from estimated versus runtime shape.
                    let operators = flagged
                        .documents
                        .get(&i)
                        .map(|doc| operators::compare(doc, actual.as_ref().ok()));
                    let scan = scan_observation(
                        &flagged,
                        &graph,
                        i,
                        *id,
                        actual.as_ref().ok(),
                        operators.as_ref(),
                    );
                    let attached = flagged.attached.get(&(i, *id)).copied();
                    results.push(json!({
                        "sql":digest(sql), "scan":scan, "statement":i, "label_hash":digest(label), "stage":id,
                        "basis":plain.basis[*id], "logical":plain.logical[*id],
                        "attached":attached, "native":native, "actual":actual.as_ref().ok().map(|a|a.rows), "operators":operators,
                        "error":actual.as_ref().err(), "document":flagged.documents.contains_key(&i)
                    }));
                }
                record["status"] = json!("compiled");
                record["roots"] = json!(results);
            }
            _ => panic!("compiler outcomes differ"),
        }
        writeln!(out, "{record}").unwrap();
        assert!(!session.is_dead(), "lost session at line {}", index + 1);
    }
    // A missing completion record or a change to the observed state disqualifies a pair.
    let final_state = reference.snapshot().await;
    let mut receipt = fs::File::create_new(dir.join(format!("{stem}.state.json"))).unwrap();
    let checksum = digest(fs::read(dir.join(format!("{stem}.jsonl"))).unwrap());
    let summary = json!({"before":initial,"after":final_state,"build":build,"reverse":reverse,"ledger":checksum});
    writeln!(receipt, "{summary}").unwrap();
    assert_eq!(initial, final_state, "database drift during replay");
    session.close().await.unwrap();
}

/// Check equivalent duplicate elimination and grouping on the same composite key.
#[tokio::test]
#[ignore = "executes two controlled reads on the PostgreSQL UNF test database"]
async fn unf_reference_groups() {
    // Limit this control to the fixture with measured composite reference statistics.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let mut observations = vec![];
    for (modifier, group) in [("РАЗЛИЧНЫЕ", ""), ("", "СГРУППИРОВАТЬ ПО Т.Таблица")]
    {
        // Use the ordinary compilation and display paths for both surface forms.
        let entry = corpus::CorpusEntry {
            source: "reference groups".into(),
            text: format!(
                "ВЫБРАТЬ {modifier} Т.Таблица ИЗ РегистрСведений.ТаблицыГруппДоступа КАК Т {group}"
            ),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        let root = graph.roots[0].1;
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        assert_eq!(plain.logical, flagged.logical);

        // Compare unrounded estimates with the separate execution reader.
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        let estimate = plain.logical[root].expect("missing composite group estimate");
        let optimizer = flagged.attached[&(0, root)];
        assert_eq!(Some(optimizer), operators::estimate(&flagged.documents[&0]));
        eprintln!("reference groups logical={estimate} optimizer={optimizer} actual={actual}");
        assert!(actual > 1.);
        assert_eq!(estimate.round(), actual);
        observations.push((estimate, actual));
    }
    // Both statements should estimate and emit the same number of groups.
    assert_eq!(observations[0], observations[1]);
    session.close().await.unwrap();
}

/// Check a many-to-one lookup against a separate read of the preserved population.
#[tokio::test]
#[ignore = "executes a parent lookup and a direct read on the PostgreSQL UNF test database"]
async fn unf_unique_parent_lookup() {
    // Restrict the control to the UNF fixture with a separator and reference key.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let compile = |text: &str| {
        let entry = corpus::CorpusEntry {
            source: "unique parent lookup".into(),
            text: text.into(),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        (query.unwrap(), graph)
    };

    // Project the matched name so that the optimizer must perform the lookup.
    let (base, _) = compile("ВЫБРАТЬ Т.Ссылка ИЗ Справочник.ПоказателиБизнеса КАК Т");
    let (lookup, graph) = compile(
        "ВЫБРАТЬ Т.Ссылка, Р.Наименование КАК ИмяРодителя
         ИЗ Справочник.ПоказателиБизнеса КАК Т
         ЛЕВОЕ СОЕДИНЕНИЕ Справочник.ПоказателиБизнеса КАК Р ПО Т.Родитель = Р.Ссылка",
    );
    let plain = capture(&mut session, &lookup, &graph, false).await;
    let flagged = capture(&mut session, &lookup, &graph, true).await;
    let root = graph.roots[0].1;
    assert_eq!(plain.logical, flagged.logical);
    assert_eq!(
        plain.basis[root],
        super::basis_label(open_sdbl_plan::EstimateBasis::PreservedJoin)
    );

    // Verify both cardinality preservation and the independent estimated-plan reading.
    let expected = reference.actual(&base.sql).await.unwrap().rows;
    let actual = reference.actual(&lookup.sql).await.unwrap().rows;
    let optimizer = flagged.attached[&(0, root)];
    assert!(expected > 1.);
    assert_eq!(actual, expected);
    assert_eq!(plain.logical[root], Some(expected));
    assert_eq!(Some(optimizer), operators::estimate(&flagged.documents[&0]));
    eprintln!(
        "parent lookup base={expected} logical={:?} optimizer={optimizer} actual={actual}",
        plain.logical[root]
    );
    session.close().await.unwrap();
}

/// Isolate the effect of retaining one dimension versus all order dimensions.
#[tokio::test]
#[ignore = "executes controlled register reads on the PostgreSQL UNF test database"]
async fn unf_movement_groups() {
    // Use the same movement relation and separator settings for every projection.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let mut previous = 0.;
    for (fields, dimensions) in [
        ("Т.Номенклатура", 1),
        ("Т.Номенклатура, Т.ЗаказПоставщику", 2),
        (
            "Т.Номенклатура, Т.ЗаказПоставщику, Т.Организация, Т.Характеристика",
            4,
        ),
    ] {
        // The compiler must keep each selected dimension and the hidden mandatory filters.
        let entry = corpus::CorpusEntry {
            source: "order movement groups".into(),
            text: format!("ВЫБРАТЬ {fields} ИЗ РегистрНакопления.ЗаказыПоставщикам.Обороты КАК Т"),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        let open_sdbl::query::analysis::StageOperation::Source(source) = &graph.stages[0].operation
        else {
            unreachable!()
        };
        let groups = source.movement_groups.as_ref().unwrap();
        assert_eq!(groups.dimensions.len(), dimensions);
        assert_eq!(groups.equalities.len(), 2);

        // Independently verify the provider estimate and compare against emitted groups.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let root = graph.roots[0].1;
        let logical = plain.logical[root].expect("expected movement statistics");
        let optimizer = flagged.attached[&(0, root)];
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        assert_eq!(plain.logical, flagged.logical);
        assert_eq!(Some(optimizer), operators::estimate(&flagged.documents[&0]));
        eprintln!(
            "dimensions={dimensions} logical={logical} optimizer={optimizer} actual={actual}"
        );
        assert!(actual >= previous && actual > 1.);
        // The authorized fixture can populate joint diversity on this first call.
        assert_eq!(logical.round(), actual);
        assert_eq!(flagged.maintenance, 0);
        previous = actual;
    }
    session.close().await.unwrap();
}

/// Check how changing the explicit periodicity changes counts for one register.
#[tokio::test]
#[ignore = "executes recorder and record reads on the PostgreSQL UNF test database"]
async fn unf_periodic_movements() {
    use open_sdbl_plan::EstimateBasis;
    // Keep the projection constant so only the retained grouping keys differ.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let mut counts = vec![];
    for (period, basis) in [
        ("Регистратор", EstimateBasis::MovementJoint),
        ("Запись", EstimateBasis::MovementUnique),
    ] {
        let entry = corpus::CorpusEntry {
            source: "periodic movement grouping".into(),
            text: format!(
                "ВЫБРАТЬ Т.Регистратор ИЗ РегистрНакопления.ДенежныеСредстваВКассахККМ.Обороты(,,{period},) КАК Т"
            ),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        let root = graph.roots[0].1;
        // Score the two modes against a separate execution and check the statistical basis.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let logical = plain.logical[root].expect("missing movement estimate");
        let optimizer = flagged.attached[&(0, root)];
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        eprintln!("{period} logical={logical} optimizer={optimizer} actual={actual}");
        assert_eq!(plain.basis[root], super::basis_label(basis));
        assert_eq!(plain.logical, flagged.logical);
        assert_eq!(Some(optimizer), operators::estimate(&flagged.documents[&0]));
        assert_eq!(logical.round(), actual);
        counts.push(actual);
    }
    // Require at least one multi-line recorder on this fixture.
    assert!(counts[1] > counts[0] && counts[0] > 1.);
    session.close().await.unwrap();
}

/// Verify same-command visibility and a maintenance-free second explain.
#[tokio::test]
#[ignore = "can persist optimizer statistics on the configured demo database"]
async fn demo_collect_statistics() {
    // Use two physical numeric fields available on both test deployments.
    let engine = env::var("PLAN_ENGINE").unwrap();
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "demo");
    let (_, _, mut session, _) = sessions(&engine).await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let entry = corpus::CorpusEntry {
        source: "statistics collection".into(),
        text: "ВЫБРАТЬ Т.НомерСеанса ИЗ РегистрСведений.ЗамерыВремени КАК Т ГДЕ Т.НомерСеанса = 1 И Т.ВесЗамера = 1".into(),
        parameters: vec![],
        beyond_fixture: false,
    };
    let (query, graph) = match session.dialect() {
        DatabaseDialect::Postgres => prepare(PostgresBackend, &snapshot, &entry),
        DatabaseDialect::MsSql { backend } => prepare(backend, &snapshot, &entry),
    }
    .unwrap();
    let query = query.unwrap();
    // Alternate modes without executing the compiled query.
    let first = capture(&mut session, &query, &graph, true).await;
    let second = capture(&mut session, &query, &graph, false).await;
    eprintln!(
        "first={} repeat={} warnings={}/{}",
        first.maintenance, second.maintenance, first.warnings, second.warnings
    );
    assert_eq!(first.logical, second.logical);
    assert_eq!(
        (first.warnings, second.warnings, second.maintenance),
        (0, 0, 0)
    );
    let (catalog, errors) = session.plan_statistics(&graph).await;
    assert!(errors.is_empty());
    // An empty register has no distribution even after a successful ANALYZE.
    assert_eq!(catalog.len(), 1);
    let facts = catalog.values().next().unwrap();
    assert!(
        facts.rows == Some(0.) || !facts.joint_distinct.is_empty(),
        "{facts:?}"
    );
    session.close().await.unwrap();
}

/// Check an optional Boolean guard in conjunction with a mandatory deletion filter.
#[tokio::test]
#[ignore = "executes controlled reads and may persist statistics on PostgreSQL demo"]
async fn demo_boolean_guard() {
    // Limit this check to the demo fixture with a measured nonempty folder catalog.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "demo");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    for binding in ["B1", "B0", ""] {
        // An omitted binding in the corpus is explicitly supplied as SQL NULL.
        let entry = corpus::CorpusEntry {
            source: "optional deletion filter".into(),
            text: "ВЫБРАТЬ Т.Ссылка ИЗ Справочник.ПапкиФорума КАК Т ГДЕ (&Все ИЛИ Т.ПометкаУдаления) И НЕ Т.ПометкаУдаления".into(),
            parameters: if binding.is_empty() { vec![] } else { vec![("Все".into(), binding.into())] },
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        // Compare both modes against a separate execution with identical bindings.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let root = graph.roots[0].1;
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        eprintln!(
            "binding={binding:?} logical={:?} actual={actual}",
            plain.logical[root]
        );
        assert_eq!(plain.logical, flagged.logical);
        assert_eq!(plain.logical[root], Some(actual));
        assert_eq!(actual > 0., binding == "B1");
    }
    session.close().await.unwrap();
}

/// Check section membership separately from the owner count on demo line 203's catalog.
#[tokio::test]
#[ignore = "executes controlled reads and may persist statistics on PostgreSQL demo"]
async fn demo_section_owners() {
    // Limit this control to the fixture with more commands than navigation blocks.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "demo");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let mut full_counts = BTreeMap::<Vec<u8>, usize>::new();
    for limit in ["", "ПЕРВЫЕ 1"] {
        let entry = corpus::CorpusEntry {
            source: "section owner coverage".into(),
            text: format!(
                "ВЫБРАТЬ {limit} Т.Ссылка, Т.Команды.* ИЗ Справочник.БлокиНавигации КАК Т УПОРЯДОЧИТЬ ПО Т.Ссылка"
            ),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        assert_eq!(query.nested.len(), 1);

        // The two providers of estimates must refer to the same nested statement.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let section = graph.nested[0].1;
        assert_eq!(plain.logical, flagged.logical);
        assert_eq!(
            operators::estimate(&flagged.documents[&1]),
            flagged.attached.get(&(1, section)).copied()
        );

        // Execute only through the separate reference session, including the owner subquery.
        let owner_rows = reference.actual(&query.sql).await.unwrap().rows;
        let section_rows = reference.actual(&query.nested[0].sql).await.unwrap().rows;
        eprintln!(
            "owners={owner_rows} section={section_rows} logical={:?} attached={:?}",
            plain.logical[section],
            flagged.attached.get(&(1, section))
        );
        // Independently check membership and completeness, retaining no row data on disk.
        let reference::Reader::Pg(client) = &reference else {
            unreachable!()
        };
        let nested = &query.nested[0];
        let owners = client.query(&query.sql, &[]).await.unwrap();
        let lines = client.query(&nested.sql, &[]).await.unwrap();
        assert_eq!(lines.len() as f64, section_rows);
        if limit.is_empty() {
            for line in &lines {
                *full_counts.entry(line.get(nested.key_column)).or_default() += 1;
            }
            assert!(section_rows > owner_rows && owner_rows > 1.);
            assert_eq!(plain.logical[section], Some(section_rows));
        } else {
            assert_eq!(owner_rows, 1.);
            let key: &[u8] = owners[0].get(nested.owner_column);
            assert!(
                lines
                    .iter()
                    .all(|line| line.get::<_, &[u8]>(nested.key_column) == key)
            );
            assert_eq!(
                lines.len(),
                full_counts.get(key).copied().unwrap_or_default()
            );
            assert_eq!(plain.logical[section], None);
        }
    }
    session.close().await.unwrap();
}

/// Check the two standard flag encodings against independent reads of a populated catalog.
#[tokio::test]
#[ignore = "executes controlled reads and may persist statistics on PostgreSQL demo"]
async fn demo_computed_flags() {
    // Keep the control separate from the pinned query ledger.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "demo");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let mut counts = Vec::new();
    for condition in [
        "Т.ЭтоГруппа",
        "НЕ Т.ЭтоГруппа",
        "Т.Предопределенный",
        "НЕ Т.Предопределенный",
        "Т.Предопределенный И НЕ Т.Предопределенный",
    ] {
        let entry = corpus::CorpusEntry {
            source: "computed flag control".into(),
            text: format!("ВЫБРАТЬ Т.Ссылка ИЗ Справочник.Контрагенты КАК Т ГДЕ {condition}"),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        // Compare both estimates with the rows returned by the independent client.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let root = graph.roots[0].1;
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        let logical = plain.logical[root].expect("expected flag statistics");
        let attached = flagged.attached[&(0, root)];
        eprintln!("{condition} logical={logical} attached={attached} actual={actual}");
        assert_eq!(plain.logical, flagged.logical);
        counts.push((logical, actual));
    }
    // Both flags partition this non-null fixture. Opposite tests cannot select a row.
    assert!(counts[1].1 > 0.);
    assert_eq!(counts[0].1 + counts[1].1, counts[2].1 + counts[3].1);
    assert_eq!(counts[4], (0., 0.));
    for (logical, actual) in counts {
        assert_eq!(logical.round(), actual);
    }
    session.close().await.unwrap();
}

/// Compare metadata predicates before TOP 1 can hide estimation error.
#[tokio::test]
#[ignore = "executes unlimited reads and may persist statistics on PostgreSQL UNF"]
async fn unf_metadata_values() {
    // Restrict this independent control to the pinned single-query UNF probes.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (name, count, hash) = INPUTS.into_iter().find(|x| x.0 == "unf").unwrap();
    let corpus = input(name, count, hash);
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    for line in [233, 236, 237, 238, 239, 240, 241] {
        let mut entry = corpus::CorpusEntry::read(corpus.lines().nth(line - 1).unwrap());
        // Remove only the pinned limit and preserve all other clauses and bindings.
        let (prefix, rest) = entry.text.split_once("ПЕРВЫЕ 1").unwrap();
        assert_eq!(prefix.trim(), "ВЫБРАТЬ");
        entry.text = format!("{prefix}{rest}");
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        // Compare both readings to an independent execution of the full selection.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let root = graph.roots[0].1;
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        let attached = flagged.attached[&(0, root)];
        eprintln!(
            "line={line} logical={:?} attached={attached} actual={actual}",
            plain.logical[root]
        );
        assert_eq!(plain.logical, flagged.logical);
        // Preserve the measured fixture's empty cases and its one-row error on line 238.
        assert_eq!(actual == 0., matches!(line, 233 | 237 | 240));
        let logical = plain.logical[root].expect("expected reference statistics");
        assert!(
            logical >= 0. && (logical - actual).abs() <= 1.,
            "line {line}"
        );
    }
    session.close().await.unwrap();
}

/// Check bounded and unbounded register lookups against an independent execution.
#[tokio::test]
#[ignore = "executes controlled reads and may persist statistics on PostgreSQL demo"]
async fn demo_slice_lookup() {
    // Limit this control to the two pinned queries over the same register.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "demo");
    let (name, count, hash) = INPUTS.into_iter().find(|x| x.0 == "demo").unwrap();
    let corpus = input(name, count, hash);
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    for line in [116, 199] {
        let entry = corpus::CorpusEntry::read(corpus.lines().nth(line - 1).unwrap());
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        // Compare both modes against the complete join result.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let root = graph.roots[0].1;
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        eprintln!(
            "line={line} logical={:?} attached={} actual={actual}",
            plain.logical[root],
            flagged.attached[&(0, root)]
        );
        assert_eq!(plain.logical, flagged.logical);
        // Empty register statistics preserve the left population without proving uniqueness.
        assert_eq!(plain.logical[root], Some(actual));
        assert_eq!(plain.basis[root], "outer join, slice estimated empty");
        assert!(actual > 0.);
    }
    session.close().await.unwrap();
}

/// Check a populated register independently of the empty demo lookups.
#[tokio::test]
#[ignore = "executes controlled reads and may persist statistics on PostgreSQL UNF"]
async fn unf_slice_lookup() {
    // Use the small periodic register from UNF line 590 without its time bound.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    let compile = |text: &str| {
        let entry = corpus::CorpusEntry {
            source: "register ranking control".into(),
            text: text.into(),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        (query.unwrap(), graph)
    };
    // Measure both inputs separately so an empty lookup cannot pass this control.
    let (base, _) = compile("ВЫБРАТЬ Т.Значение ИЗ РегистрСведений.МРОТ КАК Т");
    let base_rows = reference.actual(&base.sql).await.unwrap().rows;
    assert!(base_rows > 0.);
    for method in ["СрезПервых", "СрезПоследних"] {
        let relation = format!("РегистрСведений.МРОТ.{method}() КАК С");
        let (slice, _) = compile(&format!("ВЫБРАТЬ С.Значение ИЗ {relation}"));
        let slice_rows = reference.actual(&slice.sql).await.unwrap().rows;
        // An unconditional match exposes every rank-one tie in the result.
        let (query, graph) = compile(&format!(
            "ВЫБРАТЬ Т.Значение КАК Исходное, С.Значение КАК Крайнее ИЗ РегистрСведений.МРОТ КАК Т ЛЕВОЕ СОЕДИНЕНИЕ {relation} ПО ИСТИНА"
        ));
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let root = graph.roots[0].1;
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        eprintln!(
            "{method} base={base_rows} slice={slice_rows} logical={:?} basis={} attached={} actual={actual}",
            plain.logical[root],
            plain.basis[root],
            flagged.attached[&(0, root)]
        );
        assert_eq!(plain.logical, flagged.logical);
        assert_eq!(slice_rows, 1.);
        assert_eq!(base_rows, actual);
        assert_eq!(plain.logical[root], Some(actual));
    }
    session.close().await.unwrap();
}

/// Check broad register projections against the independent execution reader.
#[tokio::test]
#[ignore = "executes movement reads and may persist statistics on PostgreSQL UNF"]
async fn unf_wide_movements() {
    // Limit this control to the pinned movement statements.
    assert_eq!(env::var("PLAN_ENGINE").unwrap(), "postgres");
    assert_eq!(env::var("PLAN_CORPUS").unwrap(), "unf");
    let (name, count, hash) = INPUTS.into_iter().find(|x| x.0 == "unf").unwrap();
    let corpus = input(name, count, hash);
    let (_, _, mut session, mut reference) = sessions("postgres").await;
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    for line in [48, 119, 424, 429, 468] {
        let entry = corpus::CorpusEntry::read(corpus.lines().nth(line - 1).unwrap());
        let (query, graph) = prepare(PostgresBackend, &snapshot, &entry).unwrap();
        let query = query.unwrap();
        // Measure the entire grouping without rewriting the projection.
        let plain = capture(&mut session, &query, &graph, false).await;
        let flagged = capture(&mut session, &query, &graph, true).await;
        let root = graph.roots[0].1;
        let actual = reference.actual(&query.sql).await.unwrap().rows;
        eprintln!(
            "line={line} logical={:?} basis={} attached={} actual={actual}",
            plain.logical[root],
            plain.basis[root],
            flagged.attached[&(0, root)]
        );
        assert_eq!(plain.logical, flagged.logical);
        // A UNION ALL control exercises the guard for projected calendar levels.
        if line == 429 {
            assert_eq!(plain.logical[root], Some(actual));
            assert!(
                plain
                    .basis
                    .iter()
                    .any(|label| label.contains("independent dimensions"))
            );
            assert_eq!(flagged.maintenance, 0);
            continue;
        }
        // A sampled joint count may differ from the execution cardinality.
        assert!(plain.logical[root].is_some_and(|rows| rows.is_finite() && rows > 0.));
        assert!(plain.basis[root].contains("constant columns"));
        assert_eq!(plain.basis, flagged.basis);
        // The second command must reuse the catalog populated by the first.
        assert_eq!(
            (plain.warnings, flagged.warnings, flagged.maintenance),
            (0, 0, 0)
        );
        assert!(actual > 0.);
    }
    session.close().await.unwrap();
}

/// SQL Server demo line 17 returns XML but no RelOp. Preserve its place before the next plan.
#[test]
fn empty_showplan_does_not_consume_the_following_statement() {
    let trace=Trace{
        driver_plans:vec!["first".into(),"second".into()],
        documents:BTreeMap::from([
            (0,r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan"><QueryPlan/></ShowPlanXML>"#.into()),
            (1, r#"<QueryPlan><RelOp PhysicalOp="Table Scan" EstimateRows="1"/></QueryPlan>"#.into())
        ]),
        ..Trace::default()
    };
    check_physical_lines(
        "Main — database plan unavailable: missing Showplan operator\nSection — database plan\n└─ Table Scan  ~1 rows",
        &trace,
    );
}
