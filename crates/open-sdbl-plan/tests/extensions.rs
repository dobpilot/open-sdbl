//! Coverage and selectivity of ordinary extension unions.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;

/// Filter only the base table, leaving an extension without a warehouse column.
fn fixture() -> (QueryStages, Catalog) {
    let mut graph = support::graph(support::both());
    graph.stages[1].operation = StageOperation::Sort;
    let StageOperation::Source(source) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    source.direct = false;
    source.storage.push("goodsX1".into());
    source.extension_branches = Box::new([
        ExtensionBranch {
            table: "goods".into(),
            equalities: vec![("warehouse".into(), "12".into())],
        },
        ExtensionBranch {
            table: "goodsX1".into(),
            equalities: vec![],
        },
    ]);
    // Keep the extension population distinct from the filtered base.
    let mut catalog = support::catalog();
    catalog.insert(
        "goodsX1".into(),
        TableFacts {
            rows: Some(31.),
            ..Default::default()
        },
    );
    (graph, catalog)
}

/// Each branch contributes its own filtered population through sort and projection.
#[test]
fn filters_only_the_branch_declaring_the_separator() {
    let (graph, catalog) = fixture();
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[2].rows, Some(231.));
    assert_eq!(estimates[2].basis, EstimateBasis::ExtensionUnion);
}

/// Only a measured empty branch may skip its missing separator histogram.
#[test]
fn missing_statistics_never_produce_a_partial_sum() {
    let (graph, mut catalog) = fixture();
    catalog.get_mut("goods").unwrap().columns.clear();
    assert_eq!(analyze(&graph, &catalog).estimates[0].rows, None);
    catalog.get_mut("goods").unwrap().rows = Some(0.);
    assert_eq!(analyze(&graph, &catalog).estimates[0].rows, Some(31.));
    catalog.get_mut("goodsX1").unwrap().rows = None;
    assert_eq!(analyze(&graph, &catalog).estimates[0].rows, None);
}

/// Reject stale branch mappings and restrictions that are absent from the estimate.
#[test]
fn rejects_ambiguous_evidence() {
    let (mut graph, catalog) = fixture();
    let StageOperation::Source(source) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    source.restricted = true;
    assert_eq!(analyze(&graph, &catalog).estimates[0].rows, None);
    // Mismatched branch names cannot be paired by positional coincidence.
    let StageOperation::Source(source) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    source.restricted = false;
    source.extension_branches.swap(0, 1);
    assert_eq!(analyze(&graph, &catalog).estimates[0].rows, None);
}

/// Multiply different separator frequencies within a table and add across tables.
#[test]
fn independent_session_filters_do_not_cross_branches() {
    let (mut graph, mut catalog) = fixture();
    let StageOperation::Source(source) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    source.extension_branches[0]
        .equalities
        .push(("area".into(), "7".into()));
    source.extension_branches[1]
        .equalities
        .push(("area".into(), "7".into()));
    // The same session value has a different frequency on each physical table.
    for (name, fraction) in [("goods", 0.25), ("goodsX1", 0.5)] {
        catalog.get_mut(name).unwrap().columns.insert(
            "area".into(),
            ColumnFacts {
                frequent: vec![("7".into(), fraction)],
                ..Default::default()
            },
        );
    }
    assert_eq!(analyze(&graph, &catalog).estimates[0].rows, Some(65.5));
}

/// With no separators the sum needs only table counts and preserves duplicate rows.
#[test]
fn unfiltered_union_needs_no_distributions() {
    let (mut graph, mut catalog) = fixture();
    let StageOperation::Source(source) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    source.extension_branches[0].equalities.clear();
    catalog.get_mut("goods").unwrap().columns.clear();
    assert_eq!(analyze(&graph, &catalog).estimates[0].rows, Some(10031.));
}
