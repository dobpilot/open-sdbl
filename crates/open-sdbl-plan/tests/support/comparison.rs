//! Evidence for changes in root estimates and independent scan mappings.
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Compare only roots with positive actuals and positive estimates in both runs.
fn paired_errors(roots: &[(&Value, &Value, f64)], field: &str) -> Value {
    use super::{Score::Positive, score};
    // Keep coverage changes and zero transitions outside the Q-error distribution.
    let mut changes = Vec::new();
    for &(old, new, actual) in roots {
        if let (Positive(before), Positive(after)) = (
            score(old[field].as_f64(), actual),
            score(new[field].as_f64(), actual),
        ) {
            changes.push(after.log2() - before.log2());
        }
    }

    // Negative changes indicate lower multiplicative error in the later run.
    changes.sort_by(f64::total_cmp);
    let wins = changes.partition_point(|d| *d < 0.);
    let losses = changes.len() - changes.partition_point(|d| *d <= 0.);
    let mean = (!changes.is_empty()).then(|| changes.iter().sum::<f64>() / changes.len() as f64);
    json!({
        "positive": changes.len(), "improved": wins, "unchanged": changes.len() - wins - losses,
        "worsened": losses, "mean_log2_q_change": mean,
        "median_log2_q_change": super::percentile(&changes, 50)
    })
}

/// Refuse to credit gains from a different workload or different execution outcomes.
pub(super) fn delta(before: &[Value], after: &[Value]) -> Value {
    assert_eq!(before.len(), after.len());
    let mut gained = 0;
    let mut exact = 0;
    let mut lost = 0;
    let mut changed = 0;
    let mut previous = 0;
    let mut measured = Vec::new();
    for (a, b) in before.iter().zip(after) {
        // The input, deployment, diagnostic and number of statements must agree.
        for key in [
            "corpus",
            "engine",
            "sha256",
            "line",
            "context",
            "status",
            "case",
            "bindings",
            "source_hash",
            "graph",
        ] {
            assert_eq!(a[key], b[key], "baseline differs on {key}");
        }
        let roots = |row: &Value| row["roots"].as_array().map_or(0, Vec::len);
        assert_eq!(roots(a), roots(b));
        for i in 0..roots(a) {
            let (old, new) = (&a["roots"][i], &b["roots"][i]);
            for key in [
                "statement",
                "label_hash",
                "sql",
                "actual",
                "error",
                "status",
            ] {
                assert_eq!(old[key], new[key], "different {key} at line {}", a["line"]);
            }
            let Some(actual) = new["actual"].as_f64() else {
                continue;
            };
            measured.push((old, new, actual));
            let prior = old["logical"].as_f64();
            previous += usize::from(prior.is_some());
            match (prior, new["logical"].as_f64()) {
                (None, Some(estimate)) => {
                    gained += 1;
                    exact += usize::from(estimate == actual);
                }
                (Some(_), None) => lost += 1,
                (Some(x), Some(y)) if x != y => changed += 1,
                _ => {}
            }
        }
    }
    // Score each reader independently after checking statement identities and runtime counts.
    let paired = ["logical", "attached", "native"]
        .map(|field| (field, paired_errors(&measured, field)))
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    json!({"measured":measured.len(),"paired_errors":paired,"previous_known":previous,"gained":gained,
           "new_exact":exact,"lost":lost,"changed":changed})
}

/// Separate scan attachments from root propagation and early termination.
pub(super) fn scans(roots: &[(usize, usize, &Value)], limited: &[bool]) -> Value {
    let mut scopes = BTreeMap::new();
    let mut capped = 0;
    let mut missing = 0;
    let mut scored = vec![];
    for &(line, i, r) in roots {
        let scan = &r["scan"];
        if scan.is_null() {
            continue;
        }
        *scopes.entry(scan["scope"].as_str().unwrap()).or_insert(0) += 1;
        if limited[line - 1] || scan["boundary"] == "limit" {
            capped += 1;
        } else if scan["actual"].is_number() {
            scored.push((line, i, scan));
        } else {
            missing += 1;
        }
    }
    json!({"scopes":scopes,"possible_early_stop":capped,"missing_runtime":missing,
        "scored":scored.len(),"logical":super::summarize(&scored,"logical"),
        "attached":super::summarize(&scored,"attached")})
}

/// Only measured outputs can turn an unknown into a validated estimate.
#[test]
fn coverage_excludes_unmeasured_and_separates_exact_gains() {
    let old = json!({"roots":[{"actual":0},{"actual":2},{"actual":null},{"actual":1,"logical":1}]});
    let new = json!({"roots":[{"actual":0,"logical":0},{"actual":2,"logical":3},{"actual":null,"logical":0},{"actual":1}]});
    let d = delta(&[old], &[new]);
    assert_eq!(d["measured"], 3);
    assert_eq!(d["gained"], 2);
    assert_eq!(d["new_exact"], 1);
    assert_eq!(d["lost"], 1);
}

/// Never silently pair a changed query with an earlier measurement.
#[test]
#[should_panic(expected = "different sql")]
fn changed_statement_is_not_comparable() {
    delta(
        &[json!({"roots":[{"sql":"a"}]})],
        &[json!({"roots":[{"sql":"b"}]})],
    );
}

/// Check sign, scale, reciprocal ties and exclusion of zero or missing estimates.
#[test]
fn paired_errors_use_only_shared_positive_roots() {
    // At actual 2, the first pair improves fourfold and the third worsens twofold.
    let ledger = |estimates: [Option<f64>; 5]| {
        let roots = estimates.map(|e| json!({"actual":2,"logical":e}));
        json!({"roots":roots})
    };
    let before = ledger([Some(0.5), Some(1.), Some(2.), None, Some(0.)]);
    let after = ledger([Some(2.), Some(4.), Some(4.), Some(2.), Some(2.)]);
    let result = delta(&[before], &[after]);
    let paired = &result["paired_errors"];
    assert_eq!(
        paired["logical"],
        json!({
            "positive":3,"improved":1,"unchanged":1,"worsened":1,
            "mean_log2_q_change":-1./3., "median_log2_q_change":0.
        })
    );
    // Empty comparisons must remain distinguishable from identical predictions.
    assert_eq!(paired["attached"]["positive"], 0);
    assert!(paired["attached"]["mean_log2_q_change"].is_null());
    assert!(paired["native"]["median_log2_q_change"].is_null());
}
