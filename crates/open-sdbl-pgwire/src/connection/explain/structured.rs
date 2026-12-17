//! Value-free JSON evidence for pgwire and the MCP analysis functions.
use super::*;
use crate::connection::{
    analysis_catalog::{Answer, Failure, column_kind, names},
    analysis_compare as compare,
};
use open_sdbl::query::{ParameterDate, ParameterValue, find_metadata_object};
use open_sdbl_pgwire_client::request::*;
use serde_json::{Value, json};

fn bind(
    snapshot: &MetadataSnapshot,
    visible: &BTreeSet<String>,
    input: Vec<Parameter>,
) -> Result<Vec<QueryParameter>, Failure> {
    let invalid = || Failure::new("invalid_parameter");
    if input.len() > 128 || !valid_lists(&input) {
        return Err(invalid());
    }
    let mut names = BTreeSet::new();
    input
        .into_iter()
        .map(|Parameter { name, value }| {
            if name.trim().is_empty() || name.starts_with('&') || !names.insert(name.to_lowercase())
            {
                return Err(invalid());
            }
            value
                .validate_reference(&name)
                .map_err(|e| Failure(json!(e)))?;
            let value = match value {
                Input::List { items } => ParameterValue::List(
                    items
                        .into_iter()
                        .map(|item| scalar(snapshot, visible, item.into()))
                        .collect::<Result<Vec<_>, _>>()?,
                ),
                item => scalar(snapshot, visible, item)?,
            };
            Ok(QueryParameter::new(name, value))
        })
        .collect()
}

fn scalar(
    snapshot: &MetadataSnapshot,
    visible: &BTreeSet<String>,
    value: Input,
) -> Result<ParameterValue, Failure> {
    let invalid = || Failure::new("invalid_parameter");
    Ok(match value {
        Input::Null => ParameterValue::Null,
        Input::String { value } => ParameterValue::String(value),
        Input::Boolean { value } => ParameterValue::Boolean(value),
        Input::Number { unscaled, scale } if scale <= 38 => ParameterValue::Number {
            unscaled: unscaled.into(),
            scale,
        },
        Input::Date {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } => ParameterValue::Date(
            ParameterDate::new(year, month, day, hour, minute, second).map_err(|_| invalid())?,
        ),
        Input::Uuid { value } => ParameterValue::Uuid(value.parse().map_err(|_| invalid())?),
        Input::Reference { object, hex }
            if hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            if !visible.contains(&object) {
                return Err(invalid());
            }
            let obj = find_metadata_object(snapshot, &object).map_err(|_| invalid())?;
            let mut id = [0; 16];
            for (i, b) in id.iter_mut().enumerate() {
                *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| invalid())?;
            }
            ParameterValue::Reference {
                object: ObjectId::from(&obj.guid),
                id,
            }
        }
        _ => return Err(invalid()),
    })
}

fn operation(op: &StageOperation) -> &'static str {
    use StageOperation::*;
    match op {
        Source(_) => "source",
        Constant => "constant",
        Filter(_) => "filter",
        SeparationFilter(_) => "separation_filter",
        Join(..) => "join",
        Aggregate(_) => "aggregate",
        MonthlyAggregate(..) => "monthly_aggregate",
        Project => "project",
        Sort => "sort",
        Distinct | DistinctField(_) | DistinctFields(_) => "distinct",
        Limit(_) => "limit",
        Union(true) => "union_all",
        Union(false) => "union",
        Section => "section",
        Totals => "totals",
    }
}

fn columns(
    snapshot: &MetadataSnapshot,
    cols: &[CompiledColumn],
    visible: &BTreeSet<String>,
) -> Vec<Value> {
    cols.iter()
        .map(|c| json!({"label":c.label,"kind":column_kind(snapshot,&c.kind,visible)}))
        .collect()
}

fn native(ops: &[physical::Operator], hide_storage: bool) -> Vec<Value> {
    ops.iter()
        .map(|op| {
            json!({"operation":op.operation,"table":(!hide_storage).then_some(&op.table),"index":(!hide_storage).then_some(&op.index),
        "estimated_rows":op.rows,"access":op.access.as_ref().map(|a|format!("{a:?}")),
        "inputs":native(&op.inputs,hide_storage)})
        })
        .collect()
}

impl Request {
    async fn acquire_json(
        &self,
        db: &mut impl EngineSession,
        state: &GatewayState,
        query: &CompiledQuery,
        visible: &BTreeSet<String>,
    ) -> Value {
        let (catalog, _, warning) = db.plan_statistics(&self.graph, false).await;
        let mut value = self.evidence(state.snapshot(), visible, &catalog, usize::from(warning));
        if self.mode.native {
            let mut plans = Vec::new();
            for sql in reads(query) {
                let operators = estimated_operators(db, state.dialect(), sql).await;
                plans.push(
                    operators
                        .as_deref()
                        .map(|ops| native(ops, self.hide_storage)),
                );
            }
            value["native_plan"] = json!(plans.first().and_then(Option::as_ref));
            value["nested_plans"] = json!(&plans[1..]);
        }
        value
    }

    fn evidence(
        &self,
        snapshot: &MetadataSnapshot,
        visible: &BTreeSet<String>,
        catalog: &open_sdbl_plan::Catalog,
        warnings: usize,
    ) -> Value {
        let analysis = open_sdbl_plan::analyze(&self.graph, catalog);
        let stages = self
            .graph
            .stages
            .iter()
            .enumerate()
            .map(|(id, stage)| {
                let estimate = &analysis.estimates[id];
                let findings = analysis
                    .findings
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .flat_map(labels::finding_lines)
                    .collect::<Vec<_>>();
                let mut item = json!({
                    "id": id, "operation": operation(&stage.operation), "inputs": stage.inputs,
                    "estimated_rows": estimate.rows,
                    "basis": labels::stage_basis_label(&stage.operation,estimate.basis),
                    "selectivity": analysis.filter_details.get(&id), "index_findings": findings
                });
                if let StageOperation::Source(source) = &stage.operation {
                    item["source"] = json!(source.name.split('(').next());
                    if !self.hide_storage {
                        item["storage"] = json!(source.storage);
                    }
                    item["alias"] = json!(source.alias);
                }
                if self.scoped {
                    item["estimated_rows"] = Value::Null;
                    item["basis"] = json!("withheld");
                    item["selectivity"] = Value::Null;
                } else if let StageOperation::Filter(_) = &stage.operation
                    && let [input] = stage.inputs.as_slice()
                {
                    // This is the surviving fraction of the immediate input. Joins
                    // and aggregates can change cardinality for other reasons.
                    let before = analysis.estimates[*input].rows;
                    let fraction = before.zip(estimate.rows).and_then(|(n, selected)| {
                        (n > 0. && (0.0..=n).contains(&selected)).then(|| selected / n)
                    });
                    item["estimated_input_rows"] = json!(before);
                    item["estimated_selectivity"] = json!(fraction);
                    item["predicate_estimates"] = Value::Array(
                        analysis.predicates[&id]
                            .iter()
                            .map(|term| {
                                json!({"condition":term.condition, "fraction":term.fraction,
                            "basis":labels::basis_label(term.basis)})
                            })
                            .collect(),
                    );
                }
                if self.hide_storage {
                    item["index_findings"] = json!([]);
                }
                item
            })
            .collect::<Vec<_>>();
        let tables = catalog
            .iter()
            .filter(|_| !self.hide_storage)
            .map(|(name, t)| {
                let columns = t.columns.iter().map(|(name,c)| {
                json!({"name": name, "distinct": c.distinct, "null_fraction": c.null_fraction})
            }).collect::<Vec<_>>();
                let indexes = t
                    .indexes
                    .iter()
                    .map(|i| {
                        json!({
                            "name": i.name, "keys": i.keys, "included": i.included,
                            "clustered": i.clustered, "unique": i.unique, "usable": i.usable,
                            "conditional": i.conditional
                        })
                    })
                    .collect::<Vec<_>>();
                json!({
                    "table": name, "estimated_rows": t.rows, "columns": columns,
                    "indexes": indexes, "indexes_known": t.indexes_known
                })
            })
            .collect::<Vec<_>>();
        let query = self.query.as_ref();
        let nested = query.into_iter().flat_map(|q|&q.nested)
            .map(|n| json!({"label":n.label,"position":n.position,"columns":columns(snapshot,&n.columns,visible)}))
            .collect::<Vec<_>>();
        json!({"columns":query.map(|q|columns(snapshot,&q.columns,visible)).unwrap_or_default(),"nested":nested,"stages":stages,"tables":tables,
            "roots":self.graph.roots.last().map(|(_,i)|[*i]),
            "statement_roots":self.statement_roots.iter().flatten().enumerate().map(|(i,r)|json!({
                "statement":i,"stage":r.stage,"role":if r.placement{"placement"}else{"result"},"dependencies":r.dependencies
            })).collect::<Vec<_>>(),"withheld":self.scoped,"storage_withheld":self.hide_storage,"warning_count":warnings})
    }
}

impl<E: Engine, S: AsyncRead + AsyncWrite + Unpin + Send + 'static> Client<E, S> {
    fn report_request(
        &mut self,
        which: &str,
        text: &str,
        params: &[QueryParameter],
        native: bool,
    ) -> Result<Request, Failure> {
        if text.len() > 64 * 1024 {
            return Err(Failure::new("report_too_large"));
        }
        let mode = Mode {
            json: true,
            native,
            ..Mode::default()
        };
        let request = self.explain_batch(mode, text, params).map_err(|err| {
            let pos = err.position.map(|p| {
                text.chars()
                    .take(p.saturating_sub(1))
                    .fold((1, 1), |(line, col), c| {
                        if c == '\n' {
                            (line + 1, 1)
                        } else {
                            (line, col + 1)
                        }
                    })
            });
            Failure(json!({
                "error":"compilation", "input":which, "sqlstate":err.code,
                "line":pos.map(|p|p.0), "column":pos.map(|p|p.1)
            }))
        })?;
        if request.statement_roots.is_none() || request.query.is_none() {
            return Err(Failure::new("single_report_required"));
        }
        if request.graph.stages.len() > 512
            || request
                .query
                .as_ref()
                .is_some_and(|q| q.sql.len() > 1024 * 1024)
        {
            return Err(Failure::new("report_too_large"));
        }
        Ok(request)
    }

    pub(super) async fn json_plan(&mut self, request: &Request) -> Result<Value, ErrorFields> {
        let visible = names(self.catalog());
        let state = Arc::clone(&self.state);
        let snapshot = state.snapshot();
        let Some(query) = request.query.as_ref().filter(|_| !request.scoped) else {
            return Ok(request.evidence(snapshot, &visible, &Default::default(), 0));
        };
        if let Err(e) = self.session().await {
            if self.transaction != TransactionStatus::Idle {
                return Err(e);
            }
            return Ok(request.evidence(snapshot, &visible, &Default::default(), 1));
        }
        let db = self.db.as_mut().expect("open session");
        let cancellation = db.cancellation();
        let mut signal = self.key.signal.clone();
        signal.mark_unchanged();
        tokio::select! {
            result = request.acquire_json(db,&state,query,&visible) => {
                if self.transaction == TransactionStatus::Block && !db.transaction_active().await.unwrap_or(false) {
                    return Err(ErrorFields::error("08006","EXPLAIN lost its database transaction"));
                }
                Ok(result)
            },
            _ = signal.changed() => {
                let _ = db.cancel(cancellation).await;
                Err(cancelled())
            }
        }
    }

    pub(in crate::connection) async fn explain_analysis(&mut self, args: Explain) -> Answer {
        let visible = names(self.catalog());
        let params = bind(self.state.snapshot(), &visible, args.parameters)?;
        let request = self.report_request("query", &args.query, &params, args.native_plan)?;
        self.json_plan(&request)
            .await
            .map_err(|_| Failure::new("plan_unavailable"))
    }

    pub(in crate::connection) async fn validate_analysis(
        &mut self,
        original: &str,
        candidate: &str,
        options: CompareOptions,
    ) -> Answer {
        if options.compare_rows && !self.shared.allow_compare {
            return Err(Failure::new("comparison_disabled"));
        }
        if options.compare_rows && self.transaction != TransactionStatus::Idle {
            return Err(Failure::new("autocommit_required"));
        }
        let visible = names(self.catalog());
        let params = bind(self.state.snapshot(), &visible, options.parameters)?;
        let a = self.report_request("original", original, &params, false)?;
        let b = self.report_request("candidate", candidate, &params, false)?;
        let (Some(left), Some(right)) = (&a.query, &b.query) else {
            return Err(Failure::new("no_result_set"));
        };
        let compatible = compare::compatible(left, right);
        let plan_error = |_: ErrorFields| Failure::new("plan_unavailable");
        let first = self.json_plan(&a).await.map_err(plan_error)?;
        let second = self.json_plan(&b).await.map_err(plan_error)?;
        let comparison = if !options.compare_rows {
            json!({"status":"not_requested","rows_equal":null})
        } else if !compatible {
            json!({"status":"incompatible_columns","rows_equal":null})
        } else if a.scoped || b.scoped {
            json!({"status":"restricted_source","rows_equal":null})
        } else {
            let mut signal = self.key.signal.clone();
            signal.mark_unchanged();
            let mut db = self
                .shared
                .engine
                .open()
                .await
                .map_err(|_| Failure::new("comparison_unavailable"))?;
            let cancellation = db.cancellation();
            let outcome = tokio::select! {
                result = compare::run(&mut db,left,right,options.ordered) => result,
                _ = signal.changed() => {
                    let _ = db.cancel(cancellation).await;
                    return Err(Failure::new("cancelled"))
                }
            };
            let _ = db.close().await;
            outcome
        };
        Ok(
            json!({"columns_match":compatible,"original":first,"candidate":second,"comparison":comparison}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_plan_exposes_access_and_estimates_without_predicates() {
        let doc = json!([{"Plan":{
            "Node Type":"Index Scan", "Relation Name":"_reference53",
            "Index Name":"_reference53_2", "Plan Rows":3,
            "Index Cond":"(_code = 'sentinel')", "Output":["'sentinel'"]
        }}]);
        let plan = physical::postgres(&doc.to_string()).unwrap();
        let safe = native(&plan, false);
        assert!(native(&plan, true)[0]["index"].is_null());
        assert_eq!(safe[0]["index"], "_reference53_2");
        assert_eq!(safe[0]["estimated_rows"], 3.0);
        assert!(!json!(safe).to_string().contains("sentinel"));
    }
}
