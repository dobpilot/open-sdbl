//! Structured index findings for individual predicate branches.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;
use support::*;

#[test]
fn ordered_prefix_advice_uses_keys_and_payload_from_the_catalog() {
    let cat = catalog();
    let g = graph(both());
    let a = analyze(&g, &cat);
    // Assert the logical and physical identities as data, in search-key order.
    let suggested = IndexFinding::Suggested {
        source: "Catalog.Goods".into(),
        table: "goods".into(),
        keys: vec![
            KeyColumn {
                field: "warehouse".into(),
                column: "warehouse".into(),
                kind: KeyKind::Equality,
            },
            KeyColumn {
                field: "period".into(),
                column: "period".into(),
                kind: KeyKind::Range,
            },
        ],
    };
    assert!(a.findings[&0].contains(&suggested));

    // An included column can supply output while a longer search prefix is still useful.
    let mut cat = cat;
    let table = cat.get_mut("goods").unwrap();
    table.indexes.push(IndexFacts {
        name: "idx".into(),
        keys: vec!["warehouse".into()],
        included: vec!["period".into()],
        usable: true,
        conditional: false,
        clustered: false,
        unique: false,
    });
    let a = analyze(&g, &cat);
    assert!(a.findings[&0].iter().any(|n| matches!(
        n,
        IndexFinding::Candidate {
            coverage: CandidateCoverage::Possible,
            ..
        }
    )));
    assert!(
        a.findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::Suggested { .. }))
    );
    // Promote the included column to a key and check that the suggestion disappears.
    cat.get_mut("goods").unwrap().indexes[0]
        .keys
        .push("period".into());
    assert!(
        !analyze(&g, &cat).findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::Suggested { .. }))
    );
    // Keep alternatives in separate branches when considering composite keys.
    let g = graph(StagePredicate::Or(
        Box::new(compare("warehouse", "=", "12")),
        Box::new(compare("period", "=", "5")),
    ));
    assert!(
        !analyze(&g, &cat).findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::MultiField(_)))
    );
}

#[test]
fn ambiguous_and_longer_candidates_have_distinct_outcomes() {
    let mut cat = catalog();
    let t = cat.get_mut("goods").unwrap();
    // A filtered index leaves applicability unresolved.
    t.indexes.push(IndexFacts {
        name: "filtered".into(),
        usable: true,
        conditional: true,
        ..Default::default()
    });
    let a = analyze(&graph(both()), &cat);
    assert!(
        a.findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::UncertainSuitability))
    );
    assert!(
        !a.findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::Suggested { .. }))
    );
    let t = cat.get_mut("goods").unwrap();
    // A longer index may satisfy the entire prefix in a different equality order.
    t.indexes.clear();
    let g = graph(StagePredicate::And(
        Box::new(compare("warehouse", "=", "12")),
        Box::new(compare("period", "=", "5")),
    ));
    cat.get_mut("goods").unwrap().indexes.push(IndexFacts {
        name: "longer".into(),
        usable: true,
        keys: vec!["period".into(), "warehouse".into(), "extra".into()],
        ..Default::default()
    });
    assert!(
        !analyze(&g, &cat).findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::Suggested { .. }))
    );
}

#[test]
fn same_row_fields_remain_visible_without_a_search_key() {
    // Expose both mentioned fields when a same-row comparison cannot drive a search.
    let g = graph(StagePredicate::Compare(
        field("warehouse"),
        "=".into(),
        StageOperand::Field(Box::new(field("period"))),
    ));
    let a = analyze(&g, &catalog());
    assert!(
        a.findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::MultiField(_)))
    );
    assert!(
        !a.findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::Suggested { .. }))
    );
    assert_eq!(a.estimates[1].rows, None);
}

#[test]
fn shared_conjunct_applies_to_each_alternative_and_suggestions_are_unique() {
    // Both alternatives share the same leading equality.
    let predicate = StagePredicate::And(
        Box::new(compare("warehouse", "=", "12")),
        Box::new(StagePredicate::Or(
            Box::new(compare("period", ">=", "5")),
            Box::new(compare("period", "<", "1")),
        )),
    );
    let a = analyze(&graph(predicate), &catalog());
    assert_eq!(
        a.findings[&0]
            .iter()
            .filter(|n| matches!(n, IndexFinding::Suggested { keys, .. } if keys.last().unwrap().kind == KeyKind::Range))
            .count(),
        1
    );
}

#[test]
fn disabled_index_and_incomplete_catalog_have_different_advice() {
    let g = graph(both());
    let mut cat = catalog();
    let table = cat.get_mut("goods").unwrap();
    // A disabled index cannot supply a usable prefix.
    table.indexes.push(IndexFacts {
        name: "disabled".into(),
        keys: vec!["warehouse".into(), "period".into()],
        usable: false,
        ..Default::default()
    });
    assert!(
        analyze(&g, &cat).findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::Suggested { .. }))
    );
    // Loss of catalog visibility suppresses a concrete proposal.
    cat.get_mut("goods").unwrap().indexes_known = false;
    let a = analyze(&g, &cat);
    assert!(
        !a.findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::Suggested { .. }))
    );
    assert!(
        a.findings[&0]
            .iter()
            .any(|n| matches!(n, IndexFinding::UncertainSuitability))
    );
}

#[test]
fn separation_and_where_share_a_key_only_on_the_same_filter_path() {
    // Both syntactic forms constrain one direct access, including inside alternatives of OR.
    let c = catalog();
    let warehouse = compare("warehouse", "=", "12");
    let period = StagePredicate::Or(
        Box::new(compare("period", ">=", "5")),
        Box::new(compare("period", "<", "1")),
    );
    let joined = graph(StagePredicate::And(
        Box::new(warehouse.clone()),
        Box::new(period.clone()),
    ));
    let mut split = graph(warehouse.clone());
    split.stages[1].operation = StageOperation::SeparationFilter(warehouse);
    split.stages[2].operation = StageOperation::Filter(period.clone());
    let expected = analyze(&joined, &c).findings;
    assert!(
        expected[&0]
            .iter()
            .any(|f| matches!(f, IndexFinding::Suggested { .. }))
    );
    assert_eq!(analyze(&split, &c).findings, expected);

    // The limit changes the population between the two conditions.
    split.stages[2].operation = StageOperation::Limit(10);
    split.stages.push(QueryStage {
        inputs: vec![2],
        operation: StageOperation::Filter(period),
    });
    split.roots[0].1 = 3;
    assert!(
        !analyze(&split, &c).findings[&0]
            .iter()
            .any(|f| matches!(f, IndexFinding::Suggested { .. }))
    );
}

fn join_filter(kind: &str) -> QueryStages {
    let mut g = graph(both());
    let StageOperation::Source(src) = &mut g.stages[0].operation else {
        unreachable!()
    };
    src.columns
        .extend(["amount".into(), "active".into(), "scenario".into()]);
    src.labels = vec![
        ("amount".into(), "Сумма".into()),
        ("period".into(), "Период".into()),
    ];
    let mut other = src.clone();
    other.occurrence = 42;
    other.alias = "R".into();
    other.storage = vec!["other".into()];
    let mut right = field("warehouse");
    right.occurrence = 42;
    g.stages[1] = QueryStage {
        operation: StageOperation::Source(other),
        inputs: vec![],
    };
    g.stages[2] = QueryStage {
        operation: StageOperation::Join(
            kind.into(),
            Some(StagePredicate::Compare(
                field("warehouse"),
                "=".into(),
                StageOperand::Field(Box::new(right)),
            )),
        ),
        inputs: vec![0, 1],
    };
    g.stages.push(QueryStage {
        operation: StageOperation::Filter(StagePredicate::And(
            Box::new(StagePredicate::IndexRange(
                field("period"),
                "period BETWEEN ? AND ?".into(),
                Box::new(["1".into(), "9".into()]),
            )),
            Box::new(StagePredicate::And(
                Box::new(compare("active", "=", "true")),
                Box::new(StagePredicate::LookupEquality(field("scenario"))),
            )),
        )),
        inputs: vec![2],
    });
    g.roots[0].1 = 3;
    g
}

#[test]
fn inner_join_and_where_share_search_keys_without_crossing_outer_joins() {
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    for name in ["active", "scenario"] {
        t.columns.insert(
            name.into(),
            ColumnFacts {
                key_bytes: Some(8),
                ..Default::default()
            },
        );
    }
    t.indexes.push(IndexFacts {
        name: "compound".into(),
        keys: ["warehouse", "scenario", "active", "period"]
            .map(String::from)
            .into(),
        usable: true,
        ..Default::default()
    });
    t.indexes.push(IndexFacts {
        name: "dates".into(),
        keys: vec!["period".into(), "warehouse".into()],
        included: vec!["amount".into()],
        usable: true,
        ..Default::default()
    });
    let plan = analyze(&join_filter("Inner"), &c);
    let notes = &plan.findings[&0];
    assert!(notes.iter().any(|f|matches!(f,IndexFinding::Candidate{name,matched,missing,..}
        if name=="compound" && matched.iter().map(|(_,r)|*r).collect::<Vec<_>>()==[SearchRole::JoinEquality,SearchRole::LookupEquality,SearchRole::Equality,SearchRole::Range]
        && missing==&[("amount".into(),Some("Сумма".into()))])));
    assert!(notes.iter().any(|f|matches!(f,IndexFinding::Candidate{name,prefix,missing,..}
        if name=="dates" && prefix==&["period"] && missing.iter().all(|(c,_)|c!="amount" && c!="warehouse"))));
    assert!(!notes.iter().any(|f| matches!(
        f,
        IndexFinding::Suggested { .. } | IndexFinding::UnmatchedRanges(_)
    )));
    assert_eq!(plan.estimates[3].rows, None);
    for outer in ["Left", "Right", "Full"] {
        let plan = analyze(&join_filter(outer), &c);
        assert!(plan.findings[&0].iter().all(|f|!matches!(f,IndexFinding::Candidate{name,prefix,..} if name=="compound" && prefix.len()>1)));
    }
}

#[test]
fn independent_ranges_match_existing_prefixes_but_never_skip_leading_keys() {
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    for keys in [vec!["unbound", "warehouse"], vec!["period", "warehouse"]] {
        t.indexes.push(IndexFacts {
            name: keys[0].into(),
            keys: keys.into_iter().map(String::from).collect(),
            usable: true,
            ..Default::default()
        });
    }
    let g = graph(StagePredicate::And(
        Box::new(compare("warehouse", ">", "12")),
        Box::new(compare("period", "<", "5")),
    ));
    let plan = analyze(&g, &c);
    let notes = &plan.findings[&0];
    assert!(
        notes
            .iter()
            .any(|f| matches!(f,IndexFinding::Candidate{prefix,..} if prefix==&["period"]))
    );
    assert!(notes.iter().any(|f|matches!(f,IndexFinding::UnmatchedRanges(fields) if fields.len()==1 && fields[0].column=="warehouse")));
    assert!(
        !notes
            .iter()
            .any(|f| matches!(f,IndexFinding::Candidate{name,..} if name=="unbound"))
    );
}

#[test]
fn ranked_access_keeps_uncosted_candidates_after_the_model() {
    let mut c = catalog();
    let t = c.get_mut("goods").unwrap();
    t.indexes = ["warehouse", "period"]
        .map(|key| IndexFacts {
            name: key.into(),
            keys: vec![key.into()],
            usable: true,
            ..Default::default()
        })
        .into();
    t.postgres = Some(PostgresCosts {
        pages: 100.,
        index_pages: [("period".into(), 10.)].into(),
        correlation: [("period".into(), 1.)].into(),
        cache_pages: 100.,
        random_page: 1.,
        seq_page: 1.,
        ..Default::default()
    });
    let plan = analyze(&graph(both()), &c);
    let lines = plan.findings[&0]
        .iter()
        .flat_map(labels::finding_lines)
        .collect::<Vec<_>>()
        .join("\n");
    let best = lines.find("Preferred index period").unwrap();
    let seq = lines.find("Alternative Seq Scan").unwrap();
    let missing = lines.find("Candidate index warehouse").unwrap();
    assert!(best < seq && seq < missing, "{lines}");
    assert!(
        lines.contains("cost ratio 1.79x") && lines.contains("cost unavailable"),
        "{lines}"
    );
    assert_eq!(lines.matches("matching rows").count(), 2);
}
