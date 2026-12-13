//! Strict comparisons against the empty predefined identifier.
mod support;
use open_sdbl::query::analysis::StagePredicate;
use open_sdbl_plan::*;
const ZERO: &str = "0x00000000000000000000000000000000";

/// Exclude NULL and the zero identifier without assuming a missing null fraction.
#[test]
fn strict_inequality_is_the_non_null_complement() {
    let graph = support::graph(support::compare("warehouse", "<>", ZERO));
    let mut catalog = support::catalog();
    for (null_fraction, expected) in [(Some(0.25), Some(2500.)), (None, None), (Some(0.75), None)] {
        let column = catalog
            .get_mut("goods")
            .unwrap()
            .columns
            .get_mut("warehouse")
            .unwrap();
        column.frequent = vec![(ZERO.into(), 0.5)];
        column.null_fraction = null_fraction;
        assert_eq!(analyze(&graph, &catalog).estimates[2].rows, expected);
    }
    // An all-NULL column needs no distribution over non-null values.
    let column = catalog
        .get_mut("goods")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap();
    *column = ColumnFacts {
        null_fraction: Some(1.),
        ..Default::default()
    };
    assert_eq!(analyze(&graph, &catalog).estimates[2].rows, Some(0.));
}

/// Opposite tests reject every row even when column statistics are absent.
#[test]
fn predefined_and_non_predefined_are_disjoint() {
    for (first, second) in [("=", "<>"), ("<>", "=")] {
        let graph = support::graph(StagePredicate::And(
            Box::new(support::compare("warehouse", first, ZERO)),
            Box::new(support::compare("warehouse", second, ZERO)),
        ));
        assert_eq!(analyze(&graph, &Catalog::new()).estimates[2].rows, Some(0.));
    }
}

/// Apply a flag alongside a separate equality and range without replacing either.
#[test]
fn predefined_filter_preserves_other_conjuncts() {
    let mut catalog = support::catalog();
    let base = analyze(&support::graph(support::both()), &catalog).estimates[2]
        .rows
        .unwrap();
    // Exactly half the base has an identity different from zero.
    catalog.get_mut("goods").unwrap().columns.insert(
        "identity".into(),
        ColumnFacts {
            frequent: vec![(ZERO.into(), 0.25)],
            null_fraction: Some(0.25),
            ..Default::default()
        },
    );
    let graph = support::graph(StagePredicate::And(
        Box::new(support::both()),
        Box::new(support::compare("identity", "<>", ZERO)),
    ));
    assert_eq!(analyze(&graph, &catalog).estimates[2].rows, Some(base / 2.));
}
