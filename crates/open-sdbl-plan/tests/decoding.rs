//! Native operator trees and document validation.
use open_sdbl_plan::physical::*;

#[test]
fn captured_plans_preserve_access_method_and_lookup_association() {
    // Decode native captures from both providers.
    let pg = postgres(include_str!("fixtures/index-only.json")).unwrap();
    assert_eq!(pg[0].access, Some(Access::IndexOnly));
    let ms = mssql(include_str!("fixtures/rid-lookup.xml")).unwrap();
    assert_eq!(ms[0].operation, "Nested Loops");
    assert_eq!(ms[0].inputs[1].operation, "RID Lookup");
    assert_eq!(ms[0].inputs[0].access, Some(Access::LookupDriver));
    assert!(
        ms[0].inputs[0]
            .predicates
            .iter()
            .any(|p| p.role == "Seek keys" && p.expression.contains("_Marked"))
    );
}

#[test]
fn unknown_fractional_and_zero_are_distinct_and_tree_is_retained() {
    // Preserve zero, fractional and missing rows under an unfamiliar operator.
    let pg = postgres(
        r#"[
  {
    "Plan": {
      "Node Type": "Future Join",
      "Plans": [
        {
          "Node Type": "Index Scan",
          "Plan Rows": 0.25
        },
        {
          "Node Type": "Filter",
          "Plan Rows": 0
        }
      ]
    }
  }
]"#,
    )
    .unwrap();
    assert_eq!(pg[0].rows, None);
    assert_eq!(pg[0].inputs[0].rows, Some(0.25));
    assert_eq!(pg[0].inputs[1].rows, Some(0.));
}

#[test]
fn decoders_reject_empty_and_oversized_documents() {
    // Reject documents without roots and those exceeding the byte budget.
    assert!(postgres("[]").is_err());
    assert!(mssql("<RelOp/>").is_err());
    assert!(postgres(&" ".repeat(MAX_PLAN_BYTES + 1)).is_err());
}

#[test]
fn bitmap_inputs_inherit_the_heap_relation_and_keep_rechecks() {
    // Trace each bitmap index to the heap scan and retain its recheck condition.
    let json = r#"[
  {
    "Plan": {
      "Node Type": "Bitmap Heap Scan",
      "Relation Name": "goods",
      "Recheck Cond": "warehouse = 2",
      "Plans": [
        {
          "Node Type": "BitmapAnd",
          "Plans": [
            {
              "Node Type": "Bitmap Index Scan",
              "Index Name": "a"
            },
            {
              "Node Type": "Bitmap Index Scan",
              "Index Name": "b"
            }
          ]
        }
      ]
    }
  }
]"#;
    let pg = postgres(json).unwrap();
    assert_eq!(pg[0].inputs[0].inputs.len(), 2);
    assert_eq!(pg[0].predicates[0].role, "Recheck Cond");
    assert_eq!(pg[0].inputs[0].inputs[0].table.as_deref(), Some("goods"));
}

/// Count operator edges separately from JSON arrays and statement wrappers.
#[test]
fn deep_postgres_tree_keeps_the_operator_budget() {
    // A chain of 80 operators already exceeds the default JSON parser depth.
    let chain = |edges| {
        format!(
            r#"[{{"Plan":{}{{"Node Type":"Result"}}{}}}]"#,
            r#"{"Node Type":"Limit","Plans":["#.repeat(edges),
            "]}".repeat(edges)
        )
    };
    for edges in [79, 128] {
        let ops = postgres(&chain(edges)).unwrap();
        let nodes = std::iter::successors(ops.first(), |op| op.inputs.first());
        assert_eq!(nodes.count(), edges + 1);
    }
    // A structurally valid tree still has to satisfy the independent operator limit.
    assert!(postgres_json(chain(129).as_bytes()).is_ok());
    assert!(postgres(&chain(129)).is_err());
}

/// Enforce nesting on arbitrary metadata and ignore escaped delimiters in strings.
#[test]
fn json_preflight_respects_quotes_and_requires_one_document() {
    let literal = r#"["\{"}"#.repeat(350);
    let doc = serde_json::json!([{"label":literal}]).to_string();
    assert_eq!(postgres_json(doc.as_bytes()).unwrap()[0]["label"], literal);
    // Reject oversized nesting before recursive parsing and refuse trailing tokens.
    let nested = format!("{}{}", "[".repeat(400), "]".repeat(400));
    for invalid in [nested.as_str(), "[] []", "[] garbage", "[}", "", "[1,"] {
        assert!(postgres_json(invalid.as_bytes()).is_err());
    }
}
