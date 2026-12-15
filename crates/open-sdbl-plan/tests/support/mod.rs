//! Shared compiler-graph and catalog fixtures.
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;

/// Resolve a plain storage column on the goods occurrence.
pub fn field(name: &str) -> StageField {
    StageField {
        occurrence: 12,
        field: None,
        qualifier: None,
        name: name.into(),
        columns: vec![name.into()],
        direct_key: true,
        trimmed_text_equality: false,
        fixed_bytes: None,
    }
}
/// Build a bound comparison with a known storage value.
pub fn compare(name: &str, op: &str, value: &str) -> StagePredicate {
    StagePredicate::Compare(
        field(name),
        op.into(),
        StageOperand::Value {
            label: "&p".into(),
            value: Some(value.into()),
        },
    )
}
/// Construct a goods read, filter, and projection in compiler postorder.
pub fn graph(predicate: StagePredicate) -> QueryStages {
    QueryStages {
        stages: vec![
            QueryStage {
                operation: StageOperation::Source(StageSource {
                    projected: vec![],
                    occurrence: 12,
                    name: "Catalog.Goods".into(),
                    object: None,
                    alias: "G".into(),
                    storage: vec!["goods".into()],
                    storage_aliases: vec![],
                    direct: true,
                    slice_key: None,
                    extension_branches: Box::default(),
                    movement_groups: None,
                    columns: vec!["warehouse".into(), "period".into()],
                    restricted: false,
                    labels: vec![],
                    predicates: vec![],
                }),
                inputs: vec![],
            },
            QueryStage {
                operation: StageOperation::Filter(predicate),
                inputs: vec![0],
            },
            QueryStage {
                operation: StageOperation::Project,
                inputs: vec![1],
            },
        ],
        nested: vec![],
        roots: vec![("main".into(), 2)],
    }
}
/// Describe the goods population with a measured warehouse frequency and period histogram.
pub fn catalog() -> Catalog {
    let mut t = TableFacts {
        rows: Some(10000.),
        indexes_known: true,
        ..Default::default()
    };
    t.columns.insert(
        "warehouse".into(),
        ColumnFacts {
            distinct: Some(50.),
            ordinal: 1,
            key_bytes: Some(4),
            frequent: vec![("12".into(), 0.02)],
            ..Default::default()
        },
    );
    t.columns.insert(
        "period".into(),
        ColumnFacts {
            ordinal: 2,
            key_bytes: Some(4),
            ordering: Some(ValueOrder::Number),
            histogram: vec![("5".into(), 0.5), ("10".into(), 1.)],
            ..Default::default()
        },
    );
    [("goods".into(), t)].into()
}
/// Combine a warehouse equality with a period range.
pub fn both() -> StagePredicate {
    StagePredicate::And(
        Box::new(compare("warehouse", "=", "12")),
        Box::new(compare("period", ">=", "5")),
    )
}
