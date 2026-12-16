//! Provider decoding, access coverage and logical attribution.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::physical::*;
use open_sdbl_plan::*;
use support::*;

#[test]
fn nonclustered_coverage_is_branch_local() {
    // Evaluate an independent nonclustered access beside a linked lookup.
    let lookup = mssql(include_str!("fixtures/rid-lookup.xml"))
        .unwrap()
        .remove(0);
    let seek = Operator {
        operation: "Index Seek".into(),
        table: Some("goods".into()),
        alias: Some("G".into()),
        index: Some("ix".into()),
        output: vec!["period".into()],
        ..Default::default()
    };
    let ops = [Operator {
        operation: "Hash Match".into(),
        inputs: vec![seek, lookup],
        ..Default::default()
    }];
    let mut c = catalog();
    c.get_mut("goods").unwrap().indexes.push(IndexFacts {
        name: "ix".into(),
        usable: true,
        included: vec!["period".into()],
        ..Default::default()
    });
    assert_eq!(
        coverage(&ops[0].inputs[0], &c),
        Some(IndexCoverage::Covering)
    );
    assert_eq!(
        ops[0].inputs[1].inputs[0].access,
        Some(Access::LookupDriver)
    );
}

#[test]
fn alias_mapping_keeps_an_ambiguous_subplan_physical() {
    let mut g = graph(both());
    let StageOperation::Source(source) = &mut g.stages[0].operation else {
        unreachable!()
    };
    // Create two occurrences with the same storage-column labels.
    source.labels.push(("quoted field".into(), "Период".into()));
    let mut second = source.clone();
    second.alias = "B".into();
    second.occurrence = 13;
    g.stages.push(QueryStage {
        operation: StageOperation::Source(second),
        inputs: vec![],
    });
    g.stages.push(QueryStage {
        operation: StageOperation::Join("Cross".into(), None),
        inputs: vec![2, 3],
    });
    let ops = postgres(
        r#"[
  {
    "Plan": {
      "Node Type": "Nested Loop",
      "Plan Rows": 1,
      "Plans": [
        {
          "Node Type": "Index Scan",
          "Relation Name": "goods",
          "Alias": "G",
          "Index Cond": "(\"G\".\"quoted field\" = 1)"
        },
        {
          "Node Type": "Future Scan",
          "Relation Name": "goods",
          "Subplan Name": "SubPlan 1"
        }
      ]
    }
  }
]"#,
    )
    .unwrap();
    // Only the explicitly qualified access can be linked to a source.
    let result = refine(&g, 4, &ops, true);
    assert_eq!(result[&0].accesses[0].predicates[0].fields, ["Период"]);
    assert_eq!(result[&0].accesses.len(), 1);
    assert!(result[&0].output_rows.is_none());
    assert!(!result.contains_key(&3));
    assert_eq!(ops[0].inputs[1].label.as_deref(), Some("SubPlan 1"));
    assert_eq!(result[&4].output_rows, Some(1.));
}

#[test]
fn coverage_depends_only_on_the_supplied_catalog() {
    // Evaluate the same decoded access before and after the index becomes visible.
    let xml = r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan">
  <QueryPlan>
    <RelOp PhysicalOp="Index Seek">
      <OutputList>
        <ColumnReference Column="period"/>
      </OutputList>
      <IndexScan>
        <Object Schema="[dbo]" Table="[goods]" Index="[ix]"/>
      </IndexScan>
    </RelOp>
  </QueryPlan>
</ShowPlanXML>"#;
    let ops = mssql(xml).unwrap();
    let mut c = catalog();
    assert_eq!(coverage(&ops[0], &c), Some(IndexCoverage::Unknown));
    c.get_mut("goods").unwrap().indexes.push(IndexFacts {
        name: "ix".into(),
        keys: vec!["period".into()],
        usable: true,
        ..Default::default()
    });
    assert_eq!(coverage(&ops[0], &c), Some(IndexCoverage::Covering));

    // A later catalog can lose evidence again, independently of earlier calls.
    assert_eq!(
        coverage(&ops[0], &Catalog::new()),
        Some(IndexCoverage::Unknown)
    );
    assert_eq!(ops[0].access, None);
}

#[test]
fn parameterized_access_keeps_only_the_local_self_join_field() {
    // Both aliases have both physical columns, so only their qualifiers identify the owner.
    let mut g = graph(both());
    let StageOperation::Source(source) = &mut g.stages[0].operation else {
        unreachable!()
    };
    source.labels = vec![
        ("period".into(), "Период".into()),
        ("warehouse".into(), "Склад".into()),
    ];
    let mut second = source.clone();
    second.alias = "B".into();
    second.occurrence = 13;
    g.stages.push(QueryStage {
        operation: StageOperation::Source(second),
        inputs: vec![],
    });
    g.stages.push(QueryStage {
        operation: StageOperation::Join("Inner".into(), None),
        inputs: vec![2, 3],
    });

    // Check native references from both provider formats and retain unsupported SQL verbatim.
    let pg = postgres(
        r#"[
  {
    "Plan": {
      "Node Type": "Index Scan",
      "Relation Name": "goods",
      "Alias": "G",
      "Index Cond": "(G.period = B.warehouse)",
      "Filter": "unknown_function(G.period) = 1"
    }
  }
]"#,
    )
    .unwrap();
    let ms = mssql(
        r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan">
  <QueryPlan>
    <RelOp PhysicalOp="Index Seek">
      <IndexScan>
        <Object Table="[goods]" Alias="[G]"/>
        <Predicate>
          <ScalarOperator ScalarString="[G].[period]=[B].[warehouse]">
            <ColumnReference Alias="[G]" Column="period"/>
            <ColumnReference Alias="[B]" Column="warehouse"/>
          </ScalarOperator>
        </Predicate>
      </IndexScan>
    </RelOp>
  </QueryPlan>
</ShowPlanXML>"#,
    )
    .unwrap();
    for ops in [&pg, &ms] {
        let result = refine(&g, 4, ops, true);
        assert_eq!(
            result[&0].accesses[0].predicates.len(),
            ops[0].predicates.len()
        );
        assert_eq!(result[&0].accesses[0].predicates[0].fields, ["Период"]);
        assert!(ops[0].predicates[0].expression.contains("warehouse"));
    }
    assert_eq!(
        pg[0].predicates[1].expression,
        "unknown_function(G.period) = 1"
    );
    assert!(pg[0].predicates[1].columns.is_empty());
}

#[test]
fn repeated_predicate_roles_keep_their_own_access_and_expression() {
    // Both bitmap indexes serve one occurrence and report the same native predicate role.
    let mut g = graph(both());
    let StageOperation::Source(source) = &mut g.stages[0].operation else {
        unreachable!()
    };
    source.labels = vec![
        ("period".into(), "Период".into()),
        ("warehouse".into(), "Склад".into()),
    ];
    let ops = postgres(r#"[{"Plan":{"Node Type":"Bitmap Heap Scan","Relation Name":"goods","Alias":"G","Plans":[
      {"Node Type":"BitmapAnd","Plans":[
        {"Node Type":"Bitmap Index Scan","Index Name":"ix_period","Index Cond":"(G.period > 5)"},
        {"Node Type":"Bitmap Index Scan","Index Name":"ix_warehouse","Index Cond":"(G.warehouse = 12)"}
      ]}
    ]}}]"#).unwrap();
    let evidence = refine(&g, 2, &ops, true);
    let mapped: Vec<_> = evidence[&0]
        .accesses
        .iter()
        .flat_map(|access| {
            access.predicates.iter().map(|mapping| {
                (
                    access.operator.index.as_deref(),
                    mapping.predicate.role.as_str(),
                    mapping.predicate.expression.as_str(),
                    mapping.fields[0].as_str(),
                )
            })
        })
        .collect();
    assert_eq!(
        mapped,
        [
            (Some("ix_period"), "Index Cond", "(G.period > 5)", "Период"),
            (
                Some("ix_warehouse"),
                "Index Cond",
                "(G.warehouse = 12)",
                "Склад"
            ),
        ]
    );
}

/// Only the final filter below a boundary represents the scan's emitted population.
#[test]
fn filtered_scan_below_limit_preserves_the_base_and_root_estimates() {
    let mut g = graph(both());
    g.stages.push(QueryStage {
        operation: StageOperation::Limit(1),
        inputs: vec![2],
    });
    let mut ops=postgres(r#"[{"Plan":{"Node Type":"Limit","Plan Rows":1,"Plans":[
      {"Node Type":"Seq Scan","Relation Name":"goods","Alias":"G","Plan Rows":42,"Filter":"G.period > 5"}
    ]}}]"#).unwrap();
    let result = refine(&g, 3, &ops, true);
    assert_eq!(result[&3].output_rows, Some(1.));
    assert_eq!(result[&1].output_rows, Some(42.));
    assert_eq!(result[&0].output_rows, None);
    // Mismatched boundaries, extra branches and missing predicates prevent attribution.
    assert!(!refine(&g, 3, &ops, false).contains_key(&1));
    ops[0].operation = "Aggregate".into();
    assert!(!refine(&g, 3, &ops, true).contains_key(&1));
    g.stages[3].operation = StageOperation::Aggregate(vec![]);
    assert_eq!(refine(&g, 3, &ops, true)[&1].output_rows, Some(42.));
    ops[0].inputs.push(Operator::default());
    assert!(!refine(&g, 3, &ops, true).contains_key(&1));
    ops[0].inputs.pop();
    ops[0].inputs[0].predicates.clear();
    assert!(!refine(&g, 3, &ops, true).contains_key(&1));
    // Removing the logical filter makes the unfiltered source equivalent.
    g.stages[2].inputs = vec![0];
    assert_eq!(refine(&g, 3, &ops, true)[&0].output_rows, Some(42.));
}

/// Check positive and negative stage labels for each provider on the same logical graph.
#[test]
fn labelled_attachment_precision_and_recall() {
    // Limit emits one row. The filtered input emits eight. Base and project are unlabelled.
    let mut g = graph(compare("period", ">=", "5"));
    g.stages.push(QueryStage {
        operation: StageOperation::Limit(1),
        inputs: vec![2],
    });
    let pg=postgres(r#"[{"Plan":{"Node Type":"Limit","Plan Rows":1,"Plans":[
        {"Node Type":"Seq Scan","Relation Name":"goods","Alias":"G","Plan Rows":8,"Filter":"G.period >= 5"}
    ]}}]"#).unwrap();
    let ms = mssql(
        r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan">
      <QueryPlan><RelOp PhysicalOp="Top" EstimateRows="1"><Top>
        <RelOp PhysicalOp="Table Scan" EstimateRows="8"><TableScan>
          <Object Table="[goods]" Alias="[G]"/>
          <Predicate><ScalarOperator ScalarString="[G].[period]&gt;=5"/></Predicate>
        </TableScan></RelOp>
      </Top></RelOp></QueryPlan></ShowPlanXML>"#,
    )
    .unwrap();
    let mut counts = [0usize; 3];
    for mut tree in [pg, ms] {
        // A hidden output or an unrelated access must not inherit the input estimate.
        for (same, alias, expected) in [
            (true, "G", [None, Some(8.), None, Some(1.)]),
            (false, "G", [None; 4]),
            (true, "other", [None, None, None, Some(1.)]),
        ] {
            tree[0].inputs[0].alias = Some(alias.into());
            let found = refine(&g, 3, &tree, same);
            for (id, truth) in expected.into_iter().enumerate() {
                let observed = found.get(&id).and_then(|item| item.output_rows);
                counts[0] += usize::from(truth.is_some() && truth == observed);
                counts[1] += usize::from(observed.is_some() && truth != observed);
                counts[2] += usize::from(truth.is_some() && truth != observed);
            }
        }
    }
    assert_eq!(
        counts,
        [6, 0, 0],
        "true positives, false positives, false negatives"
    );
}

#[test]
fn postgres_plan_details_are_optional_and_branch_local() {
    let ops = postgres(r#"[{"Plan":{"Node Type":"Aggregate","Strategy":"Sorted",
      "Group Key":["r.id","date_trunc('month', r.d)"],"Startup Cost":-1,"Plan Width":32,
      "Plans":[{"Node Type":"Hash Join","Join Type":"Inner","Total Cost":13.75,"Workers Planned":0}]}}]"#).unwrap();
    let op = &ops[0];
    let pg = op.postgres.as_ref().unwrap();
    assert_eq!(pg.startup_cost, None);
    assert_eq!(pg.total_cost, None);
    assert_eq!(pg.group_column(0).unwrap().column, "id");
    assert_eq!(pg.group_column(1), None);
    let catalog = Catalog::default();
    let local = labels::physical_line(op, &catalog);
    assert!(local.contains("Group Key: r.id, date_trunc('month', r.d)"));
    assert!(!labels::physical_header(op, &catalog).contains("month"));
    let child = labels::physical_header(&op.inputs[0], &catalog);
    assert!(child.contains("Total Cost: 13.75") && child.contains("Workers Planned: 0"));
    assert!(!child.contains("Strategy") && !child.contains("Width"));
}

#[test]
fn comparison_requires_unique_scan_and_separates_join_evidence() {
    let g = graph(both());
    let mut a = analyze(&g, &catalog());
    let preferred = IndexFinding::Sequential(AccessCost {
        rank: 1,
        cost: 10,
        ratio: Some(100),
        parameterized: false,
        joined: true,
        scans: 1,
        correlation: None,
        heap_pages: 5,
        reasons: vec![],
    });
    a.findings.insert(0, vec![preferred.clone()]);
    let scan = r#"{"Node Type":"Seq Scan","Relation Name":"goods","Alias":"G"}"#;
    let compare = |plan: &str, analysis: &Analysis| {
        let ops = postgres(&format!(r#"[{{"Plan":{plan}}}]"#)).unwrap();
        postgres_comparisons(&g, analysis, &ops, &refine(&g, 2, &ops, false))
    };
    let single = compare(scan, &a);
    assert!(single[&0].contains("Access path MATCH"));
    assert!(single[&0].contains("Join strategy unknown"));
    let repeated = format!(r#"{{"Node Type":"Append","Plans":[{scan},{scan}]}}"#);
    assert!(compare(&repeated, &a).is_empty());
    a.findings.get_mut(&0).unwrap().push(preferred);
    assert!(compare(scan, &a).is_empty());
}
