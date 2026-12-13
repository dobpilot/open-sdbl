//! Join cardinalities under duplicate keys, domain overlap and population changes.
mod support;
use open_sdbl::query::analysis::*;
use open_sdbl_plan::*;
use support::*;

/// Build a join of two unrestricted tables, optionally reversing the equality operands.
fn join(kind: &str, reversed: bool) -> QueryStages {
    let mut g = graph(both());
    let StageOperation::Source(source) = &g.stages[0].operation else {
        unreachable!()
    };
    let mut rhs = source.clone();
    rhs.occurrence = 13;
    rhs.storage = vec!["other".into()];
    g.stages[1] = QueryStage {
        operation: StageOperation::Source(rhs),
        inputs: vec![],
    };

    // Keep the relational input order stable while changing the predicate spelling.
    let mut a = field("warehouse");
    let mut b = a.clone();
    if reversed {
        a.occurrence = 13;
    } else {
        b.occurrence = 13;
    }
    let condition = StagePredicate::Compare(a, "=".into(), StageOperand::Field(Box::new(b)));
    g.stages[2] = QueryStage {
        operation: StageOperation::Join(kind.into(), Some(condition)),
        inputs: vec![0, 1],
    };
    g
}

/// Insert a unary stage directly before one of the terminal join's inputs.
fn before_join(g: &mut QueryStages, side: usize, op: StageOperation) {
    let mut join = g.stages.pop().unwrap();
    let parent = join.inputs[side];
    join.inputs[side] = g.stages.len();
    g.stages.push(QueryStage {
        operation: op,
        inputs: vec![parent],
    });
    g.roots[0].1 = g.stages.len();
    g.stages.push(join);
}

/// Describe two populations with one shared numeric value, private values and null keys.
fn populations() -> Catalog {
    let mut c = catalog();
    for (name, rows, nulls, points) in [
        (
            "goods",
            64.,
            0.25,
            [("1", 0.25), ("1e0", 0.25), ("2", 0.25)],
        ),
        (
            "other",
            32.,
            0.125,
            [("1.00", 0.5), ("3", 0.375), ("4", 0.)],
        ),
    ] {
        let t = c.entry(name.into()).or_default();
        t.rows = Some(rows);
        t.columns.insert(
            "warehouse".into(),
            ColumnFacts {
                ordering: Some(ValueOrder::Number),
                null_fraction: Some(nulls),
                distinct: Some(2.),
                frequent: points.map(|(key, fraction)| (key.into(), fraction)).into(),
                ..Default::default()
            },
        );
    }
    c
}

#[test]
fn shared_values_produce_pairs_and_each_unmatched_row_is_preserved_once() {
    // Thirty-two left rows match sixteen right rows. All other rows are unmatched.
    let mut c = populations();
    for (kind, expected) in [
        ("Inner", 512.),
        ("Left", 544.),
        ("Right", 528.),
        ("Full", 560.),
    ] {
        for reversed in [false, true] {
            let e = &analyze(&join(kind, reversed), &c).estimates[2];
            assert_eq!(
                (e.rows, e.basis),
                (Some(expected), EstimateBasis::JoinFrequencies)
            );
        }
    }

    // Disjoint key sets preserve all 96 rows even though both tables contain non-null keys.
    let other = c
        .get_mut("other")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap();
    other.frequent[0].0 = "9007199254740993".into();
    assert_eq!(
        analyze(&join("Full", false), &c).estimates[2].rows,
        Some(96.)
    );
}

#[test]
fn incomplete_frequencies_use_uniform_key_overlap_and_preserve_null_rows() {
    // Left has 48 non-null rows over two keys, right has 28 over four keys.
    let mut c = populations();
    let other = c
        .get_mut("other")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap();
    other.distinct = Some(4.);
    other.frequent.truncate(1);
    for (kind, expected) in [
        ("Inner", 336.),
        ("Left", 352.),
        ("Right", 354.),
        ("Full", 370.),
    ] {
        let e = &analyze(&join(kind, true), &c).estimates[2];
        assert_eq!(
            (e.rows, e.basis),
            (Some(expected), EstimateBasis::UniformJoinKeys)
        );
    }
}

#[test]
fn incomplete_mass_or_unknown_comparison_cannot_establish_key_overlap() {
    // Even when the reported number of keys agrees, partial frequency mass is insufficient.
    let g = join("Full", false);
    let mut c = populations();
    c.get_mut("goods")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap()
        .frequent[0]
        .1 = 0.125;
    assert_eq!(
        analyze(&g, &c).estimates[2].basis,
        EstimateBasis::UniformJoinKeys
    );

    // The uniform fallback requires a distinct count from both sides.
    c.get_mut("other")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap()
        .distinct = None;
    assert_eq!(analyze(&g, &c).estimates[2].rows, None);

    // Raw spellings cannot identify the shared values of a collated text comparison.
    let mut c = populations();
    c.get_mut("goods")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap()
        .ordering = Some(ValueOrder::CollatedText);
    assert_eq!(
        analyze(&g, &c).estimates[2].basis,
        EstimateBasis::UniformJoinKeys
    );
}

#[test]
fn only_row_preserving_inputs_reuse_the_base_key_distribution() {
    // Sorting and projection retain every row. Limiting and filtering can change key frequencies.
    for (op, basis) in [
        (StageOperation::Sort, EstimateBasis::JoinFrequencies),
        (StageOperation::Project, EstimateBasis::JoinFrequencies),
        (StageOperation::Limit(10), EstimateBasis::Join),
        (
            StageOperation::Filter(compare("period", "=", "1")),
            EstimateBasis::Join,
        ),
    ] {
        let mut g = join("Full", false);
        before_join(&mut g, 0, op);
        assert_eq!(analyze(&g, &populations()).estimates[3].basis, basis);
    }
}

#[test]
fn fixed_warehouse_survives_a_limit_and_uses_the_opposite_point_frequency() {
    // Both spellings of warehouse 1 account for 32 left rows. The limit retains ten.
    let mut c = populations();
    let right = c
        .get_mut("other")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap();
    right.frequent.truncate(1);
    right.distinct = None;
    for (kind, rows) in [
        ("Inner", 160.),
        ("Left", 160.),
        ("Right", 176.),
        ("Full", 176.),
    ] {
        for reversed in [false, true] {
            let mut g = join(kind, reversed);
            before_join(
                &mut g,
                0,
                StageOperation::Filter(compare("warehouse", "=", "1.0")),
            );
            before_join(&mut g, 0, StageOperation::Limit(10));
            let e = analyze(&g, &c).estimates;
            assert_eq!(e[2].rows, Some(32.));
            assert_eq!(
                (e[4].rows, e[4].basis),
                (Some(rows), EstimateBasis::FixedJoinKey)
            );
        }
    }
}

#[test]
fn fixed_right_key_distinguishes_a_missing_value_from_an_unmeasured_one() {
    // Session separation retains the twelve right rows for warehouse 3.
    let mut g = join("Full", true);
    let mut condition = compare("warehouse", "=", "3");
    let StagePredicate::Compare(field, _, _) = &mut condition else {
        unreachable!()
    };
    field.occurrence = 13;
    before_join(&mut g, 1, StageOperation::SeparationFilter(condition));
    let mut c = populations();
    let result = analyze(&g, &c).estimates;
    assert_eq!(result[2].rows, Some(12.));
    assert_eq!(
        (result[3].rows, result[3].basis),
        (Some(76.), EstimateBasis::FixedJoinKey)
    );

    // With an incomplete list and no distinct count, left-side participation is unknown.
    let left = c
        .get_mut("goods")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap();
    left.frequent.truncate(1);
    left.distinct = None;
    assert_eq!(analyze(&g, &c).estimates[3].rows, None);
}

#[test]
fn two_fixed_numeric_populations_match_by_value() {
    // Both session constraints describe every surviving row, including after a projection.
    for (value, rows) in [("1.000", 512.), ("3", 44.)] {
        let mut g = join("Full", false);
        before_join(
            &mut g,
            0,
            StageOperation::SeparationFilter(compare("warehouse", "=", "1")),
        );
        let mut condition = compare("warehouse", "=", value);
        let StagePredicate::Compare(field, _, _) = &mut condition else {
            unreachable!()
        };
        field.occurrence = 13;
        before_join(&mut g, 1, StageOperation::Filter(condition));
        before_join(&mut g, 1, StageOperation::Project);
        let e = analyze(&g, &populations()).estimates;
        assert_eq!(
            (e[5].rows, e[5].basis),
            (Some(rows), EstimateBasis::FixedJoinKey)
        );
    }
}

#[test]
fn unlisted_fixed_key_uses_only_the_remaining_opposite_population() {
    // Sixteen left rows carry key 2. Four right rows are expected for each unlisted key.
    let mut c = populations();
    let right = c
        .get_mut("other")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap();
    right.frequent.truncate(1);
    right.distinct = Some(4.);
    for (kind, rows) in [("Inner", 64.), ("Left", 64.), ("Right", 92.), ("Full", 92.)] {
        let mut g = join(kind, true);
        before_join(
            &mut g,
            0,
            StageOperation::Filter(compare("warehouse", "=", "2")),
        );
        let e = analyze(&g, &c).estimates;
        assert_eq!(
            (e[3].rows, e[3].basis),
            (Some(rows), EstimateBasis::Uniform)
        );
    }

    // If the only distinct value is already listed, the catalog cannot assign leftover mass.
    c.get_mut("other")
        .unwrap()
        .columns
        .get_mut("warehouse")
        .unwrap()
        .distinct = Some(1.);
    let mut g = join("Full", false);
    before_join(
        &mut g,
        0,
        StageOperation::Filter(compare("warehouse", "=", "2")),
    );
    assert_eq!(analyze(&g, &c).estimates[3].rows, None);
}

/// A rejected ON predicate leaves the preserved inputs of an outer join intact.
#[test]
fn impossible_on_preserves_outer_rows() {
    for (kind, rows) in [("Inner", 0.), ("Left", 64.), ("Right", 32.), ("Full", 96.)] {
        let mut g = join(kind, false);
        g.stages[2].operation = StageOperation::Join(kind.into(), Some(StagePredicate::False));
        assert_eq!(analyze(&g, &populations()).estimates[2].rows, Some(rows));
    }
}

/// A single matching row preserves the opposite population even when its own size is unknown.
#[test]
fn structural_singletons_preserve_only_one_sided_outer_joins() {
    // Exercise both input orders and keep a statistical estimate of one as a negative control.
    for (kind, side, expected) in [("Left", 1, 64.), ("Right", 0, 32.)] {
        let mut c = populations();
        let other = c
            .get_mut(if side == 1 { "other" } else { "goods" })
            .unwrap();
        other.columns.clear();
        other.rows = Some(1.);
        let g = join(kind, false);
        assert_eq!(analyze(&g, &c).estimates[2].rows, None);

        // A limit is an upper bound even without input statistics.
        c.get_mut(if side == 1 { "other" } else { "goods" })
            .unwrap()
            .rows = None;
        for op in [StageOperation::Limit(1), StageOperation::Aggregate(vec![])] {
            let mut g = join(kind, true);
            before_join(&mut g, side, op);
            before_join(&mut g, side, StageOperation::Project);
            let result = analyze(&g, &c);
            let root = &result.estimates[g.roots[0].1];
            assert_eq!(root.rows, Some(expected));
            assert_eq!(root.basis, EstimateBasis::PreservedJoin);
        }
    }

    // Inner joins can drop rows and full joins can add unmatched rows.
    for kind in ["Inner", "Full"] {
        let mut g = join(kind, false);
        before_join(&mut g, 1, StageOperation::Limit(1));
        assert_ne!(
            analyze(&g, &populations()).estimates[3].basis,
            EstimateBasis::PreservedJoin
        );
    }
}

/// A separator can complete a unique key only on the correct input occurrence.
#[test]
fn outer_join_requires_every_enforced_key_column() {
    // The lookup table has no population statistics. Included columns do not constrain it.
    let mut c = populations();
    let rhs = c.get_mut("other").unwrap();
    rhs.rows = None;
    rhs.indexes.push(IndexFacts {
        keys: vec!["tenant".into(), "warehouse".into()],
        included: vec!["period".into()],
        unique: true,
        usable: true,
        ..Default::default()
    });
    let mut g = join("Left", true);
    assert_eq!(analyze(&g, &c).estimates[2].rows, None);

    // A fixed tenant and the direct warehouse equality bind the entire key.
    let mut tenant = compare("tenant", "=", "1");
    let StagePredicate::Compare(ref mut column, ..) = tenant else {
        unreachable!()
    };
    column.occurrence = 13;
    before_join(&mut g, 1, StageOperation::SeparationFilter(tenant));
    assert_eq!(analyze(&g, &c).estimates[3].rows, Some(64.));

    // Partial, disabled and nonunique indexes cannot justify a cardinality bound.
    for (unique, usable, conditional) in [
        (true, true, true),
        (true, false, false),
        (false, true, false),
    ] {
        let index = &mut c.get_mut("other").unwrap().indexes[0];
        index.unique = unique;
        index.usable = usable;
        index.conditional = conditional;
        assert_eq!(analyze(&g, &c).estimates[3].rows, None);
    }
}

/// A disjunction can admit rows outside the unique equality and multiply the result.
#[test]
fn unique_lookup_requires_an_unconditional_storage_equality() {
    // Suppress statistical estimates to isolate the structural proof.
    let mut c = populations();
    let rhs = c.get_mut("other").unwrap();
    rhs.rows = None;
    rhs.indexes.push(IndexFacts {
        keys: vec!["warehouse".into()],
        unique: true,
        usable: true,
        ..Default::default()
    });
    let mut g = join("Left", false);
    assert_eq!(analyze(&g, &c).estimates[2].rows, Some(64.));

    // Adding a restriction cannot create extra matches. An alternative can.
    let StageOperation::Join(_, Some(eq)) = &g.stages[2].operation else {
        unreachable!()
    };
    let eq = eq.clone();
    let other = compare("period", "=", "1");
    for (condition, expected) in [
        (
            StagePredicate::And(Box::new(eq.clone()), Box::new(other.clone())),
            Some(64.),
        ),
        (
            StagePredicate::Or(Box::new(eq.clone()), Box::new(other)),
            None,
        ),
    ] {
        g.stages[2].operation = StageOperation::Join("Left".into(), Some(condition));
        assert_eq!(analyze(&g, &c).estimates[2].rows, expected);
    }

    // Equality after normalization can collapse different stored key spellings.
    let StagePredicate::Compare(mut key, op, rhs) = eq else {
        unreachable!()
    };
    key.trimmed_text_equality = true;
    g.stages[2].operation =
        StageOperation::Join("Left".into(), Some(StagePredicate::Compare(key, op, rhs)));
    assert_eq!(analyze(&g, &c).estimates[2].rows, None);
}

/// Disabling a lookup rejects pairs without losing unmatched left rows.
#[test]
fn null_join_guard_preserves_left_input_with_unknown_right_population() {
    let mut graph = join("Left", false);
    let StageOperation::Join(_, predicate) = &mut graph.stages[2].operation else {
        unreachable!()
    };
    // The catalog deliberately lacks facts for the second relation.
    let key = predicate.take().unwrap();
    *predicate = Some(StagePredicate::And(
        Box::new(key),
        Box::new(StagePredicate::Truth {
            label: "&enabled".into(),
            value: None,
        }),
    ));
    assert_eq!(analyze(&graph, &catalog()).estimates[2].rows, Some(10000.));
}

/// Replace a scalar join with a fixed identifier and a three-member reference.
fn reference_join(kind: &str, compound_id: usize) -> QueryStages {
    let mut graph = join(kind, false);
    let mut compound = field("template");
    compound.occurrence = compound_id;
    compound.direct_key = false;
    compound.columns = vec!["tag".into(), "type".into(), "id".into()];
    let mut fixed = field("ref");
    fixed.occurrence = if compound_id == 12 { 13 } else { 12 };
    // The SQL compares the identifier and reference type, leaving the value tag free.
    let predicate = StagePredicate::ReferenceJoin {
        compound: Box::new(compound),
        fixed: Box::new(fixed),
        identifier: "id".into(),
        type_column: "type".into(),
    };
    graph.stages[2].operation = StageOperation::Join(kind.into(), Some(predicate));
    graph
}

/// A distinct identifier suggests one match only on the nullable side.
#[test]
fn measured_reference_lookups_preserve_one_side_only() {
    for (kind, id, table, expected) in [("Left", 13, "other", 64.), ("Right", 12, "goods", 32.)] {
        let mut c = populations();
        let rows = c[table].rows;
        let g = reference_join(kind, id);
        // Unknowns, duplicates and nullable identifiers do not justify preservation.
        for (distinct, nulls) in [
            (None, Some(0.)),
            (Some(2.), Some(0.)),
            (rows, None),
            (rows, Some(0.1)),
            (rows, Some(0.)),
        ] {
            c.get_mut(table).unwrap().columns.insert(
                "id".into(),
                ColumnFacts {
                    distinct,
                    null_fraction: nulls,
                    ..Default::default()
                },
            );
            let e = &analyze(&g, &c).estimates[2];
            if distinct == rows && nulls == Some(0.) {
                assert_eq!(
                    (e.rows, e.basis),
                    (Some(expected), EstimateBasis::ReferenceLookup)
                );
            } else {
                assert_eq!(e.rows, None);
            }
        }
        // No assumption about participation, reciprocal uniqueness or inner row counts.
        for op in ["Inner", "Full"] {
            assert_eq!(analyze(&reference_join(op, id), &c).estimates[2].rows, None);
        }
        assert_eq!(
            analyze(&reference_join(kind, if id == 12 { 13 } else { 12 }), &c).estimates[2].rows,
            None
        );
    }
}

/// A value discriminator absent from SQL cannot complete the enforced index.
#[test]
fn compound_reference_proof_requires_only_bound_members() {
    let mut c = populations();
    let mut g = reference_join("Left", 13);
    c.get_mut("other").unwrap().indexes.push(IndexFacts {
        keys: vec!["tenant".into(), "type".into(), "id".into(), "tag".into()],
        unique: true,
        usable: true,
        ..Default::default()
    });
    let mut tenant = compare("tenant", "=", "1");
    let StagePredicate::Compare(ref mut column, ..) = tenant else {
        unreachable!()
    };
    column.occurrence = 13;
    before_join(&mut g, 1, StageOperation::SeparationFilter(tenant));
    assert_eq!(analyze(&g, &c).estimates[3].rows, None);
    // Removing only the unbound tag makes the index sufficient without an NDV.
    c.get_mut("other").unwrap().indexes[0].keys.pop();
    let e = &analyze(&g, &c).estimates[3];
    assert_eq!((e.rows, e.basis), (Some(64.), EstimateBasis::PreservedJoin));
}

/// A statistical estimate of one must not become a structural singleton downstream.
#[test]
fn measured_reference_match_does_not_prove_a_singleton() {
    let mut c = populations();
    c.get_mut("other").unwrap().columns.insert(
        "id".into(),
        ColumnFacts {
            distinct: Some(32.),
            null_fraction: Some(0.),
            ..Default::default()
        },
    );
    let mut g = reference_join("Left", 13);
    before_join(&mut g, 0, StageOperation::Limit(1));
    // The result is a nullable input to a second join without a known predicate.
    g.stages.push(QueryStage {
        operation: StageOperation::Join("Left".into(), Some(StagePredicate::Other)),
        inputs: vec![0, 3],
    });
    let estimates = analyze(&g, &c).estimates;
    assert_eq!(estimates[3].rows, Some(1.));
    assert_eq!(estimates[4].rows, None);
}
