//! Compare identified PostgreSQL operators without interpreting their SQL text.
use super::{Operator, Refinement};
use crate::{Analysis, IndexFinding};
use open_sdbl::query::analysis::{QueryStages, StageOperand, StageOperation, StagePredicate};
use std::collections::BTreeMap;

/// Follow only transparent one-input wrappers, never cross another join or subplan.
fn unwrap_input(mut op: &Operator) -> &Operator {
    while matches!(
        op.operation.as_str(),
        "Hash" | "Materialize" | "Memoize" | "Sort" | "Gather" | "Gather Merge"
    ) && let [input] = op.inputs.as_slice()
        && input.label.is_none()
    {
        op = input;
    }
    op
}

/// Map a direct scan and the alias of its opposite projection to the connecting join.
fn connections(ops: &[Operator]) -> BTreeMap<*const Operator, (&str, &str)> {
    let mut result = BTreeMap::new();
    let mut pending: Vec<_> = ops.iter().collect();
    while let Some(op) = pending.pop() {
        pending.extend(&op.inputs);
        if !matches!(
            op.operation.as_str(),
            "Hash Join" | "Nested Loop" | "Merge Join"
        ) || op.postgres.as_ref().and_then(|p| p.join_type.as_deref()) != Some("Inner")
        {
            continue;
        }
        let mut inputs = op.inputs.iter().filter(|o| o.label.is_none());
        let (Some(a), Some(b), None) = (inputs.next(), inputs.next(), inputs.next()) else {
            continue;
        };
        for (scan, other) in [(a, b), (b, a)] {
            let other = unwrap_input(other);
            if other.operation == "Subquery Scan"
                && let Some(alias) = other.alias.as_deref()
            {
                result.insert(
                    std::ptr::from_ref(unwrap_input(scan)),
                    (alias, op.operation.as_str()),
                );
            }
        }
    }
    result
}

/// Produce value-free comparison lines per logical source for one PostgreSQL statement.
/// Require a single preferred path and a unique native scan. Join comparison additionally
/// requires the same derived alias on the opposite side of the identified inner join.
pub fn postgres_comparisons(
    graph: &QueryStages,
    analysis: &Analysis,
    ops: &[Operator],
    matched: &BTreeMap<usize, Refinement<'_>>,
) -> BTreeMap<usize, String> {
    let mut result = BTreeMap::new();
    let joins = connections(ops);
    let mut partners = BTreeMap::<usize, Vec<usize>>::new();
    let mut aliases = BTreeMap::new();
    for stage in &graph.stages {
        match &stage.operation {
            StageOperation::Source(s) if !s.projected.is_empty() => {
                aliases.insert(s.occurrence, s.alias.as_str());
            }
            StageOperation::Join(
                kind,
                Some(StagePredicate::Compare(a, op, StageOperand::Field(b))),
            ) if kind == "Inner" && op == "=" => {
                partners.entry(a.occurrence).or_default().push(b.occurrence);
                partners.entry(b.occurrence).or_default().push(a.occurrence);
            }
            _ => {}
        }
    }
    for (&id, evidence) in matched {
        let [access] = evidence.accesses.as_slice() else {
            continue;
        };
        let scan = access.operator;
        let Some(StageOperation::Source(source)) = graph.stages.get(id).map(|s| &s.operation)
        else {
            continue;
        };
        if !source.direct || source.restricted || scan.postgres.is_none() {
            continue;
        }
        let mut preferred = analysis
            .findings
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|line| match line {
                IndexFinding::Candidate {
                    name,
                    model: Some(cost),
                    ..
                } if cost.rank == 1 => Some((Some(name.as_str()), cost)),
                IndexFinding::Sequential(cost) if cost.rank == 1 => Some((None, cost)),
                _ => None,
            });
        let (Some((index, cost)), None) = (preferred.next(), preferred.next()) else {
            continue;
        };
        let native = match (scan.operation.as_str(), scan.index.as_deref()) {
            ("Seq Scan", None) => "Seq Scan".to_string(),
            (kind @ ("Index Scan" | "Index Only Scan"), Some(name)) => format!("{kind} {name}"),
            _ => continue,
        };
        let modeled = index.map_or_else(|| "Seq Scan".into(), |name| format!("Index Scan {name}"));
        let status = |same| if same { "MATCH" } else { "DIFFERENT" };
        let mut line = format!(
            "Optimizer comparison #{} | Access path {} | Open-SDBL {modeled} | PostgreSQL {native}",
            id + 1,
            status(modeled == native)
        );
        if let Some(expected) = cost.join() {
            let actual = joins
                .get(&std::ptr::from_ref(scan))
                .and_then(|&(alias, kind)| {
                    let [partner] = partners.get(&source.occurrence)?.as_slice() else {
                        return None;
                    };
                    (*aliases.get(partner)? == alias).then_some(kind)
                });
            if let Some(actual) = actual {
                line.push_str(&format!(
                    " | Join strategy {} | Open-SDBL {expected} | PostgreSQL {actual}",
                    status(expected == actual)
                ));
            } else {
                line.push_str(" | Join strategy unknown");
            }
        }
        result.insert(id, line);
    }
    result
}
