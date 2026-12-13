//! Offline quality checks and paired root summaries for the CLI's live ledger.
#[path = "support/baseline.rs"]
mod baseline;
#[path = "support/comparison.rs"]
mod comparison;
#[path = "../../../tests/support/plan_matrix.rs"]
mod matrix;
#[path = "support/replay.rs"]
mod replay;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

/// Separate missing evidence and zero cases from multiplicative error.
#[derive(Debug, PartialEq)]
enum Score {
    Unknown,
    BothZero,
    FalseZero,
    MissedZero,
    Positive(f64),
}

/// Compute symmetric Q-error without flooring fractional estimates.
fn score(estimate: Option<f64>, actual: f64) -> Score {
    assert!(actual.is_finite() && actual >= 0.);
    let Some(e) = estimate else {
        return Score::Unknown;
    };
    assert!(e.is_finite() && e >= 0.);
    match (e, actual) {
        (0., 0.) => Score::BothZero,
        (0., _) => Score::FalseZero,
        (_, 0.) => Score::MissedZero,
        _ => Score::Positive((e / actual).max(actual / e)),
    }
}

/// Compute nearest-rank percentiles from an ascending series.
fn percentile(sorted: &[f64], p: usize) -> Option<f64> {
    let rank = (sorted.len() * p).div_ceil(100);
    sorted.get(rank.checked_sub(1)?).copied()
}

/// Ensure zero and unknown are never collapsed into a common numeric value.
#[test]
fn zeros_and_unknowns() {
    assert_eq!(score(None, 0.), Score::Unknown);
    assert_eq!(score(Some(0.), 0.), Score::BothZero);
    assert_eq!(score(Some(0.), 1.), Score::FalseZero);
    assert_eq!(score(Some(0.125), 0.), Score::MissedZero);
    assert_eq!(percentile(&[], 95), None);
    assert_eq!(percentile(&[1., 2., 3., 4.], 50), Some(2.));
}

/// Exercise symmetry and identity across positive fractional and integral inputs.
#[test]
fn multiplicative_properties() {
    for a in 1..=128 {
        let x = f64::from(a) / 16.;
        assert_eq!(score(Some(x), x), Score::Positive(1.));
        for b in 1..=128 {
            let y = f64::from(b);
            assert_eq!(score(Some(x), y), score(Some(y), x));
            assert_eq!(score(Some(x), y), score(Some(2. * x), 2. * y));
        }
    }
}

/// Summarize only roots with measured output and retain their original location.
fn summarize(roots: &[(usize, usize, &Value)], field: &str) -> Value {
    let mut errors = vec![];
    let mut zero = [0; 3];
    let mut absolute = 0.;
    let mut bias = 0.;
    let mut known = 0;
    let mut nonempty = 0usize;
    for &(line, i, r) in roots {
        let actual = r["actual"].as_f64().unwrap();
        // Count actual positives even when this mode has no estimate or predicts zero.
        nonempty += usize::from(actual > 0.);
        let Some(e) = r[field].as_f64() else { continue };
        known += 1;
        absolute += (e - actual).abs();
        match score(Some(e), actual) {
            Score::Positive(q) => {
                errors.push((q, line, i, e, actual));
                bias += (e / actual).log2();
            }
            Score::BothZero => zero[0] += 1,
            Score::FalseZero => zero[1] += 1,
            Score::MissedZero => zero[2] += 1,
            Score::Unknown => unreachable!(),
        }
    }
    // Rank positive observations separately from zeros, including the worst locations.
    errors.sort_by(|a, b| a.0.total_cmp(&b.0));
    let qs = errors.iter().map(|x| x.0).collect::<Vec<_>>();
    let percentiles = [50, 90, 95, 100].map(|p| percentile(&qs, p));
    let within = [2., 10.].map(|limit| qs.partition_point(|q| *q <= limit));
    let mean = |sum: f64, n: usize| (n > 0).then(|| sum / n as f64);
    json!({
        "known":known, "unknown":roots.len()-known, "positive":qs.len(),
        "nonempty_measured":nonempty, "nonempty_known":qs.len()+zero[1],
        "both_zero":zero[0], "false_zero":zero[1], "missed_zero":zero[2],
        "q50":percentiles[0],"q90":percentiles[1],"q95":percentiles[2],"max":percentiles[3],
        "within_2x":within[0], "within_10x":within[1],
        "mean_log2_bias":mean(bias,qs.len()), "mae":mean(absolute,known),
        "worst":errors.iter().rev().take(10).map(|(q,line,i,e,a)|
            json!({"q":q,"line":line,"statement":i,"estimate":e,"actual":a})
        ).collect::<Vec<_>>()
    })
}

/// A false zero is a known estimate but cannot contribute to positive Q-error.
#[test]
fn nonempty_coverage_includes_unknowns_and_false_zeros() {
    // All four outcomes belong to the same input ledger.
    let rows = [
        json!({"actual":2, "basis":"filter"}),
        json!({"actual":2, "logical":0, "basis":"filter"}),
        json!({"actual":2, "logical":1, "basis":"limit"}),
        json!({"actual":0, "logical":1}),
    ];
    let roots = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (i + 1, 0, r))
        .collect::<Vec<_>>();
    let summary = summarize(&roots, "logical");
    assert_eq!(summary["nonempty_measured"], 3);
    assert_eq!(summary["nonempty_known"], 2);
    assert_eq!(summary["positive"], 1);
    assert_eq!(summary["false_zero"], 1);
    let groups = nonempty_by_basis(&roots);
    assert_eq!(groups["filter"], [2, 1]);
    assert_eq!(groups["limit"], [1, 1]);
}

/// Separate nonempty results by their final logical evidence, including unknowns.
fn nonempty_by_basis<'a>(roots: &[(usize, usize, &'a Value)]) -> BTreeMap<&'a str, [usize; 2]> {
    // The logical basis remains available even when a required statistic is absent.
    let mut groups = BTreeMap::new();
    for &(_, _, root) in roots {
        if root["actual"].as_f64().unwrap() > 0. {
            let counts = groups
                .entry(root["basis"].as_str().unwrap())
                .or_insert([0, 0]);
            counts[0] += 1;
            counts[1] += usize::from(root["logical"].is_number());
        }
    }
    groups
}

/// Count physical comparisons separately from logical stage and statement coverage.
fn operator_report(roots: &[(usize, usize, &Value)], limited: &[bool]) -> Value {
    let mut capped = vec![];
    let mut unknown = BTreeMap::new();
    let mut by_kind = BTreeMap::<_, Vec<_>>::new();
    let mut pairs = vec![];
    let mut documents = 0;
    let mut nodes = 0;
    let mut faithful = 0;
    let mut unchanged = 0;
    let mut exclusions = BTreeMap::<&str, u64>::new();
    for &(line, i, r) in roots {
        // Basis describes the final propagation step, not necessarily the missing input.
        if r["logical"].is_null() {
            *unknown
                .entry(r["basis"].as_str().unwrap_or("unrecorded"))
                .or_insert(0) += 1;
        }
        let evidence = &r["operators"];
        if evidence.is_null() {
            continue;
        }
        documents += 1;
        nodes += evidence["nodes"].as_u64().unwrap();
        faithful += usize::from(evidence["faithful"] == true);
        unchanged += usize::from(evidence["same_shape"] == true);
        // Older ledgers did not report exclusions. Check every new denominator.
        if let Some(reasons) = evidence["exclusions"].as_object() {
            let mut excluded = 0;
            for (reason, count) in reasons {
                let count = count.as_u64().unwrap();
                *exclusions.entry(reason).or_default() += count;
                excluded += count;
            }
            if evidence["faithful"] == true && evidence["same_shape"] == true {
                assert_eq!(
                    evidence["nodes"],
                    1 + excluded + evidence["pairs"].as_array().unwrap().len() as u64
                );
            }
        }
        // Count only operators with verified shape and comparable execution scope.
        let observations = evidence["pairs"].as_array().unwrap();
        if evidence["faithful"] != true || evidence["same_shape"] != true {
            assert!(observations.is_empty());
            continue;
        }
        // An ancestor limit can stop a scan early. Quarantine the entire batch.
        if limited[line - 1]
            || observations
                .iter()
                .any(|p| matches!(p["op"].as_str(), Some("Limit" | "Top")))
        {
            capped.extend(observations.iter().map(|p| (line, i, p)));
            continue;
        }
        for pair in observations {
            pairs.push((line, i, pair));
            by_kind
                .entry(pair["op"].as_str().unwrap())
                .or_default()
                .push((line, i, pair));
        }
    }
    let kinds = by_kind
        .into_iter()
        .map(|(name, group)| {
            let mut stats = summarize(&group, "estimate");
            stats.as_object_mut().unwrap().remove("worst");
            (name, stats)
        })
        .collect::<BTreeMap<_, _>>();
    json!({
        "logical_unknown_by_basis":unknown,"possible_early_stop":summarize(&capped,"estimate"),
        "documents":documents,"nodes_including_roots":nodes,"faithful":faithful,
        "unchanged_shape":unchanged,"exclusions":exclusions,"intermediate":summarize(&pairs,"estimate"),"by_operator":kinds
    })
}

/// Keep empty output and missing logical evidence out of the positive denominator.
#[test]
fn aggregate_only_matching_operator_scopes() {
    let measured = json!({"logical":null,"basis":"source expansion","operators":{
        "nodes":3,"faithful":true,"same_shape":true,"pairs":[
            {"op":"Sort","estimate":3,"actual":0},
            {"op":"Seq Scan","estimate":4,"actual":2}
        ]
    }});
    let changed =
        json!({"logical":2,"operators":{"nodes":4,"faithful":true,"same_shape":false,"pairs":[]}});
    let rows = [(1, 0, &measured), (2, 0, &changed)];
    let excluded = operator_report(&rows, &[true, false]);
    assert_eq!(excluded["possible_early_stop"]["known"], 2);
    assert_eq!(excluded["intermediate"]["known"], 0);
    let stats = operator_report(&rows, &[false, false]);
    assert_eq!(stats["unchanged_shape"], 1);
    assert_eq!(stats["intermediate"]["positive"], 1);
    assert_eq!(stats["intermediate"]["q95"], 2.);
    assert_eq!(stats["by_operator"]["Sort"]["missed_zero"], 1);
    assert_eq!(stats["logical_unknown_by_basis"]["source expansion"], 1);
}

/// Refuse incomplete, mixed or duplicate ledgers before comparing modes.
#[test]
#[ignore = "reads an explicitly selected local live run"]
fn report() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plan-quality");
    let manifest = fs::read_to_string(dir.join("preflight.jsonl")).unwrap();
    let run = std::env::var("PLAN_RUN").unwrap().parse::<u32>().unwrap();
    let inventory = manifest
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    let total: usize = matrix::INPUTS
        .iter()
        .map(|(name, n, _)| n * matrix::providers(name).len())
        .sum();
    assert_eq!(inventory.len(), total);
    let mut reports = vec![];
    let gate = std::env::var_os("PLAN_GATE").is_some();
    let export = std::env::var_os("PLAN_ARCHIVE").is_some();
    let archive = dir.join(format!("candidate-{run}"));
    let mut thresholds = json!({});
    if export {
        fs::create_dir(&archive).unwrap();
    }
    if gate || export {
        assert!(std::env::var_os("PLAN_MSSQL_RUN").is_none());
        let prior = std::env::var("PLAN_BASELINE")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        assert_ne!(prior, run);
    }
    for engine in ["postgres", "mssql"] {
        let provider_run = if engine == "mssql" {
            std::env::var("PLAN_MSSQL_RUN").map_or(run, |v| v.parse().unwrap())
        } else {
            run
        };
        for (name, count, hash) in matrix::INPUTS {
            if !matrix::providers(name).contains(&engine) {
                continue;
            }
            let file = dir.join(format!("{engine}-{name}-{provider_run}.jsonl"));
            println!("{engine} {name}");
            if !file.exists() {
                assert!(!gate && !export, "missing live deployment");
                reports.push(json!({"engine":engine,"corpus":name,"status":"skipped"}));
                println!("SKIPPED");
                continue;
            }
            let text = fs::read_to_string(&file).unwrap();
            let cases = text
                .lines()
                .map(|s| serde_json::from_str::<Value>(s).unwrap())
                .collect::<Vec<_>>();
            let expected = inventory
                .iter()
                .filter(|v| v["engine"] == engine && v["corpus"] == name)
                .collect::<Vec<_>>();
            assert_eq!(expected.len(), count);
            assert_eq!(cases.len(), count);
            // Tokenize the pinned SDBL to distinguish TOP from quoted strings and comments.
            let corpus = fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tests/fixtures")
                    .join(name)
                    .join("corpus.jsonl"),
            )
            .unwrap();
            assert_eq!(replay::digest(&corpus), hash);
            let limited = corpus
                .lines()
                .map(|s| {
                    let query: Value = serde_json::from_str(s).unwrap();
                    open_sdbl::tokenize(query["text"].as_str().unwrap()).map_or(true, |tokens| {
                        tokens.iter().any(|t| {
                            t.kind == open_sdbl::TokenKind::Keyword(open_sdbl::Keyword::Top)
                        })
                    })
                })
                .collect::<Vec<_>>();
            assert_eq!(limited.len(), count);
            let mut status = BTreeMap::new();
            let mut issues = BTreeMap::new();
            let mut roots = vec![];
            let mut paired = [0; 3];
            let mut mismatches = 0;
            for (line, (case, pinned)) in cases.iter().zip(expected).enumerate() {
                assert_eq!(case["line"], line + 1);
                assert_eq!(case["sha256"], hash);
                assert_eq!(case["context"], cases[0]["context"]);
                for key in ["corpus", "engine", "sha256", "line"] {
                    assert_eq!(case[key], pinned[key]);
                }
                *status.entry(case["status"].as_str().unwrap()).or_insert(0) += 1;
                let Some(stmts) = case["roots"].as_array() else {
                    continue;
                };
                for (i, r) in stmts.iter().enumerate() {
                    let Some(a) = r["actual"].as_f64() else {
                        *issues
                            .entry(
                                r["error"]
                                    .as_str()
                                    .or(r["status"].as_str())
                                    .unwrap_or("missing"),
                            )
                            .or_insert(0) += 1;
                        continue;
                    };
                    roots.push((case["line"].as_u64().unwrap() as usize, i, r));
                    if r["native"] != r["attached"] {
                        mismatches += 1;
                    }
                    // Compare only positive paired observations on the same statement.
                    if let (Score::Positive(l), Score::Positive(f)) = (
                        score(r["logical"].as_f64(), a),
                        score(r["attached"].as_f64(), a),
                    ) {
                        paired[match f.total_cmp(&l) {
                            std::cmp::Ordering::Less => 0,
                            std::cmp::Ordering::Equal => 1,
                            std::cmp::Ordering::Greater => 2,
                        }] += 1;
                    }
                }
            }
            // Keep statement failures separate from batch diagnostics.
            let paired_roots = roots
                .iter()
                .copied()
                .filter(|(_, _, r)| r["logical"].is_number() && r["attached"].is_number())
                .collect::<Vec<_>>();
            let mut summary = json!({
                "engine":engine, "corpus":name, "run":provider_run, "cases":cases.len(), "context":cases[0]["context"],
                "status":status, "issues":issues, "measured":roots.len(),
                "nested":roots.iter().filter(|(_,i,_)|*i>0).count(),
                "native_differences":mismatches, "paired_positive":paired,
                "paired_known":paired_roots.len(),"operators":operator_report(&roots,&limited)
            });
            summary["strata"] = replay::strata(&corpus, &cases, &roots);
            if !cases[0]["context"]["state"].is_null() {
                assert!(cases.iter().all(|c| c["case"].is_string()));
                summary["build"] = replay::receipt(&file, &text, &cases[0]["context"]);
            }
            // Older ledgers lack maintenance counters. Preserve that distinction from zero.
            for field in ["maintenance", "statistics_warnings"] {
                let samples = cases
                    .iter()
                    .filter(|case| case["roots"].is_array())
                    .collect::<Vec<_>>();
                if !samples.is_empty() && samples.iter().all(|case| case[field].is_array()) {
                    let total = |mode: usize| {
                        samples
                            .iter()
                            .map(|case| case[field][mode].as_u64().unwrap())
                            .sum::<u64>()
                    };
                    summary[field] = json!({"plain": total(0), "flagged": total(1)});
                }
            }
            // Name both counts so consumers can recompute coverage without scalar aggregates.
            for (basis, [measured, known]) in nonempty_by_basis(&roots) {
                summary["nonempty_by_basis"][basis] = json!({"measured":measured,"known":known});
            }
            summary["scans"] = comparison::scans(&roots, &limited);
            // Optional paired comparison requires identical SQL and actual counts.
            if let Ok(baseline) = std::env::var("PLAN_BASELINE") {
                let baseline = baseline.parse::<u32>().unwrap();
                let text =
                    fs::read_to_string(dir.join(format!("{engine}-{name}-{baseline}.jsonl")))
                        .unwrap();
                if !cases[0]["context"]["state"].is_null() {
                    let path = dir.join(format!("{engine}-{name}-{baseline}.jsonl"));
                    replay::receipt(&path, &text, &cases[0]["context"]);
                }
                let prior = text
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect::<Vec<_>>();
                summary["baseline_run"] = json!(baseline);
                summary["delta"] = comparison::delta(&prior, &cases);
            }
            for field in ["logical", "attached", "native"] {
                summary[field] = summarize(&roots, field);
                summary["paired"][field] = summarize(&paired_roots, field);
            }
            println!(
                "measured={} paired={} W/T/L={paired:?}",
                roots.len(),
                paired_roots.len()
            );
            if gate || export {
                assert!(summary["build"].is_object());
                let prior = std::env::var("PLAN_BASELINE").unwrap();
                let previous =
                    fs::read_to_string(dir.join(format!("{engine}-{name}-{prior}.jsonl"))).unwrap();
                assert_eq!(
                    replay::digest(&previous),
                    replay::digest(&text),
                    "unstable repeat"
                );
                if gate {
                    baseline::gate(engine, name, Some(&cases));
                }
                if export {
                    let id = format!("{engine}-{name}");
                    thresholds[&id] = baseline::archive(&archive, &id, &cases);
                }
            }
            reports.push(summary);
        }
    }
    assert!(
        reports.iter().any(|r| r["cases"].is_number()),
        "no live ledgers"
    );
    if export {
        fs::write(
            archive.join("thresholds.json"),
            serde_json::to_string_pretty(&thresholds).unwrap(),
        )
        .unwrap();
    }
    fs::write(
        dir.join(format!("report-{run}.json")),
        serde_json::to_string_pretty(&reports).unwrap(),
    )
    .unwrap();
}

/// Sample fractional estimates across exponents without relying on process randomness.
#[test]
fn seeded_score_properties() {
    let mut state = 0x5eed_cafe_u64;
    let mut sample = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        2_f64.powi((state % 81) as i32 - 40) * (1. + ((state >> 8) % 1024) as f64 / 1024.)
    };
    for _ in 0..4096 {
        let (x, y) = (sample(), sample());
        assert_eq!(score(Some(x), x), Score::Positive(1.));
        assert_eq!(score(Some(x), y), score(Some(y), x));
        assert_eq!(score(Some(0.), y), Score::FalseZero);
        assert_eq!(score(None, y), Score::Unknown);
        assert_eq!(score(Some(x), 0.), Score::MissedZero);
    }
}
