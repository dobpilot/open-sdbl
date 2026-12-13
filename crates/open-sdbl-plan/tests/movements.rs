//! Group estimates over active, session-scoped register movements.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;
use support::*;

/// Reuse the goods fixture as an expanded source with two mandatory equalities.
fn movements(dimensions: &[&[&str]]) -> (QueryStages, Catalog) {
    // Drop the sample filter and project only the register result.
    let mut g = graph(both());
    g.stages.remove(1);
    g.stages[1].inputs = vec![0];
    g.roots[0].1 = 1;
    let StageOperation::Source(source) = &mut g.stages[0].operation else {
        unreachable!()
    };
    source.direct = false;
    source.movement_groups = Some(Box::new(MovementGroups {
        dimensions: dimensions
            .iter()
            .map(|field| field.iter().map(|name| name.to_string()).collect())
            .collect(),
        recorder: vec![],
        derived_period: false,
        equalities: vec![
            ("active".into(), "true".into()),
            ("warehouse".into(), "12".into()),
        ],
    }));

    // Half of the 200 movements in this warehouse are estimated active.
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    for (name, count) in [("active", 2.), ("item", 12.), ("type", 3.)] {
        t.columns.insert(
            name.into(),
            ColumnFacts {
                distinct: Some(count),
                null_fraction: Some(0.),
                ..Default::default()
            },
        );
    }
    (g, c)
}

/// Retained nullable dimensions count one NULL group, and fixed keys contribute no diversity.
#[test]
fn independent_dimensions_are_capped_by_eligible_movements() {
    // Count each key once even if two aliases refer to it.
    let (g, mut c) = movements(&[&["warehouse"], &["item"], &["type"], &["type"]]);
    c.get_mut("goods")
        .unwrap()
        .columns
        .get_mut("item")
        .unwrap()
        .null_fraction = Some(0.1);
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].basis, EstimateBasis::MovementGroups);
    assert_eq!(result.estimates[1].rows, Some(39.));
    // The full group product exceeds the smaller filtered population.
    c.get_mut("goods").unwrap().rows = Some(1000.);
    assert_eq!(analyze(&g, &c).estimates[1].rows, Some(10.));
}

/// A composite reference requires joint evidence when multiple components vary.
#[test]
fn joint_evidence_describes_the_entire_composite_key() {
    let (g, mut c) = movements(&[&["type", "item"]]);
    assert_eq!(analyze(&g, &c).estimates[1].rows, None);
    // A sorted joint domain remains usable without the individual histogram.
    let t = c.get_mut("goods").unwrap();
    t.columns.remove("item");
    t.joint_distinct
        .insert(vec!["item".into(), "type".into()], 15.);
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].basis, EstimateBasis::MovementJoint);
    assert_eq!(result.estimates[1].rows, Some(15.));
}

/// Missing evidence remains unknown unless an empty population determines the result.
#[test]
fn missing_statistics_and_empty_inputs_stay_distinct() {
    // A field with no distribution cannot provide an estimated group count.
    let (g, mut c) = movements(&[&["missing"]]);
    assert_eq!(analyze(&g, &c).estimates[1].rows, None);
    c.get_mut("goods").unwrap().rows = Some(0.);
    assert_eq!(analyze(&g, &c).estimates[1].rows, Some(0.));
    // A known domain does not make up for absent activity statistics.
    let (g, mut c) = movements(&[&["item"]]);
    c.get_mut("goods").unwrap().columns.remove("active");
    assert_eq!(analyze(&g, &c).estimates[1].rows, None);
}

/// A joint count can describe only the variable components of a larger projection.
#[test]
fn constants_do_not_hide_narrower_joint_evidence() {
    // Drop the constant tag before looking up the remaining joint domain.
    let (g, mut c) = movements(&[&["tag", "type", "item"]]);
    let t = c.get_mut("goods").unwrap();
    t.columns.insert(
        "tag".into(),
        ColumnFacts {
            distinct: Some(1.),
            null_fraction: Some(0.),
            ..Default::default()
        },
    );
    let keys = vec!["item".to_owned(), "type".to_owned()];
    t.joint_distinct.insert(keys.clone(), 21.);
    assert_eq!(analyze(&g, &c).estimates[1].rows, Some(21.));
    // Invalid evidence cannot turn the virtual source into an estimated empty result.
    c.get_mut("goods")
        .unwrap()
        .joint_distinct
        .insert(keys, f64::NAN);
    assert_eq!(analyze(&g, &c).estimates[1].rows, None);
}

/// Missing activity rows and a missing activity measurement have different meanings.
#[test]
fn no_active_movements_produce_no_dimension_groups() {
    // All recorded activity mass is on the other boolean value.
    let (g, mut c) = movements(&[&["item"]]);
    let active = c
        .get_mut("goods")
        .unwrap()
        .columns
        .get_mut("active")
        .unwrap();
    active.distinct = Some(1.);
    active.frequent = vec![("false".into(), 1.)];
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].rows, Some(0.));
    assert_eq!(result.estimates[1].basis, EstimateBasis::Empty);
}

/// A measured pair replaces both marginals, and a competing pair cannot reuse a column.
#[test]
fn partial_joint_domains_do_not_double_count_overlaps() {
    // The pair containing item comes first in catalog order. The final key remains independent.
    let (g, mut c) = movements(&[&["item"], &["type"], &["zone"]]);
    let t = c.get_mut("goods").unwrap();
    t.columns.insert(
        "zone".into(),
        ColumnFacts {
            distinct: Some(2.),
            null_fraction: Some(0.),
            ..Default::default()
        },
    );
    t.columns.remove("item");
    t.joint_distinct
        .insert(vec!["item".into(), "type".into()], 15.);
    t.joint_distinct
        .insert(vec!["type".into(), "zone".into()], 4.);
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].basis, EstimateBasis::MovementPartial);
    assert_eq!(result.estimates[1].rows, Some(30.));

    // A partially covered composite field cannot be split across independent domains.
    let (composite, _) = movements(&[&["item", "zone"], &["type"]]);
    assert_eq!(analyze(&composite, &c).estimates[1].rows, None);
}

/// The estimated recorder domain counts period and type once and yields to measured evidence.
#[test]
fn recorder_components_form_one_correlated_domain() {
    let (mut g, mut c) = movements(&[&["warehouse"]]);
    let StageOperation::Source(source) = &mut g.stages[0].operation else {
        unreachable!()
    };
    source.movement_groups.as_mut().unwrap().recorder = vec!["type".into(), "item".into()];
    // The largest marginal is twelve, while the independent product would be thirty-six.
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].basis, EstimateBasis::MovementRecorder);
    assert_eq!(result.estimates[1].rows, Some(12.));

    // A complete joint estimate takes priority.
    c.get_mut("goods")
        .unwrap()
        .joint_distinct
        .insert(vec!["item".into(), "type".into()], 14.);
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].basis, EstimateBasis::MovementJoint);
    assert_eq!(result.estimates[1].rows, Some(14.));
}

/// A fixed separator completes the physical key only for a valid non-null unique index.
#[test]
fn record_grain_requires_a_complete_enforced_movement_key() {
    let (mut g, mut c) = movements(&[&["type"]]);
    let StageOperation::Source(source) = &mut g.stages[0].operation else {
        unreachable!()
    };
    let groups = source.movement_groups.as_mut().unwrap();
    groups.recorder = vec!["item".into()];
    groups.derived_period = true;
    // The period is derived. The enforced key only needs the recorder and line in this session.
    c.get_mut("goods").unwrap().indexes.push(IndexFacts {
        keys: vec!["warehouse".into(), "item".into(), "type".into()],
        unique: true,
        usable: true,
        ..Default::default()
    });
    let result = analyze(&g, &c);
    assert_eq!(result.estimates[1].basis, EstimateBasis::MovementUnique);
    assert_eq!(result.estimates[1].rows, Some(100.));

    // A conditional key or nullable component cannot establish the one-row bound.
    c.get_mut("goods").unwrap().indexes[0].conditional = true;
    assert_eq!(analyze(&g, &c).estimates[1].rows, Some(36.));
    let t = c.get_mut("goods").unwrap();
    t.indexes[0].conditional = false;
    t.columns.get_mut("type").unwrap().null_fraction = Some(0.1);
    assert_eq!(analyze(&g, &c).estimates[1].rows, Some(48.));
}

/// Sampled constants may be stored as negative float4 ratios in PostgreSQL.
#[test]
fn varying_key_retains_unknown_and_mixed_null_columns() {
    let mut table = TableFacts::default();
    let mut keys = Vec::new();
    for (name, distinct, nulls) in [
        ("all_null", None, Some(1.)),
        ("almost_one", Some(f64::from(0.2_f32) * 5.), Some(0.)),
        ("mixed", Some(1.), Some(0.01)),
        ("nearby", Some(1.001), Some(0.)),
        ("unknown", None, Some(0.)),
        ("unknown_nulls", Some(1.), None),
    ] {
        keys.push(name.to_owned());
        table.columns.insert(
            name.into(),
            ColumnFacts {
                distinct,
                null_fraction: nulls,
                ..Default::default()
            },
        );
    }
    assert_eq!(
        table.varying_movement_key(&keys),
        ["mixed", "nearby", "unknown", "unknown_nulls"]
    );
}

/// Combining dimensions and recorder columns must keep the period assumption visible.
#[test]
fn reduced_recorder_key_preserves_the_activity_cap_and_period_label() {
    let (mut graph, mut catalog) = movements(&[&["item", "tag"]]);
    let StageOperation::Source(source) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    let groups = source.movement_groups.as_mut().unwrap();
    groups.recorder = vec!["type".into()];
    groups.derived_period = true;
    let table = catalog.get_mut("goods").unwrap();
    table.columns.insert(
        "tag".into(),
        ColumnFacts {
            distinct: Some(1.),
            null_fraction: Some(0.),
            ..Default::default()
        },
    );
    table
        .joint_distinct
        .insert(vec!["item".into(), "type".into()], 15.);
    let result = analyze(&graph, &catalog);
    assert_eq!(
        result.estimates[1].basis,
        EstimateBasis::MovementReducedRecorder
    );
    assert_eq!(result.estimates[1].rows, Some(15.));
    // A full physical key omitting a calendar level rules out its own subsets.
    let key = vec!["item".into(), "tag".into(), "type".into()];
    catalog
        .get_mut("goods")
        .unwrap()
        .joint_distinct
        .insert(key.clone(), 15.);
    let guarded = analyze(&graph, &catalog);
    assert_eq!(guarded.estimates[1].basis, EstimateBasis::MovementRecorder);
    assert_eq!(guarded.estimates[1].rows, Some(12. * 3.));
    catalog
        .get_mut("goods")
        .unwrap()
        .joint_distinct
        .remove(&key);
    // Only ten eligible inputs remain after the two fixture equalities.
    catalog.get_mut("goods").unwrap().rows = Some(1000.);
    assert_eq!(analyze(&graph, &catalog).estimates[1].rows, Some(10.));
}
