//! Nested section population and the provenance of the selected owners.
mod support;
use open_sdbl::metadata::{Guid, ObjectId};
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;

/// Give one object a direct table and a separate section with a different population.
fn fixture() -> (QueryStages, Catalog) {
    let mut graph = support::graph(support::both());
    let StageOperation::Source(owner) = &mut graph.stages[0].operation else {
        unreachable!()
    };
    let guid: Guid = "1b9c9ae4-2cfb-4136-9375-07907b76c05e".parse().unwrap();
    owner.object = Some(ObjectId::from(&guid));

    // The independently read section retains the same metadata object as its owner.
    let mut part = owner.clone();
    part.occurrence = 13;
    part.name = "Catalog.Goods.Prices".into();
    part.storage = vec!["prices".into()];
    graph.stages.push(QueryStage {
        operation: StageOperation::Source(part),
        inputs: vec![],
    });
    graph.stages.push(QueryStage {
        operation: StageOperation::Section,
        inputs: vec![3, 2],
    });
    graph.nested.push(("Prices".into(), 4));
    let mut catalog = support::catalog();
    catalog.insert(
        "prices".into(),
        TableFacts {
            rows: Some(65.),
            ..Default::default()
        },
    );
    (graph, catalog)
}

/// Full owner coverage preserves section size through projection and ordering.
#[test]
fn unfiltered_section_uses_its_own_population() {
    let (mut graph, mut catalog) = fixture();
    graph.stages[1].operation = StageOperation::Sort;
    catalog.get_mut("goods").unwrap().rows = None;
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[2].rows, None);
    assert_eq!(estimates[4].rows, Some(65.));
    assert_eq!(estimates[4].basis, EstimateBasis::SectionOwners);

    // An unknown section size cannot be replaced with a known number of owners.
    catalog.get_mut("goods").unwrap().rows = Some(6.);
    catalog.get_mut("prices").unwrap().rows = None;
    assert_eq!(analyze(&graph, &catalog).estimates[4].rows, None);
}

/// Partial selection cannot be extrapolated without owner-key distribution evidence.
#[test]
fn session_coverage_must_reach_the_entire_table() {
    let (mut graph, mut catalog) = fixture();
    graph.stages[1].operation =
        StageOperation::SeparationFilter(support::compare("warehouse", "=", "12"));
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[2].rows, Some(200.));
    assert_eq!(estimates[4].rows, None);

    // The same separator now accounts for the complete measured population.
    catalog
        .get_mut("goods")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap()
        .frequent[0]
        .1 = 1.;
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[2].rows, Some(10000.));
    assert_eq!(estimates[4].rows, Some(65.));
    assert_eq!(estimates[4].basis, EstimateBasis::SectionOwners);
}

/// A join can lose and duplicate different owners while preserving the apparent row count.
#[test]
fn matching_counts_do_not_replace_owner_identity() {
    let (mut graph, mut catalog) = fixture();
    graph.stages[1].operation = StageOperation::Project;
    let StageOperation::Source(section) = &mut graph.stages[3].operation else {
        unreachable!()
    };
    let other: Guid = "8f9c9ae4-2cfb-4136-9375-07907b76c05e".parse().unwrap();
    section.object = Some(ObjectId::from(&other));
    assert_eq!(analyze(&graph, &catalog).estimates[4].rows, None);

    // Even a count-preserving outer join loses the direct owner provenance.
    let (mut graph, _) = fixture();
    graph.stages[1] = QueryStage {
        operation: StageOperation::Constant,
        inputs: vec![],
    };
    graph.stages[2] = QueryStage {
        operation: StageOperation::Join("Left".into(), None),
        inputs: vec![0, 1],
    };
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[2].rows, Some(10000.));
    assert_eq!(estimates[4].rows, None);

    // An empty section still determines the result without unique owner provenance.
    catalog.get_mut("prices").unwrap().rows = Some(0.);
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[4].rows, Some(0.));
    assert_eq!(estimates[4].basis, EstimateBasis::EmptySection);
}

/// An empty selection suppresses the nested result even if the table size is unknown.
#[test]
fn no_owners_means_no_section_rows() {
    let (mut graph, mut catalog) = fixture();
    graph.stages[1].operation = StageOperation::Filter(StagePredicate::False);
    catalog.get_mut("prices").unwrap().rows = None;
    let estimates = analyze(&graph, &catalog).estimates;
    assert_eq!(estimates[4].rows, Some(0.));
    assert_eq!(estimates[4].basis, EstimateBasis::EmptySection);
}
