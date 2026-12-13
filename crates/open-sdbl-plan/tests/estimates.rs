//! Cardinality estimates and stage semantics.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;
use support::*;

#[test]
fn an_unlisted_numeric_value_requires_consistent_residual_statistics() {
    // One measured key has two decimal spellings. Only distinct numeric values count.
    let mut c = catalog();
    let g = graph(compare("warehouse", "=", "9"));
    for (ndv, mass, expected) in [
        (Some(4.), 0.25, Some(1250.)),
        (None, 0.25, None),
        (Some(1.), 0.25, None),
        (Some(4.), 0.4375, None),
        (Some(1.), 0.4375, Some(0.)),
        (Some(f64::NAN), 0.25, None),
    ] {
        let column = c
            .get_mut("goods")
            .unwrap()
            .columns
            .get_mut("warehouse")
            .unwrap();
        column.ordering = Some(ValueOrder::Number);
        column.frequent = vec![("1".into(), mass), ("1e0".into(), mass)];
        column.null_fraction = Some(0.125);
        column.distinct = ndv;
        assert_eq!(
            analyze(&g, &c).estimates[1].rows,
            expected,
            "{ndv:?} / {mass}"
        );
    }
}

#[test]
fn estimated_join_and_groups_preserve_outer_and_empty_inputs() {
    // Create independent left and right source occurrences with distinct row counts.
    let mut g = graph(both());
    g.stages.truncate(1);
    let StageOperation::Source(src) = &g.stages[0].operation else {
        unreachable!()
    };
    let mut rhs = src.clone();
    rhs.occurrence = 13;
    rhs.alias = "B".into();
    rhs.storage = vec!["other".into()];
    g.stages.push(QueryStage {
        operation: StageOperation::Source(rhs),
        inputs: vec![],
    });
    let mut other = field("warehouse");
    other.occurrence = 13;
    g.stages.push(QueryStage {
        operation: StageOperation::Join(
            "Left".into(),
            Some(StagePredicate::Compare(
                field("warehouse"),
                "=".into(),
                StageOperand::Field(Box::new(other)),
            )),
        ),
        inputs: vec![0, 1],
    });
    g.stages.push(QueryStage {
        operation: StageOperation::Aggregate(vec![Some(field("warehouse"))]),
        inputs: vec![2],
    });
    let mut c = catalog();
    let mut right = catalog().remove("goods").unwrap();
    right.rows = Some(100.);
    c.insert("other".into(), right);
    let estimates = analyze(&g, &c).estimates;
    assert_eq!(estimates[2].rows, Some(20000.));
    assert_eq!(estimates[3].rows, Some(50.));
    // Check the preserved side and the empty-input bound.
    c.get_mut("other").unwrap().rows = Some(0.);
    assert_eq!(analyze(&g, &c).estimates[2].rows, Some(10000.));
    c.get_mut("goods").unwrap().rows = Some(0.);
    c.get_mut("goods").unwrap().columns.clear();
    assert_eq!(analyze(&g, &c).estimates[3].rows, Some(0.));
}

#[test]
fn normalized_string_statistics_preserve_case_and_ignore_only_trailing_spaces() {
    // Use normalized equality and include values differing in case and whitespace.
    let mut condition = compare("code", "=", "A ");
    let StagePredicate::Compare(f, _, _) = &mut condition else {
        unreachable!()
    };
    f.direct_key = false;
    f.trimmed_text_equality = true;
    let g = graph(condition);
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    t.indexes.push(IndexFacts {
        name: "code_idx".into(),
        keys: vec!["code".into()],
        usable: true,
        ..Default::default()
    });
    t.columns.insert(
        "code".into(),
        ColumnFacts {
            frequent: vec![
                ("A".into(), 0.125),
                ("A  ".into(), 0.25),
                ("a".into(), 0.0625),
                (" A".into(), 0.0625),
                ("A\t".into(), 0.125),
            ],
            null_fraction: Some(0.125),
            distinct: Some(15.),
            ..Default::default()
        },
    );
    let a = analyze(&g, &c);
    assert_eq!(a.estimates[1].rows, Some(3750.));
    assert!(
        !a.findings
            .values()
            .flatten()
            .any(|line| matches!(line, IndexFinding::Candidate {name, ..} if name == "code_idx"))
    );
    let mut g = g;
    let StageOperation::Filter(StagePredicate::Compare(_, _, StageOperand::Value { value, .. })) =
        &mut g.stages[1].operation
    else {
        unreachable!()
    };
    // Exercise residual density and missing column evidence.
    *value = Some("unlisted".into());
    assert_eq!(analyze(&g, &c).estimates[1].rows, Some(250.));
    c.get_mut("goods").unwrap().columns.clear();
    assert_eq!(analyze(&g, &c).estimates[1].rows, None);
}

#[test]
fn repeated_equality_and_grouping_use_the_filtered_population() {
    // Repeat the same equality both within one conjunction and on the next stage.
    let p = compare("warehouse", "=", "12");
    let mut g = graph(StagePredicate::And(
        Box::new(p.clone()),
        Box::new(p.clone()),
    ));
    g.stages.push(QueryStage {
        operation: StageOperation::Filter(p),
        inputs: vec![2],
    });
    g.stages.push(QueryStage {
        operation: StageOperation::Aggregate(vec![Some(field("warehouse"))]),
        inputs: vec![3],
    });

    g.roots[0].1 = 4;

    // The projected rows retain their fixed key, including for an empty base.
    let mut c = catalog();
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].rows, Some(200.));
    assert_eq!(result.estimates[3].rows, Some(200.));
    assert_eq!(result.estimates[4].rows, Some(1.));
    c.get_mut("goods").unwrap().rows = Some(0.);
    assert_eq!(analyze(&g, &c).estimates[4].rows, Some(0.));
}

#[test]
fn numeric_bounds_preserve_decimal_precision_and_sign() {
    // Put the entire population at a single known numeric point.
    for (point, op, bound, rows) in [
        ("9007199254740992", "<", "9007199254740993", 10000.),
        ("9007199254740992", ">=", "9007199254740993", 0.),
        ("1.0000000000000000001", ">", "1", 10000.),
        ("-1.0000000000000000001", "<", "-1", 10000.),
        ("-0.00", "=", "0e8", 10000.),
        ("+012.3000", "=", "1.23e1", 10000.),
    ] {
        let mut c = catalog();
        let col = c
            .get_mut("goods")
            .unwrap()
            .columns
            .get_mut("period")
            .unwrap();
        col.histogram.clear();
        col.frequent = vec![(point.into(), 1.)];
        assert_eq!(
            analyze(&graph(compare("period", op, bound)), &c).estimates[1].rows,
            Some(rows),
            "{point} {op} {bound}"
        );
    }

    // Exercise the same comparator when all evidence comes from histogram bounds.
    let mut c = catalog();
    c.get_mut("goods")
        .unwrap()
        .columns
        .get_mut("period")
        .unwrap()
        .histogram = vec![
        ("9007199254740992".into(), 0.25),
        ("9007199254740993".into(), 1.),
    ];
    assert_eq!(
        analyze(&graph(compare("period", "<=", "9007199254740992")), &c).estimates[1].rows,
        Some(2500.)
    );
}

#[test]
fn nullable_join_side_does_not_keep_its_fixed_grouping_key() {
    // The left side has 10,000 rows, while the filtered right side carries one fixed warehouse.
    let mut g = graph(compare("warehouse", "=", "12"));
    let StageOperation::Source(source) = &g.stages[0].operation else {
        unreachable!()
    };
    let mut left = source.clone();
    left.occurrence = 13;
    left.alias = "B".into();
    g.stages.push(QueryStage {
        operation: StageOperation::Source(left),
        inputs: vec![],
    });
    g.stages.push(QueryStage {
        operation: StageOperation::Join("Cross".into(), None),
        inputs: vec![3, 2],
    });
    g.stages.push(QueryStage {
        operation: StageOperation::Aggregate(vec![Some(field("warehouse"))]),
        inputs: vec![4],
    });
    g.roots[0].1 = 5;
    let c = catalog();
    assert_eq!(
        analyze(&g, &c).estimates[5].basis,
        EstimateBasis::FixedGroups
    );

    // An outer join can introduce null for the same key on unmatched rows.
    let mut other = field("warehouse");
    other.occurrence = 13;
    let on = StagePredicate::Compare(
        field("warehouse"),
        "=".into(),
        StageOperand::Field(Box::new(other)),
    );
    g.stages[4].operation = StageOperation::Join("Left".into(), Some(on));
    assert_eq!(analyze(&g, &c).estimates[5].basis, EstimateBasis::Groups);
}

#[test]
fn filters_and_projections_use_catalog_statistics_offline() {
    // Verify cardinalities before consulting any provider plan.
    let cat = catalog();
    let g = graph(compare("warehouse", "=", "12"));
    let a = analyze(&g, &cat);
    assert_eq!(a.estimates[1].rows, Some(200.));
    assert_eq!(a.estimates[2].rows, Some(200.));
    let g = graph(both());
    assert!(analyze(&g, &Catalog::new()).estimates[0].rows.is_none());
    let a = analyze(&g, &cat);
    assert_eq!(a.estimates[1].rows, Some(100.));
}

#[test]
fn filters_respect_proven_equalities_and_contradictions() {
    // Compare the same conditions in one WHERE and across a separation boundary.
    let mut c = catalog();
    c.get_mut("goods")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap()
        .ordering = Some(ValueOrder::Number);
    let initial = compare("warehouse", "=", "12");
    for (op, value, rows) in [
        ("=", "13", 0.),
        ("=", "12.00", 200.),
        (">", "13", 0.),
        ("<=", "12", 200.),
    ] {
        let condition = compare("warehouse", op, value);
        let mut split = graph(initial.clone());
        split.stages[1].operation = StageOperation::SeparationFilter(initial.clone());
        split.stages[2].operation = StageOperation::Filter(condition.clone());
        let combined = graph(StagePredicate::And(
            Box::new(condition),
            Box::new(initial.clone()),
        ));
        assert_eq!(analyze(&split, &c).estimates[2].rows, Some(rows));
        assert_eq!(analyze(&combined, &c).estimates[1].rows, Some(rows));
    }

    // Logical contradiction proves zero even when the base cardinality is unknown.
    c.get_mut("goods").unwrap().rows = None;
    let contradictory = graph(StagePredicate::And(
        Box::new(initial),
        Box::new(compare("warehouse", "=", "13")),
    ));
    let estimates = analyze(&contradictory, &c).estimates;
    assert_eq!(estimates[2].rows, Some(0.));
    assert_eq!(estimates[2].basis, EstimateBasis::Contradiction);

    // Differently spelled text may compare equal under the database collation.
    let goods = c.get_mut("goods").unwrap();
    goods.rows = Some(10_000.);
    goods.columns.get_mut("warehouse").unwrap().ordering = Some(ValueOrder::CollatedText);
    assert_eq!(analyze(&contradictory, &c).estimates[2].rows, None);
}

#[test]
fn joint_density_obeys_less_restrictive_estimates() {
    // Twenty distinct pairs can coexist with ten warehouses and a rare warehouse value.
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    t.columns.get_mut("warehouse").unwrap().distinct = Some(10.);
    t.joint_distinct
        .insert(vec!["period".into(), "warehouse".into()], 20.);
    let warehouse = compare("warehouse", "=", "12");
    let period = compare("period", "=", "5");
    let both = graph(StagePredicate::And(
        Box::new(warehouse.clone()),
        Box::new(period.clone()),
    ));
    let mut split = graph(warehouse.clone());
    split.stages[1].operation = StageOperation::SeparationFilter(warehouse.clone());
    split.stages[2].operation = StageOperation::Filter(period);
    for (rows, basis) in [
        (200., EstimateBasis::ConjunctBound),
        (100., EstimateBasis::JointDistinct),
    ] {
        let estimates = analyze(&both, &c).estimates;
        assert_eq!((estimates[1].rows, estimates[1].basis), (Some(rows), basis));
        assert_eq!(analyze(&split, &c).estimates[2].rows, Some(rows));
        c.get_mut("goods")
            .unwrap()
            .joint_distinct
            .insert(vec!["period".into(), "warehouse".into()], 100.);
    }
}

#[test]
fn full_outer_join_counts_unmatched_rows_on_both_sides() {
    // A null-only join key cannot match a row, even without a distinct count.
    let mut c = catalog();
    let mut other = catalog().remove("goods").unwrap();
    other.rows = Some(120.);
    c.insert("other".into(), other);
    let left = c.get_mut("goods").unwrap();
    left.rows = Some(100.);
    let column = left.columns.get_mut("warehouse").unwrap();
    column.distinct = None;
    column.null_fraction = Some(1.);
    column.frequent.clear();
    let mut g = graph(both());
    let StageOperation::Source(source) = &g.stages[0].operation else {
        unreachable!()
    };
    let mut rhs = source.clone();
    rhs.occurrence = 13;
    rhs.alias = "B".into();
    rhs.storage = vec!["other".into()];
    g.stages[1] = QueryStage {
        operation: StageOperation::Source(rhs),
        inputs: vec![],
    };
    let mut key = field("warehouse");
    key.occurrence = 13;
    let predicate = StagePredicate::Compare(
        field("warehouse"),
        "=".into(),
        StageOperand::Field(Box::new(key)),
    );
    for (kind, rows) in [
        ("Inner", 0.),
        ("Left", 100.),
        ("Right", 120.),
        ("Full", 220.),
    ] {
        g.stages[2] = QueryStage {
            operation: StageOperation::Join(kind.into(), Some(predicate.clone())),
            inputs: vec![0, 1],
        };
        assert_eq!(analyze(&g, &c).estimates[2].rows, Some(rows), "{kind}");
    }

    // The right key alone can prove that the full join preserves both entire inputs.
    c.get_mut("goods").unwrap().columns.remove("warehouse");
    let right = c.get_mut("other").unwrap();
    right.columns.get_mut("warehouse").unwrap().null_fraction = Some(1.);
    assert_eq!(analyze(&g, &c).estimates[2].rows, Some(220.));
}

#[test]
fn three_correlated_keys_respect_estimates_of_their_proper_subsets() {
    // All three marginals have density 0.1. Pairwise evidence decides whether they correlate.
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    for column in ["a", "b", "c"] {
        t.columns.insert(
            column.into(),
            ColumnFacts {
                distinct: Some(10.),
                ..Default::default()
            },
        );
    }
    t.joint_distinct
        .insert(vec!["a".into(), "b".into(), "c".into()], 10.);
    let pair = StagePredicate::And(
        Box::new(compare("b", "=", "1")),
        Box::new(compare("c", "=", "1")),
    );
    let triple = graph(StagePredicate::And(
        Box::new(pair.clone()),
        Box::new(compare("a", "=", "1")),
    ));
    let pair = graph(pair);
    assert_eq!(
        analyze(&triple, &c).estimates[1].rows,
        analyze(&pair, &c).estimates[1].rows
    );

    // With measured density for every pair, each less restrictive estimate now permits 1000.
    for (a, b) in [("a", "b"), ("b", "c"), ("a", "c")] {
        c.get_mut("goods")
            .unwrap()
            .joint_distinct
            .insert(vec![a.into(), b.into()], 10.);
    }
    assert_eq!(analyze(&triple, &c).estimates[1].rows, Some(1000.));
}

#[test]
fn an_impossible_alternative_does_not_constrain_a_surviving_one() {
    let mut c = catalog();
    c.get_mut("goods")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap()
        .ordering = Some(ValueOrder::Number);

    // Separation already guarantees the second alternative and excludes the first one.
    let mut g = graph(compare("warehouse", "=", "12"));
    g.stages[2].operation = StageOperation::Filter(StagePredicate::Or(
        Box::new(compare("warehouse", "=", "13")),
        Box::new(compare("warehouse", "=", "12.0")),
    ));
    assert_eq!(analyze(&g, &c).estimates[2].rows, Some(200.));
}

/// Eliminate only unsatisfiable conjunctions and keep unknown values conservative.
#[test]
fn null_comparison_prunes_one_branch_even_without_table_statistics() {
    let null = StagePredicate::NullComparison(Box::new(field("period")), "=".into(), "&p".into());
    let impossible = StagePredicate::And(Box::new(null.clone()), Box::new(both()));
    let analysis = analyze(&graph(impossible), &Catalog::new());
    assert_eq!(analysis.estimates[2].rows, Some(0.));
    assert!(analysis.findings.is_empty());
    // An alternative with a measured frequency still contributes its original rows.
    let either = StagePredicate::Or(Box::new(null), Box::new(compare("warehouse", "=", "12")));
    assert_eq!(
        analyze(&graph(either), &catalog()).estimates[2].rows,
        Some(200.)
    );
    let unbound = StagePredicate::Compare(
        field("warehouse"),
        "=".into(),
        StageOperand::Value {
            label: "&p".into(),
            value: None,
        },
    );
    assert_eq!(analyze(&graph(unbound), &catalog()).estimates[2].rows, None);
}

/// An optional filter either admits all rows or uses the remaining field comparison.
#[test]
fn truth_parameters_prune_only_their_own_branch() {
    for value in [Some(true), Some(false), None] {
        let parameter = Box::new(StagePredicate::Truth {
            label: "&show".into(),
            value,
        });
        let condition = Box::new(compare("warehouse", "=", "12"));
        // Test an OR guard and an AND gate with the same binding.
        let alternative = graph(StagePredicate::Or(parameter.clone(), condition.clone()));
        let required = graph(StagePredicate::And(condition, parameter));
        let enabled = value == Some(true);
        assert_eq!(
            analyze(&alternative, &catalog()).estimates[2].rows,
            Some(if enabled { 10000. } else { 200. })
        );
        assert_eq!(
            analyze(&required, &catalog()).estimates[2].rows,
            Some(if enabled { 200. } else { 0. })
        );
    }
}

/// An enabled OR guard removes only its own restriction, preserving session filters.
#[test]
fn enabled_alternative_keeps_common_conjuncts() {
    let optional = StagePredicate::Or(
        Box::new(compare("period", ">=", "5")),
        Box::new(StagePredicate::Truth {
            label: "&all".into(),
            value: Some(true),
        }),
    );
    let graph = graph(StagePredicate::And(
        Box::new(compare("warehouse", "=", "12")),
        Box::new(optional),
    ));
    // Only the warehouse frequency applies to the complete population.
    assert_eq!(analyze(&graph, &catalog()).estimates[2].rows, Some(200.));
}

/// Only typed Boolean constraints can prove a contradiction from these spellings.
#[test]
fn boolean_contradictions_require_catalog_evidence() {
    let graph = graph(StagePredicate::And(
        Box::new(compare("deleted", "=", "true")),
        Box::new(compare("deleted", "=", "false")),
    ));
    let mut facts = catalog();
    assert_eq!(analyze(&graph, &facts).estimates[2].rows, None);
    // A type alone is enough. No histogram or table cardinality is needed.
    let table = facts.get_mut("goods").unwrap();
    table.rows = None;
    table.columns.insert(
        "deleted".into(),
        ColumnFacts {
            ordering: Some(ValueOrder::Boolean),
            ..Default::default()
        },
    );
    assert_eq!(analyze(&graph, &facts).estimates[2].rows, Some(0.));
}
