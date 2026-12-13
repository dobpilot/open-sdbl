//! Frozen, sanitized statement outcomes. Never export SQL, bindings or terminal text.
use super::{matrix, replay, summarize};
use serde_json::{Value, json};
use std::{fs, path::Path};

/// Compact per-case evidence for offline review and live acceptance.
pub(super) fn project(case: &Value) -> Value {
    // Whitelist fields so adding a private diagnostic cannot leak it into a fixture.
    let mut row = json!({"line":case["line"],"case":case["case"],"status":case["status"]});
    if let Some(roots) = case["roots"].as_array() {
        row["roots"] = Value::Array(
            roots
                .iter()
                .map(|r| {
                    let mut item = json!({});
                    for key in [
                        "stage", "logical", "actual", "attached", "native", "error", "status",
                        "basis", "sql",
                    ] {
                        if !r[key].is_null() {
                            item[key] = r[key].clone();
                        }
                    }
                    item
                })
                .collect(),
        );
    }
    row
}

/// Keep the thresholds tied to the measured statement population and source split.
fn metrics(cases: &[Value]) -> Value {
    let roots = cases
        .iter()
        .enumerate()
        .flat_map(|(line, case)| {
            case["roots"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .filter(|(_, r)| r["actual"].is_number())
                .map(move |(i, r)| (line + 1, i, r))
        })
        .collect::<Vec<_>>();
    let mut result = json!({"cases":cases.len(),"measured":roots.len()});
    for field in ["logical", "attached", "native"] {
        let scores = summarize(&roots, field);
        for key in [
            "known",
            "nonempty_known",
            "false_zero",
            "missed_zero",
            "q95",
            "max",
        ] {
            result[field][key] = scores[key].clone();
        }
    }
    result
}

/// Freeze both coverage and tails. A smaller denominator cannot improve a score.
fn check_scores(reference: &Value, candidate: &Value) {
    for k in ["cases", "measured"] {
        assert_eq!(reference[k], candidate[k]);
    }
    for field in ["logical", "attached", "native"] {
        for key in ["known", "nonempty_known"] {
            assert!(
                candidate[field][key].as_u64().unwrap() >= reference[field][key].as_u64().unwrap(),
                "lost {field} {key}"
            );
        }
        for key in ["false_zero", "missed_zero", "q95", "max"] {
            let number = |v: &Value| v[field][key].as_f64().unwrap();
            assert!(
                number(candidate) <= number(reference) * (1. + 1e-12),
                "worse {field} {key}"
            );
        }
    }
}

/// Refuse lost statements, unreviewed output changes or losses hidden by a coverage gain.
fn check_population(old: &[Value], new: &[Value]) {
    assert_eq!(old.len(), new.len());
    for (a, b) in old.iter().zip(new) {
        for key in ["line", "case", "status"] {
            assert_eq!(a[key], b[key]);
        }
        if let Some(roots) = a["roots"].as_array() {
            let other = b["roots"].as_array().unwrap();
            assert_eq!(roots.len(), other.len());
            for (x, y) in roots.iter().zip(other) {
                for key in ["actual", "status", "error", "sql"] {
                    assert_eq!(x[key], y[key], "review changed {key} at line {}", a["line"]);
                }
                assert!(!x["logical"].is_number() || y["logical"].is_number());
                assert_eq!(y["attached"], y["native"]);
            }
        }
    }
}

/// Load a complete ledger and validate it against both the corpus and the reviewed digest.
pub(super) fn gate(engine: &str, name: &str, candidate: Option<&[Value]>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/quality");
    let id = format!("{engine}-{name}");
    let baseline: Value =
        serde_json::from_slice(&fs::read(dir.join("thresholds.json")).unwrap()).unwrap();
    let text = fs::read_to_string(dir.join(format!("{id}.jsonl"))).unwrap();
    let corpus = fs::read_to_string(
        dir.join("../../../../../tests/fixtures")
            .join(name)
            .join("corpus.jsonl"),
    )
    .unwrap();
    let (_, count, hash) = matrix::INPUTS.into_iter().find(|x| x.0 == name).unwrap();
    assert_eq!(replay::digest(&corpus), hash);
    assert_eq!(replay::digest(&text), baseline[&id]["digest"]);
    let rows = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), count);
    let mut holdout = vec![];
    for (i, (line, row)) in corpus.lines().zip(&rows).enumerate() {
        assert_eq!(row["line"], i + 1);
        assert_eq!(row["case"], replay::digest(line));
        let input: Value = serde_json::from_str(line).unwrap();
        if replay::digest(input["source"].as_str().unwrap()).starts_with(['0', '1', '2']) {
            holdout.push(i);
        }
    }
    let subset = |data: &[Value]| holdout.iter().map(|&i| data[i].clone()).collect::<Vec<_>>();
    let reference = metrics(&rows);
    assert_eq!(reference, baseline[&id]["scores"]);
    let data = candidate
        .map(|cases| cases.iter().map(project).collect::<Vec<_>>())
        .unwrap_or_else(|| rows.clone());
    check_population(&rows, &data);
    check_scores(&reference, &metrics(&data));
    check_scores(&metrics(&subset(&rows)), &metrics(&subset(&data)));
}

/// Archive only a new local candidate for review. Never rewrite a checked-in fixture.
pub(super) fn archive(dir: &Path, id: &str, cases: &[Value]) -> Value {
    use std::io::Write;
    let rows = cases.iter().map(project).collect::<Vec<_>>();
    let mut text = String::new();
    for row in &rows {
        text.push_str(&row.to_string());
        text.push('\n');
    }
    fs::File::create_new(dir.join(format!("{id}.jsonl")))
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    json!({"scores":metrics(&rows),"digest":replay::digest(&text)})
}

/// Replay all four pinned deployments even without credentials.
#[test]
fn reviewed_baseline() {
    for (name, _, _) in matrix::INPUTS {
        for engine in matrix::providers(name) {
            gate(engine, name, None);
        }
    }
}

/// A changed result must not silently enter the same denominator.
#[test]
#[should_panic(expected = "review changed actual")]
fn reject_swapped_results() {
    check_population(
        &[json!({"roots":[{"actual":2}]})],
        &[json!({"roots":[{"actual":3}]})],
    );
}
