//! SQL Server Showplan decoding and branch-local lookup association.
use super::{Access, ColumnRef, MAX_PLAN_BYTES, Operator, Predicate, budget};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeSet;
const SHOWPLAN: &str = "http://schemas.microsoft.com/sqlserver/2004/07/showplan";
/// Match an element within the Showplan namespace.
fn named(n: Node<'_, '_>, name: &str) -> bool {
    n.has_tag_name((SHOWPLAN, name))
}
/// Decode a potentially bracket-quoted Showplan identifier.
fn ident(n: Node<'_, '_>, key: &str) -> Option<String> {
    n.attribute(key).map(|s| {
        s.strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(s)
            .replace("]]", "]")
    })
}
/// Decode the statement roots of a namespaced SQL Server Showplan document.
///
/// # Errors
/// Returns an error for invalid XML, missing operators or exceeded decoder limits.
pub fn mssql(doc: &str) -> Result<Vec<Operator>, String> {
    // Bound the document before parsing it and validate its root namespace.
    if doc.len() > MAX_PLAN_BYTES {
        return Err("estimated plan exceeds size limit".into());
    }
    let doc = Document::parse_with_options(
        doc,
        ParsingOptions {
            nodes_limit: 400_000,
            ..Default::default()
        },
    )
    .map_err(|e| format!("invalid Showplan XML: {e}"))?;
    if !named(doc.root_element(), "ShowPlanXML") {
        return Err("invalid Showplan namespace or root".into());
    }
    // Each QueryPlan contributes its own ordered statement roots.
    let mut roots = vec![];
    let mut count = 0;
    for n in doc
        .descendants()
        .filter(|n| named(*n, "QueryPlan"))
        .flat_map(|p| p.children().filter(|c| named(*c, "RelOp")))
    {
        let mut op = ms(n, 0, &mut count)?;
        op.label = n
            .ancestors()
            .find_map(|s| s.attribute("StatementId"))
            .map(|id| format!("statement {id}"));
        let mut unresolved = BTreeSet::new();
        associate_lookups(&mut op, false, &mut unresolved);
        mark_ambiguous_lookups(&mut op, &unresolved);
        roots.push(op);
    }
    if roots.is_empty() {
        return Err("missing Showplan operator".into());
    }
    Ok(roots)
}
/// Decode one RelOp, keeping descendant RelOps as independent inputs.
fn ms(n: Node<'_, '_>, depth: usize, count: &mut usize) -> Result<Operator, String> {
    // Record native cost evidence before walking this operator’s XML payload.
    budget(depth, count)?;
    let operation = n
        .attribute("PhysicalOp")
        .ok_or("missing PhysicalOp")?
        .to_owned();
    let mut op = Operator {
        operation,
        rows: n
            .attribute("EstimateRows")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.),
        ..Default::default()
    };
    // Stop at child RelOps so their predicates and outputs remain branch-local.
    let mut stack = n.children().rev().collect::<Vec<_>>();
    while let Some(c) = stack.pop() {
        if named(c, "RelOp") {
            op.inputs.push(ms(c, depth + 1, count)?);
            continue;
        }
        // Capture the primary storage identity and any explicit lookup flag.
        if named(c, "Object") && c.attribute("Table").is_some() && op.table.is_none() {
            op.table = ident(c, "Table");
            op.alias = ident(c, "Alias");
            op.schema = ident(c, "Schema");
            op.index = ident(c, "Index");
        }
        if named(c, "IndexScan") && matches!(c.attribute("Lookup"), Some("1" | "true")) {
            op.access = Some(Access::Lookup);
            op.operation = if op.operation.contains("RID") {
                "RID Lookup".into()
            } else {
                "Key Lookup".into()
            };
        }
        // Record output requirements separately from the search and residual conditions.
        if named(c, "OutputList") {
            op.output.extend(
                c.children()
                    .filter(|v| named(*v, "ColumnReference"))
                    .filter_map(|v| ident(v, "Column")),
            );
        }
        if named(c, "SeekPredicates") || named(c, "Predicate") {
            if let Some(predicate) = decode_predicate(c) {
                op.predicates.push(predicate);
            }
        }
        stack.extend(c.children().rev());
    }
    op.access = op.access.or(match op.operation.as_str() {
        "Key Lookup" | "RID Lookup" => Some(Access::Lookup),
        "Clustered Index Scan" | "Clustered Index Seek" | "Table Scan" => Some(Access::BaseStorage),
        _ => None,
    });
    Ok(op)
}
/// Extract the structured columns and original comparison evidence from a predicate.
fn decode_predicate(c: Node<'_, '_>) -> Option<Predicate> {
    let seek = named(c, "SeekPredicates");
    // Keep the qualifier supplied by Showplan on each actual column reference.
    let mut columns = c
        .descendants()
        .filter(|v| {
            named(*v, "ColumnReference")
                && (!seek || v.parent().is_some_and(|p| named(p, "RangeColumns")))
        })
        .filter_map(|v| {
            Some(ColumnRef {
                qualifier: ident(v, "Alias").or_else(|| ident(v, "Table")),
                column: ident(v, "Column")?,
            })
        })
        .collect::<Vec<_>>();
    columns.dedup();

    // Use the provider's scalar expression when available and list seek keys in key order.
    let keys = || {
        columns
            .iter()
            .map(|col| format!("[{}]", col.column.replace(']', "]]")))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let expression = if seek && !columns.is_empty() {
        // Preserve the bound expressions, including a column supplied by the outer input.
        let bounds = c
            .descendants()
            .filter(|n| named(*n, "RangeExpressions"))
            .flat_map(|n| n.children())
            .filter_map(|n| n.attribute("ScalarString"))
            .collect::<Vec<_>>();
        if bounds.is_empty() {
            keys()
        } else {
            format!("{} ({})", keys(), bounds.join(", "))
        }
    } else {
        c.descendants()
            .find_map(|v| v.attribute("ScalarString"))
            .map(str::to_owned)
            .unwrap_or_else(keys)
    };
    (!expression.is_empty()).then(|| Predicate {
        role: if seek {
            "Seek keys"
        } else {
            "Residual predicate"
        }
        .into(),
        expression,
        columns,
    })
}

/// Schema, storage relation and range variable of a lookup in this statement.
type LookupIdentity = (Option<String>, Option<String>, Option<String>);

/// Match a lookup with its unique driver on the outer side of a nested loop.
fn associate_lookups(op: &mut Operator, linked: bool, unresolved: &mut BTreeSet<LookupIdentity>) {
    // Defer unmatched lookup identities until all branches have been examined.
    if op.access == Some(Access::Lookup) && !linked {
        unresolved.insert((op.schema.clone(), op.table.clone(), op.alias.clone()));
    }

    // Only the inner lookup of this loop can depend on its driving outer input.
    let mut paired = false;
    if op.operation == "Nested Loops"
        && let [outer, inner] = op.inputs.as_mut_slice()
        && inner.access == Some(Access::Lookup)
        && inner.table.is_some()
    {
        let mut drivers = Vec::new();
        find_drivers(outer, inner, &mut drivers);
        if let [driver] = drivers.as_mut_slice() {
            driver.access = Some(Access::LookupDriver);
            paired = true;
        }
    }

    // Track linked inner lookups separately from unrelated branches with the same alias.
    for (i, child) in op.inputs.iter_mut().enumerate() {
        associate_lookups(child, paired && i == 1, unresolved);
    }
}

/// Find matching storage accesses in the subtree driving a lookup.
fn find_drivers<'a>(op: &'a mut Operator, lookup: &Operator, drivers: &mut Vec<&'a mut Operator>) {
    // Accept a single matching access leaf; joins and wrappers may contain further inputs.
    if matches!(op.operation.as_str(), "Index Scan" | "Index Seek")
        && op.table == lookup.table
        && op.schema == lookup.schema
        && op.alias == lookup.alias
    {
        drivers.push(op);
    } else {
        for child in &mut op.inputs {
            find_drivers(child, lookup, drivers);
        }
    }
}

/// Mark remaining same-identity paths conservatively when the driver is ambiguous.
fn mark_ambiguous_lookups(root: &mut Operator, unresolved: &BTreeSet<LookupIdentity>) {
    if unresolved.is_empty() {
        return;
    }
    let mut pending = vec![root];
    while let Some(op) = pending.pop() {
        if op.access.is_none()
            && matches!(op.operation.as_str(), "Index Scan" | "Index Seek")
            && unresolved.contains(&(op.schema.clone(), op.table.clone(), op.alias.clone()))
        {
            op.access = Some(Access::AmbiguousLookup);
        }
        pending.extend(&mut op.inputs);
    }
}
