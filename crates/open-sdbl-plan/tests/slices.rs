//! Dense rank preserves ties unless partition and period identify a single row.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;

/// Join a register slice on the warehouse dimension within one session area.
fn fixture() -> (QueryStages, Catalog) {
    let mut graph = support::graph(support::both());
    let StageOperation::Source(left) = &graph.stages[0].operation else {
        unreachable!()
    };
    let mut slice = left.clone();
    slice.direct = false;
    slice.occurrence = 13;
    slice.storage = vec!["register".into()];
    slice.slice_key = Some(Box::new(SliceKey {
        partition: vec!["warehouse".into(), "area".into()],
        period: "period".into(),
        fixed: vec!["area".into()],
    }));
    graph.stages[1] = QueryStage {
        operation: StageOperation::Source(slice),
        inputs: vec![],
    };
    // Each preserved row binds one warehouse, and the session binds the area.
    let mut key = support::field("warehouse");
    key.occurrence = 13;
    let predicate = StagePredicate::Compare(
        key,
        "=".into(),
        StageOperand::Field(Box::new(support::field("warehouse"))),
    );
    graph.stages[2] = QueryStage {
        operation: StageOperation::Join("Left".into(), Some(predicate)),
        inputs: vec![0, 1],
    };
    let mut catalog = support::catalog();
    let register = catalog.entry("register".into()).or_default();
    register.rows = Some(50.);
    register.columns.insert(
        "period".into(),
        ColumnFacts {
            not_null: true,
            ..Default::default()
        },
    );
    register.indexes.push(IndexFacts {
        unique: true,
        usable: true,
        keys: vec!["area".into(), "period".into(), "warehouse".into()],
        ..Default::default()
    });
    (graph, catalog)
}

/// Both join directions preserve the opposite count without guessing the slice size.
#[test]
fn unique_rank_key_rules_out_ties() {
    let (mut graph, catalog) = fixture();
    for right in [false, true] {
        if right {
            let StageOperation::Join(kind, _) = &mut graph.stages[2].operation else {
                unreachable!()
            };
            *kind = "Right".into();
            graph.stages[2].inputs.reverse();
        }
        let estimates = analyze(&graph, &catalog).estimates;
        assert_eq!(estimates[1].rows, None);
        assert_eq!(estimates[2].rows, Some(10000.));
        assert_eq!(estimates[2].basis, EstimateBasis::PreservedJoin);
    }
}

/// A sample with no NULLs cannot strengthen a nullable period into an enforced key.
#[test]
fn rejects_partial_or_nullable_keys() {
    for case in 0..5 {
        let (mut graph, mut catalog) = fixture();
        let register = catalog.get_mut("register").unwrap();
        match case {
            0 => register.indexes[0].keys.push("line".into()),
            1 => register.indexes[0].conditional = true,
            2 => register.indexes[0].usable = false,
            3 => {
                let period = register.columns.get_mut("period").unwrap();
                period.not_null = false;
                period.null_fraction = Some(0.);
            }
            _ => {
                let StageOperation::Source(source) = &mut graph.stages[1].operation else {
                    unreachable!()
                };
                source.slice_key.as_mut().unwrap().fixed.clear();
            }
        }
        assert_eq!(
            analyze(&graph, &catalog).estimates[2].rows,
            None,
            "case {case}"
        );
    }
}

/// Distinguish sampled diversity, repeated periods and a measured empty register.
#[test]
fn statistical_evidence_has_a_separate_label() {
    let (graph, mut catalog) = fixture();
    let register = catalog.get_mut("register").unwrap();
    let keys = register.indexes.remove(0).keys;
    register.joint_distinct.insert(keys.clone(), 50.);
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[2].basis, EstimateBasis::SliceLookup);
    assert_eq!(estimates[2].rows, Some(10000.));
    // Fewer distinct tuples allow rank ties, whereas an empty input has no matches.
    catalog
        .get_mut("register")
        .unwrap()
        .joint_distinct
        .insert(keys, 49.);
    assert_eq!(analyze(&graph, &catalog).estimates[2].rows, None);
    catalog.get_mut("register").unwrap().rows = Some(0.);
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[1].rows, Some(0.));
    assert_eq!(estimates[2].rows, Some(10000.));
}

/// Only an enforced key can carry a singleton guarantee across a second join.
#[test]
fn estimated_slice_diversity_cannot_prove_a_singleton() {
    let (mut graph, mut catalog) = fixture();
    let mut join = graph.stages.pop().unwrap();
    // Limit the preserved side to one row, then use the join result as a lookup.
    graph.stages.push(QueryStage {
        operation: StageOperation::Limit(1),
        inputs: vec![0],
    });
    join.inputs[0] = 2;
    graph.stages.push(join);
    graph.stages.push(QueryStage {
        operation: StageOperation::Join("Left".into(), Some(StagePredicate::Other)),
        inputs: vec![0, 3],
    });
    graph.roots[0].1 = 4;
    assert_eq!(analyze(&graph, &catalog).estimates[4].rows, Some(10000.));
    // Keep the first estimate unchanged while replacing the enforced index with statistics.
    let register = catalog.get_mut("register").unwrap();
    let keys = register.indexes.remove(0).keys;
    register.joint_distinct.insert(keys, 50.);
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[3].rows, Some(1.));
    assert_eq!(estimates[4].rows, None);
}
