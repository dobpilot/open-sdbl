//! Hand-labelled checks of the independent readers used for live scoring.
#[path = "support/plan_operators.rs"]
mod operators;
use operators::*;
use serde_json::json;

/// Reject skipped and repeated roots while preserving a measured empty result.
#[test]
fn postgres_execution_scope() {
    for (loops, expected) in [(0, None), (1, Some(0.)), (2, None)] {
        let doc =
            serde_json::json!([{"Plan":{"Plan Rows":0.5,"Actual Rows":0,"Actual Loops":loops}}]);
        assert_eq!(pg_root(&doc, "Actual Rows"), expected);
        assert_eq!(estimate(&doc.to_string()), Some(0.5));
    }
}

/// Sum workers once and ignore the nested operator's counters and node IDs.
#[test]
fn sql_server_parallel_root() {
    let xml = r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan">
      <QueryPlan><RelOp EstimateRows="1.25" NodeId="10"><RunTimeInformation>
      <RunTimeCountersPerThread ActualRows="4" ActualExecutions="1"/>
      <RunTimeCountersPerThread ActualRows="7" ActualExecutions="1"/>
      </RunTimeInformation><RelOp NodeId="1"><RunTimeInformation>
      <RunTimeCountersPerThread ActualRows="100" ActualExecutions="1"/>
      </RunTimeInformation></RelOp></RelOp></QueryPlan></ShowPlanXML>"#;
    assert_eq!(estimate(xml), Some(1.25));
    assert_eq!(ms_root(xml, true), Some(11.));
    assert_eq!(
        ms_root(
            &xml.replace("ActualExecutions=\"1\"", "ActualExecutions=\"0\""),
            true
        ),
        None
    );
}

/// A deferred scalar preserves its unique input's cardinality but a filter may change it.
#[test]
fn deferred_scalar_preserves_rows() {
    let xml = r#"<QueryPlan><RelOp PhysicalOp="Compute Scalar" EstimateRows="7"><ComputeScalar>
      <RelOp PhysicalOp="Index Scan" EstimateRows="5"><RunTimeInformation>
      <RunTimeCountersPerThread ActualRows="6" ActualExecutions="1"/>
      </RunTimeInformation></RelOp></ComputeScalar></RelOp></QueryPlan>"#;
    assert_eq!(ms_root(xml, true), Some(6.));
    assert_eq!(ms_root(xml, false), Some(7.));
    assert_eq!(
        ms_root(&xml.replace("Compute Scalar", "Filter"), true),
        None
    );
    assert_eq!(
        ms_root(
            &xml.replace("<ComputeScalar>", "<ComputeScalar><RelOp/>"),
            true
        ),
        None
    );
}

/// A branch swap invalidates positional comparisons even with equal node counts.
#[test]
fn reordered_inputs_are_excluded() {
    let doc = json!([{"Plan":{"Node Type":"Join","Plans":[
        {"Node Type":"Seq Scan","Relation Name":"a","Plan Rows":1,"Actual Rows":2,"Actual Loops":1},
        {"Node Type":"Seq Scan","Relation Name":"b","Plan Rows":2,"Actual Rows":3,"Actual Loops":2}
    ]}}]);
    let mut e = Execution {
        rows: 1.,
        nodes: postgres(&doc),
    };
    assert_eq!(
        compare(&doc.to_string(), Some(&e))["pairs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    e.nodes.swap(1, 2);
    assert_eq!(compare(&doc.to_string(), Some(&e))["same_shape"], false);
    assert_eq!(compare(&doc.to_string(), Some(&e))["pairs"], json!([]));
}

/// Check provider captures with index-only access and an associated RID lookup.
#[test]
fn captured_trees_match_the_independent_readers() {
    for doc in [
        include_str!("fixtures/index-only.json"),
        include_str!("fixtures/rid-lookup.xml"),
    ] {
        let comparison = compare(doc, None);
        assert_eq!(comparison["faithful"], true);
        assert!(comparison["same_shape"].is_null());
        assert_eq!(comparison["pairs"], json!([]));
    }
}

/// Check one invocation, skipped work, rounding and missing evidence separately.
#[test]
fn postgres_execution_classes() {
    // All five operations share the same parent but have distinct occurrences.
    let mut doc = json!([{"Plan":{"Node Type":"Append","Plans":[
        {"Node Type":"Result","Plan Rows":0.25,"Actual Rows":0,"Actual Loops":1},
        {"Node Type":"Sort","Plan Rows":1,"Actual Rows":0,"Actual Loops":0},
        {"Node Type":"Seq Scan","Plan Rows":2,"Actual Rows":3,"Actual Loops":7},
        {"Node Type":"Hash","Plan Rows":2,"Actual Rows":3,"Actual Loops":1,"Parallel Aware":true},
        {"Node Type":"Limit","Plan Rows":2}
    ]}}]);
    let execution = Execution {
        rows: 0.,
        nodes: postgres(&doc),
    };
    let scored = compare(&doc.to_string(), Some(&execution));
    assert_eq!(
        scored["pairs"],
        json!([{"op":"Result","estimate":0.25,"actual":0.0}])
    );
    assert_eq!(
        scored["exclusions"],
        json!({"parallel":1,"skipped":1,"repeated":1,"no_counters":1})
    );
    assert_eq!(
        scored["repeated"],
        json!([{"op":"Seq Scan","calls":7,"rows":3.0,"unit":"per_loop","rounding_bound":0.5}])
    );
    // An identical sibling with no alias cannot be identified by its ordinal.
    let branches = doc[0]["Plan"]["Plans"].as_array_mut().unwrap();
    branches.push(branches[0].clone());
    let duplicate = Execution {
        rows: 0.,
        nodes: postgres(&doc),
    };
    let scored = compare(&doc.to_string(), Some(&duplicate));
    assert_eq!(scored["exclusions"]["ambiguous"], 2);
    assert_eq!(scored["pairs"], json!([]));
}

/// Require semantic identity before comparing a scan below an aggregate.
#[test]
fn changed_predicates_and_grouping_reject_same_shape() {
    let doc = json!([{"Plan":{"Node Type":"Aggregate","Group Key":["t.id"],"Actual Rows":1,"Actual Loops":1,
        "Plans":[{"Node Type":"Seq Scan","Relation Name":"t","Filter":"id > 1",
        "Plan Rows":2,"Actual Rows":8,"Actual Loops":1}]}}]);
    let e = Execution {
        rows: pg_root(&doc, "Actual Rows").unwrap(),
        nodes: postgres(&doc),
    };
    assert_eq!(e.rows, 1.);
    let original = doc.to_string();
    assert_eq!(e.scan_rows(2., &compare(&original, Some(&e))), Some(8.));
    for changed in [
        original.replace("id > 1", "id > 2"),
        original.replace("t.id", "t.x"),
    ] {
        let c = compare(&changed, Some(&e));
        assert_eq!(c["faithful"], true);
        assert_eq!(c["same_shape"], false);
        assert_eq!(e.scan_rows(2., &c), None);
    }
}

/// Generate deterministic node identifiers without depending on the optimizer's numbering.
#[test]
fn renumbering_preserves_worker_and_branch_scope() {
    let xml = r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan">
      <QueryPlan><RelOp PhysicalOp="Filter" NodeId="10" EstimateRows="0.5">
      <RunTimeInformation><RunTimeCountersPerThread Thread="0" ActualRows="5" ActualExecutions="1"/></RunTimeInformation>
      <RelOp PhysicalOp="Table Scan" NodeId="11" EstimateRows="1.25"><RunTimeInformation>
      <RunTimeCountersPerThread Thread="1" ActualRows="4" ActualExecutions="1"/>
      <RunTimeCountersPerThread Thread="2" ActualRows="7" ActualExecutions="1"/>
      </RunTimeInformation></RelOp></RelOp></QueryPlan></ShowPlanXML>"#;
    let e = Execution {
        rows: ms_root(xml, true).unwrap(),
        nodes: mssql(xml),
    };
    assert_eq!(e.rows, 5.);
    assert_eq!(
        e.nodes[1].display_evidence(),
        ("Table Scan", Some(1.25), &[][..])
    );
    let expected = compare(xml, Some(&e));
    assert_eq!(expected["exclusions"], json!({"parallel":1}));
    assert_eq!(expected["faithful"], true);
    let mut seed = 0x13579bdf_u32;
    for _ in 0..128 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let renumbered = xml
            .replace("NodeId=\"10\"", &format!("NodeId=\"{seed}\""))
            .replace("NodeId=\"11\"", &format!("NodeId=\"{}\"", !seed));
        assert_eq!(compare(&renumbered, Some(&e)), expected);
    }
}

/// Reject broken envelopes, duplicate workers, invalid counts and repeated root executions.
#[test]
fn invalid_measurements_do_not_enter_scores() {
    let xml = r#"<QueryPlan><RelOp><RunTimeInformation>
      <RunTimeCountersPerThread Thread="1" ActualRows="4" ActualExecutions="1"/>
      <RunTimeCountersPerThread Thread="1" ActualRows="7" ActualExecutions="1"/>
      </RunTimeInformation></RelOp></QueryPlan>"#;
    assert_eq!(ms_root(xml, true), None);
    assert_eq!(
        ms_root(
            &xml.replace("ActualExecutions=\"1\"", "ActualExecutions=\"2\""),
            true
        ),
        None
    );
    assert_eq!(estimate(r#"[{"Plan":{"Plan Rows":-1}}]"#), None);
    assert!(read_json(b"[] []").is_err());
    assert!(read_json(&[b'['; 301]).is_err());
    assert!(read_json(br#"["[{\""]"#).is_ok());
}
