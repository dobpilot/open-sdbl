//! Compare ordered operator trees without retaining SQL or database identifiers.
use open_sdbl_plan::physical;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Decode exactly one bounded JSON value independently of the production parser.
pub(super) fn read_json(raw: &[u8]) -> Result<Value, &'static str> {
    if raw.len() > 8 * 1024 * 1024 {
        return Err("plan_limit");
    }
    // Deep plans exceed serde_json's default depth. Bound nesting before recursion.
    let mut depth = 0usize;
    let (mut string, mut escaped) = (false, false);
    for &byte in raw {
        if escaped {
            escaped = false;
        } else if string && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            string = !string;
        } else if !string {
            match byte {
                b'[' | b'{' => {
                    depth += 1;
                    if depth > 300 {
                        return Err("depth_limit");
                    }
                }
                b']' | b'}' => depth = depth.checked_sub(1).ok_or("balance")?,
                _ => {}
            }
        }
    }
    // Refuse concatenated plans, even when the first value is valid.
    let mut reader = serde_json::Deserializer::from_slice(raw);
    reader.disable_recursion_limit();
    let mut stream = reader.into_iter::<Value>();
    let value = stream.next().ok_or("empty")?.map_err(|_| "json")?;
    if stream.next().is_some() {
        return Err("trailing");
    }
    Ok(value)
}

/// Preserve the distinction between an emitted zero and an unmeasured operator.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scope {
    Once(f64),
    Skipped,
    Repeated { calls: u64, rows: f64 },
    Parallel,
    Missing,
}

impl Scope {
    /// Extract only counters comparable to a single estimated invocation.
    fn once(self) -> Option<f64> {
        if let Self::Once(rows) = self {
            Some(rows)
        } else {
            None
        }
    }

    /// Reject negative, nonfinite and missing counts without fabricating a zero.
    fn measured(calls: Option<u64>, rows: Option<f64>) -> Self {
        match (calls, rows.filter(|v| v.is_finite() && *v >= 0.)) {
            (Some(0), _) => Self::Skipped,
            (Some(1), Some(n)) => Self::Once(n),
            (Some(calls), Some(rows)) => Self::Repeated { calls, rows },
            _ => Self::Missing,
        }
    }
}

/// Keep runtime counters separate from estimates on the same operator.
pub(super) struct Execution {
    pub rows: f64,
    pub nodes: Vec<Node>,
}

impl Execution {
    /// Check the independently read single scan before using its output count.
    pub(super) fn scan_rows(&self, estimate: f64, comparison: &Value) -> Option<f64> {
        if comparison["same_shape"] != true || comparison["faithful"] != true {
            return None;
        }
        let [_, scan] = self.nodes.as_slice() else {
            panic!("expected a single scan input")
        };
        if let Some(pair) = comparison["pairs"].as_array()?.first() {
            assert_eq!(pair["estimate"].as_f64(), Some(estimate));
        }
        scan.scope.once()
    }
}

/// Preorder plus depth encodes ordered branches independently of provider node IDs.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Shape {
    depth: usize,
    op: String,
    relation: Option<String>,
    alias: Option<String>,
    index: Option<String>,
    schema: Option<String>,
    roles: Vec<String>,
}

/// Runtime output is comparable only for a single execution of this operator.
pub(super) struct Node {
    shape: Shape,
    estimate: Option<f64>,
    scope: Scope,
    // These expressions are private and are never exported to the ledger.
    semantics: Vec<String>,
}

impl Node {
    /// Borrow the native fields used to verify the terminal without exporting expressions.
    pub(super) fn display_evidence(&self) -> (&str, Option<f64>, &[String]) {
        (&self.shape.op, self.estimate, &self.shape.roles)
    }
}

/// Visit PostgreSQL subplans and ordinary children in document order.
pub(super) fn postgres(doc: &Value) -> Vec<Node> {
    let mut nodes = vec![];
    let mut stack = vec![(0, &doc[0]["Plan"])];
    while let Some((depth, n)) = stack.pop() {
        let text = |key: &str| n[key].as_str().map(str::to_owned);
        let shape = Shape {
            depth,
            op: text("Node Type").unwrap_or_default(),
            relation: text("Relation Name"),
            alias: text("Alias"),
            index: text("Index Name"),
            schema: text("Schema"),
            roles: [
                "Index Cond",
                "Filter",
                "Recheck Cond",
                "Join Filter",
                "Hash Cond",
                "Merge Cond",
            ]
            .into_iter()
            .filter(|key| n[*key].is_string())
            .map(str::to_owned)
            .collect(),
        };
        // A Gather may have serial children alongside workers. Prefer explicit evidence.
        let scope = if n["Parallel Aware"] == true
            || n["Workers"].as_array().is_some_and(|v| !v.is_empty())
        {
            Scope::Parallel
        } else {
            Scope::measured(n["Actual Loops"].as_u64(), n["Actual Rows"].as_f64())
        };
        nodes.push(Node {
            shape,
            estimate: n["Plan Rows"].as_f64(),
            semantics: [
                "Parent Relationship",
                "Subplan Name",
                "Join Type",
                "Strategy",
                "Group Key",
                "Grouping Sets",
                "Sort Key",
                "Filter",
                "Index Cond",
                "Recheck Cond",
                "Join Filter",
                "Hash Cond",
                "Merge Cond",
            ]
            .iter()
            .filter_map(|k| n.get(*k).map(|v| format!("{k}={v}")))
            .collect(),
            scope,
        });
        if let Some(children) = n["Plans"].as_array() {
            stack.extend(children.iter().rev().map(|child| (depth + 1, child)));
        }
    }
    nodes
}

/// Read only each RelOp's own storage object and runtime counters.
pub(super) fn mssql(xml: &str) -> Vec<Node> {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return vec![];
    };
    doc.descendants()
        .filter(|n| n.has_tag_name("RelOp"))
        .map(|n| {
            let depth = n
                .ancestors()
                .skip(1)
                .filter(|a| a.has_tag_name("RelOp"))
                .count();
            let own = |child: &roxmltree::Node<'_, '_>| {
                child.ancestors().find(|p| p.has_tag_name("RelOp")) == Some(n)
            };
            let object = n
                .descendants()
                .filter(|c| c.has_tag_name("Object") && c.has_attribute("Table"))
                .find(own);
            let ident = |key: &str| {
                let v = object?.attribute(key)?;
                Some(
                    v.strip_prefix('[')
                        .and_then(|v| v.strip_suffix(']'))
                        .unwrap_or(v)
                        .replace("]]", "]"),
                )
            };
            let mut op = n.attribute("PhysicalOp").unwrap_or_default().to_owned();
            if n.descendants()
                .filter(|c| {
                    c.has_tag_name("IndexScan")
                        && matches!(c.attribute("Lookup"), Some("1" | "true"))
                })
                .any(|c| own(&c))
            {
                op = if op.contains("RID") {
                    "RID Lookup"
                } else {
                    "Key Lookup"
                }
                .into();
            }
            let shape = Shape {
                depth,
                op,
                relation: ident("Table"),
                alias: ident("Alias"),
                index: ident("Index"),
                schema: ident("Schema"),
                roles: n
                    .descendants()
                    .filter(own)
                    .filter_map(|c| {
                        if c.has_tag_name("SeekPredicates") {
                            Some("Seek keys".into())
                        } else if c.has_tag_name("Predicate") {
                            Some("Residual predicate".into())
                        } else {
                            None
                        }
                    })
                    .collect(),
            };
            // Repeated or parallel inputs cannot be compared to one optimizer invocation.
            let mut counters = n
                .children()
                .filter(|c| c.has_tag_name("RunTimeInformation"))
                .flat_map(|info| info.children())
                .filter(|c| c.has_tag_name("RunTimeCountersPerThread"));
            let scope = match (counters.next(), counters.next()) {
                (_, Some(_)) => Scope::Parallel,
                (None, None) => Scope::Missing,
                (Some(c), None) => Scope::measured(
                    c.attribute("ActualExecutions").and_then(|v| v.parse().ok()),
                    c.attribute("ActualRows").and_then(|v| v.parse().ok()),
                ),
            };
            Node {
                shape,
                estimate: n
                    .attribute("EstimateRows")
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite() && *v >= 0.),
                semantics: n
                    .attribute("LogicalOp")
                    .into_iter()
                    .chain(
                        n.descendants()
                            .filter(own)
                            .filter_map(|c| c.attribute("ScalarString")),
                    )
                    .map(str::to_owned)
                    .collect(),
                scope,
            }
        })
        .collect()
}

/// Project the same physical fields that the CLI obtains from the production decoder.
fn decoded(doc: &str, pg: bool) -> Option<Vec<Node>> {
    let roots = if pg {
        physical::postgres(doc)
    } else {
        physical::mssql(doc)
    }
    .ok()?;
    let mut stack = roots
        .into_iter()
        .rev()
        .map(|op| (0, op))
        .collect::<Vec<_>>();
    let mut result = vec![];
    while let Some((depth, op)) = stack.pop() {
        // Bitmap inputs inherit the heap identity in the CLI only.
        let bitmap = op.operation == "Bitmap Index Scan";
        let shape = Shape {
            depth,
            op: op.operation,
            relation: op.table.filter(|_| !bitmap),
            alias: op.alias.filter(|_| !bitmap),
            index: op.index,
            schema: op.schema.filter(|_| !bitmap),
            roles: op.predicates.into_iter().map(|p| p.role).collect(),
        };
        result.push(Node {
            shape,
            estimate: op.rows,
            scope: Scope::Missing,
            semantics: Vec::new(),
        });
        stack.extend(op.inputs.into_iter().rev().map(|child| (depth + 1, child)));
    }
    Some(result)
}

/// Score non-root operators only when the entire ordered physical shape agrees.
pub(super) fn compare(doc: &str, execution: Option<&Execution>) -> Value {
    let pg = doc.trim_start().starts_with('[');
    let native = if pg {
        read_json(doc.as_bytes())
            .map(|doc| postgres(&doc))
            .unwrap_or_default()
    } else {
        mssql(doc)
    };
    let faithful = decoded(doc, pg).is_some_and(|tree| {
        tree.len() == native.len()
            && tree
                .iter()
                .zip(&native)
                .all(|(a, b)| a.shape == b.shape && a.estimate == b.estimate)
    });
    let same = execution.map(|e| {
        native
            .iter()
            .map(|n| (&n.shape, &n.semantics))
            .eq(e.nodes.iter().map(|n| (&n.shape, &n.semantics)))
    });
    let mut pairs = vec![];
    let mut exclusions = BTreeMap::<&str, usize>::new();
    let mut repeats = vec![];
    if let Some(e) = execution.filter(|_| same == Some(true) && faithful) {
        // Equal signatures in multiple branches cannot identify a unique occurrence.
        let mut counts = BTreeMap::new();
        for n in native.iter().skip(1) {
            *counts.entry((&n.shape, &n.semantics)).or_insert(0usize) += 1;
        }
        for (n, r) in native.iter().zip(&e.nodes).skip(1) {
            if counts[&(&n.shape, &n.semantics)] > 1 {
                *exclusions.entry("ambiguous").or_default() += 1;
                continue;
            }
            // Only unique ordered branches with the same predicate roles are comparable.
            let reason = match (n.estimate, r.scope) {
                (Some(estimate), Scope::Once(actual)) => {
                    pairs.push(json!({"op":n.shape.op,"estimate":estimate,"actual":actual}));
                    continue;
                }
                (None, Scope::Once(_)) => "no_estimate",
                (_, Scope::Skipped) => "skipped",
                (_, Scope::Missing) => "no_counters",
                (_, Scope::Parallel) => "parallel",
                (_, Scope::Repeated { calls, rows }) => {
                    // PostgreSQL reports rounded per-loop rows. TDS reports a thread total.
                    repeats.push(json!({"op":n.shape.op, "calls":calls,"rows":rows,
                        "unit":if pg {"per_loop"} else {"total"},
                        "rounding_bound":if pg {Some(0.5)} else {None}}));
                    "repeated"
                }
            };
            *exclusions.entry(reason).or_default() += 1;
        }
    }
    json!({"nodes":native.len(),"faithful":faithful,"same_shape":same,"pairs":pairs,
        "exclusions":exclusions, "repeated":repeats})
}

/// Read the native estimate independently of the production decoder.
pub(super) fn estimate(doc: &str) -> Option<f64> {
    if doc.trim_start().starts_with('[') {
        pg_root(&read_json(doc.as_bytes()).ok()?, "Plan Rows")
    } else {
        ms_root(doc, false)
    }
}

/// Accept exactly one statement and a single root execution.
pub(super) fn pg_root(doc: &serde_json::Value, key: &str) -> Option<f64> {
    let [stmt] = doc.as_array()?.as_slice() else {
        return None;
    };
    let root = &stmt["Plan"];
    if key == "Actual Rows" && root["Actual Loops"].as_f64() != Some(1.) {
        return None;
    }
    root[key].as_f64().filter(|v| v.is_finite() && *v >= 0.)
}

/// Only root counters contribute to output, even for nested loops and parallel plans.
pub(super) fn ms_root(xml: &str, actual: bool) -> Option<f64> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut roots = doc.descendants().filter(|n| {
        n.has_tag_name("RelOp") && n.parent().is_some_and(|p| p.has_tag_name("QueryPlan"))
    });
    let root = roots.next()?;
    if roots.next().is_some() {
        return None;
    }
    if !actual {
        return root
            .attribute("EstimateRows")?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.);
    }
    // SQL Server can defer Compute Scalar and omit its runtime counters.
    // Follow only a unique, row-preserving input. The TDS count must also agree.
    let mut node = root;
    let info = loop {
        if let Some(info) = node
            .children()
            .find(|n| n.has_tag_name("RunTimeInformation"))
        {
            break info;
        }
        if node.attribute("PhysicalOp") != Some("Compute Scalar") {
            return None;
        }
        let mut inputs = node
            .children()
            .filter(|n| n.has_tag_name("ComputeScalar"))
            .flat_map(|op| op.children())
            .filter(|n| n.has_tag_name("RelOp"));
        node = inputs.next()?;
        if inputs.next().is_some() {
            return None;
        }
    };
    let mut rows = 0u64;
    let mut executed = false;
    let mut workers = std::collections::BTreeSet::new();
    for thread in info
        .children()
        .filter(|n| n.has_tag_name("RunTimeCountersPerThread"))
    {
        // Duplicate thread records would count one worker twice.
        if let Some(id) = thread.attribute("Thread")
            && !workers.insert(id.parse::<u64>().ok()?)
        {
            return None;
        }
        let count = thread.attribute("ActualRows")?.parse::<u64>().ok()?;
        let calls = thread.attribute("ActualExecutions")?.parse::<u64>().ok()?;
        if calls > 1 || (calls == 0 && count > 0) {
            return None;
        }
        rows = rows.checked_add(count)?;
        executed |= calls == 1;
    }
    executed.then_some(rows as f64)
}
