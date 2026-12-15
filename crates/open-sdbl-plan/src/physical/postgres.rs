//! PostgreSQL JSON plan decoding.
use super::{Access, MAX_PLAN_BYTES, Operator, Predicate, budget, predicate};
use serde_json::Value;

/// Parse one bounded PostgreSQL JSON document without interpreting its operators.
///
/// Each operator adds an object and its child array. Reserve extra containers
/// for the statement envelope, output columns and per-worker details.
///
/// # Errors
/// Rejects oversized, excessively nested, malformed or concatenated documents.
pub fn postgres_json(doc: &[u8]) -> Result<Value, String> {
    const MAX_CONTAINERS: usize = 2 * super::MAX_DEPTH + 16;
    if doc.len() > MAX_PLAN_BYTES {
        return Err("estimated plan exceeds size limit".into());
    }

    // Bound recursive parsing and destruction even for unrelated nested metadata.
    let mut depth = 0usize;
    let mut quoted = false;
    let mut bytes = doc.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' if quoted => {
                bytes.next();
            }
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'[' | b'{' => {
                depth += 1;
                if depth > MAX_CONTAINERS {
                    return Err("EXPLAIN JSON exceeds nesting limit".into());
                }
            }
            b']' | b'}' => depth = depth.checked_sub(1).ok_or("unbalanced EXPLAIN JSON")?,
            _ => {}
        }
    }

    // The preflight above enforces the bound in JSON containers instead of operators.
    let mut reader = serde_json::Deserializer::from_slice(doc);
    reader.disable_recursion_limit();
    let mut values = reader.into_iter::<Value>();
    let value = values
        .next()
        .ok_or("empty EXPLAIN JSON")?
        .map_err(|e| format!("invalid EXPLAIN JSON: {e}"))?;
    if values.next().is_some() {
        return Err("trailing data after EXPLAIN JSON".into());
    }
    Ok(value)
}

/// Decode the ordered roots and inputs of a PostgreSQL EXPLAIN JSON document.
///
/// # Errors
/// Returns an error for malformed operator trees or documents exceeding decoder limits.
pub fn postgres(doc: &str) -> Result<Vec<Operator>, String> {
    // Validate the document budget and the array of statement roots.
    let v = postgres_json(doc.as_bytes())?;
    let roots = v
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("missing EXPLAIN root")?;
    // Share one operator budget across all roots.
    let mut count = 0;
    roots
        .iter()
        .map(|r| pg(&r["Plan"], 0, &mut count))
        .collect()
}
/// Decode one PostgreSQL node and its children within the shared budget.
fn pg(v: &Value, depth: usize, count: &mut usize) -> Result<Operator, String> {
    // Capture the reported access method and predicate roles for this node.
    budget(depth, count)?;
    let string = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let operation = string("Node Type").ok_or("missing Node Type")?;
    let access = match operation.as_str() {
        "Index Only Scan" => Some(Access::IndexOnly),
        "Bitmap Index Scan" => Some(Access::BitmapIndex),
        "Seq Scan" | "Index Scan" | "Bitmap Heap Scan" => Some(Access::BaseRow),
        _ => None,
    };
    let mut predicates = Vec::new();
    for key in [
        "Index Cond",
        "Filter",
        "Recheck Cond",
        "Join Filter",
        "Hash Cond",
        "Merge Cond",
    ] {
        if let Some(value) = string(key) {
            predicates.push(Predicate {
                role: key.to_owned(),
                columns: predicate::references(&value),
                expression: value,
            });
        }
    }
    // Decode the ordered child array before associating bitmap inputs.
    let inputs = match v.get("Plans") {
        None => vec![],
        Some(children) => children
            .as_array()
            .ok_or("invalid Plans")?
            .iter()
            .map(|c| pg(c, depth + 1, count))
            .collect::<Result<_, _>>()?,
    };
    let cost = |key: &str| v[key].as_f64().filter(|n| n.is_finite() && *n >= 0.);
    let mut op = Operator {
        postgres: Some(Box::new(super::PostgresDetails {
            startup_cost: cost("Startup Cost"),
            total_cost: cost("Total Cost"),
            width: v["Plan Width"].as_u64(),
            workers: v["Workers Planned"].as_u64(),
            join_type: string("Join Type"),
            strategy: string("Strategy"),
            group_keys: v["Group Key"]
                .as_array()
                .and_then(|keys| {
                    keys.iter()
                        .map(|k| k.as_str().map(str::to_owned))
                        .collect::<Option<Vec<_>>>()
                })
                .unwrap_or_default(),
        })),
        operation,
        label: string("Subplan Name"),
        access,
        predicates,
        inputs,
        rows: v["Plan Rows"].as_f64().filter(|n| *n >= 0.),
        table: string("Relation Name"),
        alias: string("Alias"),
        schema: string("Schema"),
        index: string("Index Name"),
        output: vec![],
    };
    if op.operation == "Bitmap Heap Scan" {
        // Bitmap Index Scan records only the index name. Its bitmap belongs
        // to the heap scan through BitmapAnd/BitmapOr, never through subplans.
        /// Inherit the heap identity through the bitmap-producing subtree.
        fn attach(
            op: &mut Operator,
            table: &Option<String>,
            schema: &Option<String>,
            alias: &Option<String>,
        ) {
            match op.operation.as_str() {
                "Bitmap Index Scan" => {
                    op.table.clone_from(table);
                    op.schema.clone_from(schema);
                    op.alias.clone_from(alias);
                }
                "BitmapAnd" | "BitmapOr" => {
                    for child in &mut op.inputs {
                        attach(child, table, schema, alias);
                    }
                }
                _ => {}
            }
        }
        // Exclude separate subplans even when the optimizer places them under this scan.
        for (child, input) in v["Plans"]
            .as_array()
            .into_iter()
            .flatten()
            .zip(&mut op.inputs)
        {
            if !matches!(
                child["Parent Relationship"].as_str(),
                Some("InitPlan" | "SubPlan")
            ) {
                attach(input, &op.table, &op.schema, &op.alias);
            }
        }
    }
    Ok(op)
}
