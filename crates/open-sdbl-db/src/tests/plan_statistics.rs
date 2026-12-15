//! Offline checks for explain maintenance scope and SQL generation.
use super::*;
use crate::plan::requirements::requirements;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::ColumnFacts;

/// Make a direct bound equality on one occurrence.
fn equality(column: &str) -> Box<StagePredicate> {
    let field = StageField {
        occurrence: 1,
        field: None,
        qualifier: None,
        name: column.into(),
        columns: vec![column.into()],
        direct_key: true,
        trimmed_text_equality: false,
        fixed_bytes: None,
    };
    Box::new(StagePredicate::Compare(
        field,
        "=".into(),
        StageOperand::Value {
            label: "1".into(),
            value: Some("1".into()),
        },
    ))
}

/// Resolve a predicate over a table with an unrelated projected column.
fn fixture(predicate: StagePredicate) -> QueryStages {
    let source = StageSource {
        projected: vec![],
        occurrence: 1,
        name: "Table".into(),
        object: None,
        alias: "t".into(),
        storage: vec!["t".into()],
        storage_aliases: vec![],
        direct: true,
        slice_key: None,
        extension_branches: Box::default(),
        movement_groups: None,
        columns: vec!["a".into(), "b".into(), "projected".into()],
        restricted: false,
        labels: vec![],
        predicates: vec![],
    };
    QueryStages {
        stages: vec![
            QueryStage {
                operation: StageOperation::Source(source),
                inputs: vec![],
            },
            QueryStage {
                operation: StageOperation::Filter(predicate),
                inputs: vec![0],
            },
        ],
        nested: vec![],
        roots: vec![("main".into(), 1)],
    }
}

/// Read the maintenance target for the direct fixture.
fn needed(predicate: StagePredicate) -> Needs {
    requirements(&fixture(predicate)).remove("t").unwrap()
}

/// Request each branch's own session columns without propagating outer predicates.
#[test]
fn extension_maintenance_is_local_to_each_table() {
    let mut graph = fixture(*equality("a"));
    let StageOperation::Source(source) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    source.direct = false;
    source.storage.push("tX1".into());
    source.extension_branches = Box::new([
        ExtensionBranch {
            table: "t".into(),
            equalities: vec![("area".into(), "1".into())],
        },
        ExtensionBranch {
            table: "tX1".into(),
            equalities: vec![],
        },
    ]);
    // Neither the projected column nor the predicate crosses the union boundary.
    let targets = requirements(&graph);
    assert_eq!(targets["t"].columns, ["area".into()].into());
    assert!(targets["tX1"].columns.is_empty());
}

/// Separate conjunctions from disjunctions and exclude projection-only fields.
#[test]
fn scope_follows_predicate_structure() {
    let conjunction = needed(StagePredicate::And(equality("b"), equality("a")));
    assert_eq!(conjunction.columns, ["a".into(), "b".into()].into());
    assert_eq!(conjunction.groups, [vec!["a".into(), "b".into()]].into());
    // An alternative branch must not expand the joint key.
    let alternatives = needed(StagePredicate::Or(equality("b"), equality("a")));
    assert_eq!(alternatives.columns, conjunction.columns);
    assert!(alternatives.groups.is_empty());
    assert!(
        needed(StagePredicate::And(equality("a"), equality("a")))
            .groups
            .is_empty()
    );
}

/// Collect only absent facts about known columns of a nonempty table.
#[test]
fn populated_unknown_and_empty_targets_are_skipped() {
    let target = needed(StagePredicate::And(equality("b"), equality("a")));
    let mut facts = TableFacts {
        rows: Some(12.),
        ..Default::default()
    };
    facts.columns.insert(
        "a".into(),
        ColumnFacts {
            distinct: Some(2.),
            ..Default::default()
        },
    );
    assert!(target.missing(&facts).columns.is_empty());
    assert!(target.missing(&facts).groups.is_empty());
    // Confirm the second column through the catalog before scheduling it.
    facts.columns.insert("b".into(), ColumnFacts::default());
    assert_eq!(target.missing(&facts).columns, ["b".into()].into());
    assert_eq!(target.missing(&facts).groups, target.groups);
    facts
        .joint_distinct
        .insert(vec!["a".into(), "b".into()], 7.);
    assert!(target.missing(&facts).groups.is_empty());
    facts.rows = Some(0.);
    assert!(target.missing(&facts).columns.is_empty());
}

/// Keep database identifiers quoted even when metadata contains delimiters.
#[test]
fn qualified_names_and_columns_are_escaped() {
    let keys = vec!["a\"b".into(), "c]d".into()];
    assert!(pg_create("t\"x", &keys).ends_with(r#"ON "a""b", "c]d" FROM public."t""x""#));
    assert!(ms_create("t]x", &keys).ends_with(r#"ON [dbo].[t]]x] ([a"b], [c]]d])"#));
    // Preserve component boundaries even when the concatenated bytes match.
    assert_ne!(
        stat_name("ab", &["c".into()]),
        stat_name("a", &["bc".into()])
    );
}

/// Rank statistics apply only to a fully bound slice on the nullable side.
#[test]
fn slice_statistics_follow_the_join_and_enforced_keys() {
    use open_sdbl_plan::IndexFacts;
    let mut graph = fixture(*equality("a"));
    let StageOperation::Source(source) = &graph.stages[0].operation else {
        unreachable!()
    };
    let mut slice = source.clone();
    slice.direct = false;
    slice.occurrence = 2;
    slice.storage = vec!["register".into()];
    slice.slice_key = Some(Box::new(SliceKey {
        partition: vec!["a".into(), "area".into()],
        period: "period".into(),
        fixed: vec!["area".into()],
    }));
    graph.stages[1] = QueryStage {
        operation: StageOperation::Source(slice),
        inputs: vec![],
    };
    assert!(!requirements(&graph).contains_key("register"));

    // One session equality and one join equality cover both dimensions.
    let StagePredicate::Compare(left, _, _) = *equality("a") else {
        unreachable!()
    };
    let mut right = left.clone();
    right.occurrence = 2;
    let predicate = StagePredicate::Compare(left, "=".into(), StageOperand::Field(Box::new(right)));
    graph.stages.push(QueryStage {
        operation: StageOperation::Join("Left".into(), Some(predicate)),
        inputs: vec![0, 1],
    });
    graph.roots[0].1 = 2;
    let needs = requirements(&graph).remove("register").unwrap();
    let mut facts = TableFacts {
        rows: Some(50.),
        ..Default::default()
    };
    let keys = vec![
        String::from("a"),
        String::from("area"),
        String::from("period"),
    ];
    for key in &keys {
        facts.columns.insert(key.clone(), ColumnFacts::default());
    }
    assert_eq!(needs.missing(&facts).groups, [keys.clone()].into());
    // A nullable period needs evidence even with a unique index.
    facts.indexes.push(IndexFacts {
        unique: true,
        usable: true,
        keys,
        ..Default::default()
    });
    assert_eq!(needs.missing(&facts).groups.len(), 1);
    facts.columns.get_mut("period").unwrap().not_null = true;
    assert!(needs.missing(&facts).groups.is_empty());
    assert!(needs.missing(&facts).columns.is_empty());
}

/// PostgreSQL may narrow a wide movement key only with positive singleton evidence.
#[test]
fn movement_maintenance_rechecks_width_and_reuses_measured_subsets() {
    let keys: Vec<String> = (0..9).map(|i| format!("d{i}")).collect();
    let mut target = Needs::default();
    target.movements.insert(keys.clone());
    target.columns.extend(keys.iter().cloned());
    let mut facts = TableFacts {
        rows: Some(500.),
        ..Default::default()
    };
    for key in &keys {
        facts.columns.insert(key.clone(), ColumnFacts::default());
    }
    // Before the marginal reload every unknown column stays in the requested key.
    let initial = target.missing_for(&facts, true);
    assert_eq!(initial.groups, [keys.clone()].into());
    assert!(Needs::default().follow_up(&initial).is_none());
    facts.columns.insert(
        "d0".into(),
        ColumnFacts {
            distinct: Some(1.),
            null_fraction: Some(0.),
            ..Default::default()
        },
    );
    let reduced = keys[1..].to_vec();
    // A follow-up never retries individual columns or the same joint key.
    let remaining = target.missing_for(&facts, true);
    let next = initial.follow_up(&remaining).unwrap();
    assert_eq!(next.groups, [reduced.clone()].into());
    assert!(next.columns.is_empty());
    assert!(next.follow_up(&remaining).is_none());
    assert_eq!(
        target.missing_for(&facts, false).groups,
        [keys.clone()].into()
    );
    // Existing joint evidence prevents a duplicate request on replay.
    facts.joint_distinct.insert(reduced, 15.);
    assert!(target.missing_for(&facts, true).groups.is_empty());
    target.groups.insert(keys.clone());
    assert_eq!(target.missing_for(&facts, true).groups, [keys].into());
}

#[test]
fn lookup_statistics_and_redacted_filter_evidence() {
    use open_sdbl_plan::{Catalog, TableFacts, analyze};
    let StagePredicate::Compare(key, _, _) = *equality("owner") else {
        unreachable!()
    };
    let lookup = StagePredicate::ReferenceFilter {
        path: "T.Owner.Code".into(),
        op: "=".into(),
        lookup: Some(Box::new(ReferenceLookup {
            key,
            table: "owners".into(),
            identifier: "id".into(),
            column: "code".into(),
            value: "secret".into(),
        })),
    };
    let graph = fixture(StagePredicate::And(Box::new(lookup), equality("flag")));
    let needs = requirements(&graph);
    assert_eq!(needs["owners"].columns, ["id".into(), "code".into()].into());
    assert_eq!(needs["t"].columns, ["owner".into(), "flag".into()].into());
    let stats = |n| ColumnFacts {
        distinct: Some(n),
        null_fraction: Some(0.),
        ..Default::default()
    };
    let mut catalog = Catalog::from([
        (
            "t".into(),
            TableFacts {
                rows: Some(1000.),
                columns: [("owner".into(), stats(10.)), ("flag".into(), stats(2.))].into(),
                ..Default::default()
            },
        ),
        (
            "owners".into(),
            TableFacts {
                rows: Some(10.),
                columns: [("id".into(), stats(10.))].into(),
                ..Default::default()
            },
        ),
    ]);
    let plan = analyze(&graph, &catalog);
    assert_eq!(plan.estimates[1].rows, None);
    assert!(
        plan.filter_details[&1][0]
            .contains("T.Owner.Code = ? (insufficient target field statistics)")
    );
    catalog.get_mut("owners").unwrap().columns.insert(
        "code".into(),
        ColumnFacts {
            frequent: vec![("secret   ".into(), 0.2)],
            ..stats(5.)
        },
    );
    let plan = analyze(&graph, &catalog);
    assert_eq!(plan.estimates[1].rows, Some(100.));
    let lines = plan.filter_details[&1].join("\n");
    assert!(
        lines.contains("uniform join keys")
            && lines.contains("AND flag = ?")
            && !lines.contains("secret"),
        "{lines}"
    );
}

#[test]
fn filter_details_keep_disjunctions_grouped_and_separate_unsupported_paths() {
    let path = StagePredicate::ReferenceFilter {
        path: "T.Owner.Parent.Code".into(),
        op: "=".into(),
        lookup: None,
    };
    let graph = fixture(StagePredicate::And(
        Box::new(path),
        Box::new(StagePredicate::Or(equality("a"), equality("b"))),
    ));
    let plan = open_sdbl_plan::analyze(&graph, &Default::default());
    let lines = &plan.filter_details[&1];
    assert!(lines[0].contains("unsupported reference comparison"));
    assert!(lines[1].contains("AND ( a = ? (column statistics unavailable)"));
    assert!(lines[2].contains("OR b = ? (column statistics unavailable))"));
    assert_eq!(plan.estimates[1].rows, None);
}

#[test]
fn having_requests_marginals_without_joint_statistics() {
    let inputs = ["amount", "weight"].map(|name| {
        let StagePredicate::Compare(field, _, _) = *equality(name) else {
            unreachable!()
        };
        AggregateFactor {
            field,
            null_as_zero: true,
        }
    });
    let needs = needed(StagePredicate::AggregateZero {
        label: "SUM(...) <> ?".into(),
        test: AggregateTest::Product(inputs.into()),
        nonzero: true,
    });
    assert_eq!(needs.columns, ["amount".into(), "weight".into()].into());
    assert!(needs.groups.is_empty());
}

#[test]
fn period_and_distinct_tuple_request_separate_domains() {
    let field = |name: &str| {
        let StagePredicate::Compare(f, ..) = *equality(name) else {
            unreachable!()
        };
        f
    };
    let mut graph = fixture(StagePredicate::IndexRange(
        field("period"),
        "range".into(),
        Box::new(["1".into(), "9".into()]),
    ));
    graph.stages.push(QueryStage {
        operation: StageOperation::DistinctFields(vec![field("b"), field("a")]),
        inputs: vec![1],
    });
    let target = requirements(&graph).remove("t").unwrap();
    assert_eq!(
        target.columns,
        ["a", "b", "period"].map(String::from).into()
    );
    assert_eq!(target.groups, [vec!["a".into(), "b".into()]].into());
}

#[test]
fn paired_lookup_collects_only_member_pair_and_estimates_without_exposing_type() {
    let StagePredicate::Compare(mut key, ..) = *equality("scenario") else {
        unreachable!()
    };
    key.direct_key = false;
    key.columns = vec!["rtref".into(), "rrref".into()];
    let lookup = StagePredicate::CompoundEquality(key, "0x00000035".into(), None);
    let target = needed(StagePredicate::And(
        Box::new(lookup.clone()),
        equality("active"),
    ));
    assert_eq!(target.groups, [vec!["rrref".into(), "rtref".into()]].into());
    let g = fixture(lookup);
    let mut facts = open_sdbl_plan::Catalog::new();
    let t = facts.entry("t".into()).or_default();
    t.rows = Some(1000.);
    for (name, n) in [("rtref", 2.), ("rrref", 10.)] {
        t.columns.insert(
            name.into(),
            ColumnFacts {
                distinct: Some(n),
                null_fraction: Some(0.),
                ..Default::default()
            },
        );
    }
    t.joint_distinct
        .insert(vec!["rrref".into(), "rtref".into()], 16.);
    let result = open_sdbl_plan::analyze(&g, &facts);
    assert_eq!(result.estimates[1].rows, Some(62.5));
    let label = result.filter_details[&1].join(" ");
    assert!(label.contains("uniform joint density") && !label.contains("00000035"));
    facts.get_mut("t").unwrap().joint_distinct.clear();
    assert_eq!(
        open_sdbl_plan::analyze(&g, &facts).estimates[1].rows,
        Some(50.)
    );
    facts.get_mut("t").unwrap().columns.remove("rtref");
    assert_eq!(open_sdbl_plan::analyze(&g, &facts).estimates[1].rows, None);
}
