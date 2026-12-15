//! Duplicate elimination over resolved scalar and reference keys.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;
use support::*;

/// Apply duplicate elimination to the projected rows of a filtered read.
fn distinct(key: StageField, catalog: &Catalog) -> Option<f64> {
    // Use the shared warehouse and period restrictions to cap input rows.
    let mut graph = graph(both());
    graph.stages.push(QueryStage {
        operation: StageOperation::DistinctField(Box::new(key)),
        inputs: vec![2],
    });
    graph.roots[0].1 = 3;
    analyze(&graph, catalog).estimates[3].rows
}

/// A fixed key has one group only while the filtered input has rows.
#[test]
fn scalar_groups_respect_nulls_fixed_keys_and_input_size() {
    // A nonempty filter leaves only one warehouse.
    let mut c = catalog();
    assert_eq!(distinct(field("warehouse"), &c), Some(1.));
    // Include a NULL group and cap the result by the estimated input.
    let facts = c.get_mut("goods").unwrap();
    facts.columns.insert(
        "item".into(),
        ColumnFacts {
            distinct: Some(5.),
            null_fraction: Some(0.1),
            ..Default::default()
        },
    );
    assert_eq!(distinct(field("item"), &c), Some(6.));
    c.get_mut("goods").unwrap().rows = Some(100.);
    assert_eq!(distinct(field("item"), &c), Some(1.));
    c.get_mut("goods").unwrap().rows = Some(0.);
    assert_eq!(distinct(field("warehouse"), &c), Some(0.));
}

/// Joint reference diversity is known only when the component evidence suffices.
#[test]
fn composite_keys_require_complete_non_null_statistics() {
    // Both operations must use the same estimate for a single varying identity.
    let mut key = field("item");
    key.direct_key = false;
    key.columns = ["_fld7_type", "_fld7_rtref", "_fld7_rrref"]
        .map(String::from)
        .into();
    let mut c = catalog();
    let mut g = graph(both());
    g.stages.push(QueryStage {
        operation: StageOperation::Aggregate(vec![Some(key.clone())]),
        inputs: vec![1],
    });
    g.roots[0].1 = 3;
    for (ty, nulls, expected) in [
        (Some(1.), Some(0.), Some(7.)),
        (Some(2.), Some(0.), None),
        (Some(1.), Some(0.2), None),
        (None, Some(0.), None),
        (Some(1.), None, None),
    ] {
        // Vary type diversity and NULL evidence independently.
        for (name, count) in key.columns.iter().zip([Some(1.), ty, Some(7.)]) {
            c.get_mut("goods").unwrap().columns.insert(
                name.clone(),
                ColumnFacts {
                    distinct: count,
                    null_fraction: nulls,
                    ..Default::default()
                },
            );
        }
        assert_eq!(distinct(key.clone(), &c), expected);
        assert_eq!(analyze(&g, &c).estimates[3].rows, expected);
        // Live metadata can order the identity before both discriminators.
        let mut reordered = key.clone();
        reordered.columns.reverse();
        assert_eq!(distinct(reordered, &c), expected);
    }
}

/// Measured joint cardinality takes precedence over independent marginals.
#[test]
fn aggregate_matches_joint_keys_in_catalog_order() {
    let mut graph = graph(both());
    graph.stages[1].operation =
        StageOperation::Aggregate(vec![Some(field("warehouse")), Some(field("period"))]);
    let mut facts = catalog();
    let table = facts.get_mut("goods").unwrap();
    table.columns.get_mut("period").unwrap().distinct = Some(10.);
    table
        .joint_distinct
        .insert(vec!["period".into(), "warehouse".into()], 74.);
    assert_eq!(analyze(&graph, &facts).estimates[1].rows, Some(74.));
    // Return to the marginal estimate when the measured joint is absent.
    facts.get_mut("goods").unwrap().joint_distinct.clear();
    assert_eq!(analyze(&graph, &facts).estimates[1].rows, Some(500.));
}

#[test]
fn tuple_uses_only_varying_keys_and_caps_independent_domains() {
    let mut g = graph(both());
    g.stages[2].operation =
        StageOperation::DistinctFields(vec![field("warehouse"), field("period"), field("item")]);
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    t.columns.insert(
        "item".into(),
        ColumnFacts {
            distinct: Some(4.),
            null_fraction: Some(0.1),
            ..Default::default()
        },
    );
    t.columns.get_mut("period").unwrap().distinct = Some(10.);
    t.joint_distinct
        .insert(vec!["item".into(), "period".into()], 23.);
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[2].rows, Some(23.));
    assert_eq!(result.estimates[2].basis, EstimateBasis::JointGroups);
    c.get_mut("goods").unwrap().joint_distinct.clear();
    assert_eq!(analyze(&g, &c).estimates[2].rows, Some(50.));
    c.get_mut("goods").unwrap().rows = Some(1000.);
    assert_eq!(analyze(&g, &c).estimates[2].rows, Some(10.));
    c.get_mut("goods").unwrap().columns.remove("item");
    assert_eq!(analyze(&g, &c).estimates[2].rows, None);
}
