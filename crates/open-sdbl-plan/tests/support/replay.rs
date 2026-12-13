//! Evidence checks shared by report generation and offline regression replay.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

/// Digest private input without emitting source values.
pub(super) fn digest(text: &str) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for b in Sha256::digest(text.as_bytes()) {
        write!(result, "{b:02x}").unwrap();
    }
    result
}

/// Reject a partial write, changed ledger or drift detected by the live observer.
pub(super) fn receipt(path: &Path, text: &str, context: &Value) -> Value {
    let v: Value =
        serde_json::from_slice(&fs::read(path.with_extension("state.json")).unwrap()).unwrap();
    assert_eq!(v["ledger"], digest(text));
    assert_eq!(v["before"], v["after"]);
    assert_eq!(v["before"], context["state"]);
    for key in ["schema", "indexes", "statistics", "session", "data"] {
        assert!(!v["before"][key].is_null());
    }
    assert_eq!(v["reverse"], false);
    v["build"].clone()
}

/// Classify the full token stream, ignoring text inside comments and literals.
fn family(text: &str) -> &'static str {
    use open_sdbl::{Keyword::*, TokenKind};
    let Ok(tokens) = open_sdbl::tokenize(text) else {
        return "lexical_error";
    };
    let has = |k| tokens.iter().any(|t| t.kind == TokenKind::Keyword(k));
    // Use mutually exclusive buckets so totals reconcile with the full inventory.
    if has(Into) {
        "placement"
    } else if has(Union) {
        "union"
    } else if [
        Balance,
        Turnovers,
        BalanceAndTurnovers,
        SliceFirst,
        SliceLast,
        DrCrTurnovers,
    ]
    .into_iter()
    .any(has)
    {
        "virtual"
    } else if has(Join) {
        "join"
    } else if [Group, Distinct, Count, Sum, Avg, Min, Max]
        .into_iter()
        .any(has)
    {
        "group"
    } else if has(Top) {
        "limit"
    } else if has(Where) {
        "filter"
    } else {
        "projection"
    }
}

/// Check the command trace against statement identities before counting coverage.
pub(super) fn trace(case: &Value) {
    if !matches!(case["status"].as_str(), Some("compiled" | "no_sql")) {
        assert!(case["trace"].is_null() && case["roots"].is_null());
        return;
    }
    let [plain, flagged] = case["trace"].as_array().unwrap().as_slice() else {
        panic!("missing mode")
    };
    assert_eq!(plain["plans"], json!([]));
    assert_eq!(plain["fallbacks"], 0);
    assert_eq!(plain["stages"], flagged["stages"]);
    for t in [plain, flagged] {
        assert_eq!(t["output"].as_str().unwrap().len(), 64);
    }
    let plans = flagged["plans"].as_array().unwrap();
    if case["status"] == "no_sql" {
        assert!(plans.is_empty() && case["roots"].is_null());
        return;
    }
    let roots = case["roots"].as_array().unwrap();
    assert!(!roots.is_empty());
    assert_eq!(plans.len(), roots.len());
    for (i, (sql, root)) in plans.iter().zip(roots).enumerate() {
        if root["status"] == "ambiguous" {
            continue;
        }
        assert_eq!(root["statement"], i);
        assert_eq!(root["sql"], *sql);
        assert!(root["stage"].as_u64().unwrap() < plain["stages"].as_u64().unwrap());
        if root["actual"].is_number() {
            assert_eq!(root["attached"], root["native"]);
            assert_eq!(root["operators"]["faithful"], true);
        }
    }
}

/// Split the measured roots by query family and source-disjoint evaluation fold.
pub(super) fn strata(corpus: &str, cases: &[Value], roots: &[(usize, usize, &Value)]) -> Value {
    let mut classes = vec![];
    let mut counts = BTreeMap::new();
    let mut observations = BTreeMap::<_, Vec<_>>::new();
    let mut totals = [0_u64; 5];
    for (line, case) in corpus.lines().zip(cases) {
        let row: Value = serde_json::from_str(line).unwrap();
        let source = digest(row["source"].as_str().unwrap());
        let fold = if source.starts_with(['0', '1', '2']) {
            "holdout"
        } else {
            "development"
        };
        let group = family(row["text"].as_str().unwrap());
        if !case["case"].is_null() {
            assert_eq!(case["case"], digest(line));
            assert_eq!(case["source_hash"], source);
            trace(case);
            if let Some(t) = case["trace"].as_array() {
                totals[0] += 1;
                totals[1] += t[0]["reads"].as_u64().unwrap();
                totals[2] += t[1]["reads"].as_u64().unwrap();
                totals[3] += t[1]["plans"].as_array().unwrap().len() as u64;
                totals[4] += t[1]["fallbacks"].as_u64().unwrap();
            }
        }
        for key in [fold, group] {
            *counts.entry(key).or_insert(0usize) += 1;
        }
        classes.push((fold, group));
    }
    for &(line, i, r) in roots {
        let (fold, group) = classes[line - 1];
        for key in [fold, group, if i == 0 { "main" } else { "nested" }] {
            observations.entry(key).or_default().push((line, i, r));
        }
    }
    let mut result = json!({"batches":counts});
    if totals[0] > 0 {
        result["trace"] = json!({"batches":totals[0],"plain_reads":totals[1],"flagged_reads":totals[2],"plans":totals[3],"fallbacks":totals[4]});
    }
    for (key, group) in observations {
        result["roots"][key]["measured"] = json!(group.len());
        for reader in ["logical", "attached", "native"] {
            let mut metrics = super::summarize(&group, reader);
            metrics.as_object_mut().unwrap().remove("worst");
            result["roots"][key][reader] = metrics;
        }
    }
    result
}

/// Literal keywords must not move a statement into another family.
#[test]
fn classification_respects_lexical_scope() {
    assert_eq!(family("SELECT \"JOIN\" // UNION"), "projection");
    assert_eq!(family("ВЫБРАТЬ ПЕРВЫЕ 10 1"), "limit");
    assert_eq!(family("SELECT sum(x) FROM t"), "group");
}

/// Reject a native request in ordinary mode even if it returned no rows.
#[test]
#[should_panic(expected = "assertion")]
fn reject_native_leak() {
    trace(&json!({"status":"no_sql","trace":[{"plans":["unexpected"]},{}]}));
}
