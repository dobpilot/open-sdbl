//! Compact, value-free projections of authorized pgwire EXPLAIN results.
use crate::Failure;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Plan {
    storage_withheld: bool,
    warning_count: usize,
    roots: Vec<usize>,
    #[serde(default)]
    statement_roots: Option<Vec<StatementRoot>>,
    stages: Vec<Stage>,
    tables: Vec<Table>,
    native_plan: Option<Vec<Operator>>,
    #[serde(default)]
    nested_plans: Vec<Option<Vec<Operator>>>,
}

#[derive(Deserialize)]
struct StatementRoot {
    stage: usize,
    role: String,
}

#[derive(Deserialize)]
struct Stage {
    id: usize,
    operation: String,
    inputs: Vec<usize>,
    estimated_rows: Option<f64>,
    estimated_input_rows: Option<f64>,
    estimated_selectivity: Option<f64>,
    basis: String,
    predicate_estimates: Option<Vec<Predicate>>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Predicate {
    condition: String,
    fraction: Option<f64>,
    basis: String,
}

#[derive(Deserialize)]
struct Table {
    table: String,
    estimated_rows: Option<f64>,
}

#[derive(Deserialize)]
struct Operator {
    #[serde(flatten)]
    access: Access,
    inputs: Vec<Operator>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Access {
    operation: String,
    table: Option<String>,
    index: Option<String>,
    access: Option<String>,
    estimated_rows: Option<f64>,
}

impl Access {
    fn full_scan(&self) -> bool {
        matches!(
            self.operation.as_str(),
            "Seq Scan" | "Parallel Seq Scan" | "Table Scan" | "Clustered Index Scan"
        )
    }
}

fn collect_access(ops: Vec<Operator>, out: &mut Vec<Access>) {
    for op in ops {
        if op.access.table.is_some()
            || op.access.index.is_some()
            || op.access.access.is_some()
            || op.access.full_scan()
        {
            out.push(op.access);
        }
        collect_access(op.inputs, out);
    }
}

#[derive(Serialize)]
struct Filter {
    stage: usize,
    estimated_input_rows: Option<f64>,
    estimated_rows: Option<f64>,
    estimated_selectivity: Option<f64>,
    basis: String,
    predicate_estimates: Option<Vec<Predicate>>,
}

#[derive(Serialize)]
pub(super) struct Evidence {
    estimated_output_rows: Option<f64>,
    output_basis: String,
    filters: Vec<Filter>,
    storage_withheld: bool,
    warning_count: usize,
    access_paths: Vec<Access>,
    full_scans: Option<usize>,
    scan_row_visits_proxy: Option<f64>,
}

impl Evidence {
    pub fn read(value: Value, risks: &mut BTreeSet<&'static str>) -> Result<Self, Failure> {
        if value.get("error").is_some() {
            return Err(Failure(value));
        }
        if value["withheld"] != false {
            return Err(Failure::new("estimates_withheld"));
        }
        let invalid = || Failure::new("invalid_gateway_plan");
        let p: Plan = serde_json::from_value(value).map_err(|_| invalid())?;
        let [root] = p.roots.as_slice() else {
            return Err(invalid());
        };
        if let Some(statements) = &p.statement_roots {
            let Some((result, producers)) = statements.split_last() else {
                return Err(invalid());
            };
            if result.stage != *root
                || result.role != "result"
                || producers
                    .iter()
                    .any(|s| s.role != "placement" || s.stage >= *root)
            {
                return Err(invalid());
            }
        }
        let root = p
            .stages
            .get(*root)
            .filter(|s| s.id == *root)
            .ok_or_else(invalid)?;
        let mut output = root.estimated_rows;
        let mut basis = root.basis.clone();
        if output.is_none()
            && let Some([op]) = p.native_plan.as_deref()
            && op.access.estimated_rows.is_some()
        {
            output = op.access.estimated_rows;
            basis = "native_root".into();
        }
        if output.is_none() {
            risks.insert("unknown_output_rows");
        }
        if p.warning_count > 0 {
            risks.insert("statistics_warning");
        }
        let mut filters = Vec::new();
        for s in &p.stages {
            match s.operation.as_str() {
                "join" => {
                    risks.insert("check_join_multiplicity");
                }
                "aggregate" | "monthly_aggregate" | "totals" => {
                    risks.insert("regroup_across_windows");
                }
                "distinct" | "union" => {
                    risks.insert("non_additive_results");
                }
                "limit" => {
                    risks.insert("global_limit");
                }
                "filter" => {
                    let before = s
                        .estimated_input_rows
                        .or_else(|| match s.inputs.as_slice() {
                            [id] => p.stages.get(*id)?.estimated_rows,
                            _ => None,
                        });
                    let fraction = s.estimated_selectivity.or_else(|| {
                        let (n, out) = before.zip(s.estimated_rows)?;
                        (n > 0. && (0.0..=n).contains(&out)).then(|| out / n)
                    });
                    if fraction.is_none() {
                        risks.insert("unknown_filter_selectivity");
                    }
                    filters.push(Filter {
                        stage: s.id,
                        estimated_input_rows: before,
                        estimated_rows: s.estimated_rows,
                        estimated_selectivity: fraction,
                        basis: s.basis.clone(),
                        predicate_estimates: s.predicate_estimates.clone(),
                    });
                }
                _ => {}
            }
        }
        let mut access_paths = Vec::new();
        let complete = !p.storage_withheld
            && p.native_plan.as_ref().is_some_and(|ops| !ops.is_empty())
            && p.nested_plans
                .iter()
                .all(|plan| plan.as_ref().is_some_and(|ops| !ops.is_empty()));
        if !complete {
            risks.insert("incomplete_access_evidence");
        }
        if !p.storage_withheld {
            for ops in p
                .native_plan
                .into_iter()
                .chain(p.nested_plans.into_iter().flatten())
            {
                collect_access(ops, &mut access_paths);
            }
        }
        let full_scans = complete.then(|| access_paths.iter().filter(|a| a.full_scan()).count());
        // One table population per planned full rowstore scan. No loop counts,
        // cache model, index pages or physical bytes can be inferred here.
        let scan_row_visits_proxy = full_scans.and_then(|_| {
            access_paths
                .iter()
                .filter(|a| a.full_scan())
                .try_fold(0_f64, |sum, a| {
                    let name = a.table.as_ref()?;
                    let mut tables = p
                        .tables
                        .iter()
                        .filter(|t| t.table.eq_ignore_ascii_case(name));
                    let rows = tables.next()?.estimated_rows?;
                    (tables.next().is_none() && (sum + rows).is_finite()).then_some(sum + rows)
                })
        });
        Ok(Self {
            estimated_output_rows: output,
            output_basis: basis,
            filters,
            storage_withheld: p.storage_withheld,
            warning_count: p.warning_count,
            access_paths,
            full_scans,
            scan_row_visits_proxy,
        })
    }
}

#[derive(Serialize)]
pub(super) struct Part {
    pub start_day: usize,
    pub end_day_exclusive: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_index: Option<usize>,
    #[serde(flatten)]
    pub evidence: Evidence,
}

#[derive(Serialize)]
pub(super) struct Comparison {
    pub kind: &'static str,
    pub window_days: Option<usize>,
    pub partitions: Vec<Part>,
    estimated_output_sum: Option<f64>,
    peak_output_rows: Option<f64>,
    mean_output_rows: Option<f64>,
    peak_to_mean: Option<f64>,
    full_scans: Option<usize>,
    scan_row_visits_proxy: Option<f64>,
    scan_visits_vs_baseline: Option<f64>,
    repeated_scan_tables: BTreeMap<String, usize>,
}

impl Comparison {
    pub fn new(
        window_days: Option<usize>,
        partitions: Vec<Part>,
        baseline: &Evidence,
        risks: &mut BTreeSet<&'static str>,
    ) -> Self {
        let measures = |f: fn(&Evidence) -> Option<f64>| {
            partitions
                .iter()
                .map(|p| f(&p.evidence))
                .sum::<Option<f64>>()
                .filter(|sum| sum.is_finite())
        };
        let estimated_output_sum = measures(|e| e.estimated_output_rows);
        let mean_output_rows = estimated_output_sum.map(|sum| sum / partitions.len() as f64);
        let peak_output_rows = estimated_output_sum.and_then(|_| {
            partitions
                .iter()
                .filter_map(|p| p.evidence.estimated_output_rows)
                .reduce(f64::max)
        });
        let peak_to_mean = peak_output_rows
            .zip(mean_output_rows)
            .and_then(|(peak, mean)| (mean > 0.).then(|| peak / mean));
        let full_scans = partitions
            .iter()
            .map(|p| p.evidence.full_scans)
            .sum::<Option<usize>>();
        let scan_row_visits_proxy = measures(|e| e.scan_row_visits_proxy);
        let scan_visits_vs_baseline = scan_row_visits_proxy
            .zip(baseline.scan_row_visits_proxy)
            .and_then(|(sum, base)| (base > 0.).then(|| sum / base))
            .filter(|n| n.is_finite());
        // Count distinct partitions touching each table, even on a self-join.
        let mut repeated_scan_tables = BTreeMap::new();
        for p in &partitions {
            let names = p
                .evidence
                .access_paths
                .iter()
                .filter(|a| a.full_scan())
                .filter_map(|a| a.table.as_ref())
                .collect::<BTreeSet<_>>();
            for name in names {
                *repeated_scan_tables.entry(name.clone()).or_default() += 1;
            }
        }
        repeated_scan_tables.retain(|_, n| *n > 1);
        if !repeated_scan_tables.is_empty() {
            risks.insert("repeated_full_scans");
        }
        Self {
            kind: if window_days.is_some() {
                "calendar"
            } else {
                "key_samples"
            },
            window_days,
            partitions,
            estimated_output_sum,
            peak_output_rows,
            mean_output_rows,
            peak_to_mean,
            full_scans,
            scan_row_visits_proxy,
            scan_visits_vs_baseline,
            repeated_scan_tables,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plan(rows: Option<f64>, operation: &str) -> Value {
        json!({
            "withheld":false,"storage_withheld":false,"warning_count":0,"roots":[1],
            "tables":[{"table":"t","estimated_rows":1000.0}],
            "stages":[
                {"id":0,"operation":"source","inputs":[],"estimated_rows":1000,"basis":"table statistics"},
                {"id":1,"operation":"filter","inputs":[0],"estimated_rows":rows,"basis":"joint",
                "predicate_estimates":[{"condition":"Field = ?","fraction":0.2,"basis":"frequency"}]}
            ],
            "native_plan":[{"operation":"Nested Loop","inputs":[
                {"operation":operation,"table":"t","index":null,"estimated_rows":rows,"inputs":[]},
                {"operation":"Index Seek","table":"other","index":"key_idx","inputs":[]}
            ]}]
        })
    }

    #[test]
    fn final_root_only() {
        let mut v = plan(Some(5.), "Seq Scan");
        v["statement_roots"] = json!([{"role":"placement","stage":0},{"role":"result","stage":1}]);
        let result = Evidence::read(v.clone(), &mut BTreeSet::new()).unwrap();
        assert_eq!(result.estimated_output_rows, Some(5.));
        assert_eq!(result.full_scans, Some(1));
        v["roots"] = json!([0]);
        assert!(Evidence::read(v, &mut BTreeSet::new()).is_err());
    }

    #[test]
    fn compares_skew_and_repeated_scan_work_for_both_engines() {
        for op in ["Seq Scan", "Clustered Index Scan", "Table Scan"] {
            let mut risks = BTreeSet::new();
            let baseline = Evidence::read(plan(Some(100.), op), &mut risks).unwrap();
            let parts = [10., 90.]
                .into_iter()
                .enumerate()
                .map(|(i, rows)| Part {
                    start_day: i,
                    end_day_exclusive: i + 1,
                    sample_index: None,
                    evidence: Evidence::read(plan(Some(rows), op), &mut risks).unwrap(),
                })
                .collect();
            let comparison = Comparison::new(Some(1), parts, &baseline, &mut risks);
            assert_eq!(comparison.peak_to_mean, Some(1.8));
            assert_eq!(comparison.peak_output_rows, Some(90.));
            assert_eq!(comparison.estimated_output_sum, Some(100.));
            assert_eq!(comparison.full_scans, Some(2));
            assert_eq!(comparison.scan_row_visits_proxy, Some(2000.));
            assert_eq!(comparison.scan_visits_vs_baseline, Some(2.));
            assert_eq!(comparison.repeated_scan_tables["t"], 2);
            let first = &comparison.partitions[0].evidence;
            assert_eq!(first.access_paths[1].index.as_deref(), Some("key_idx"));
            assert_eq!(first.filters[0].estimated_selectivity, Some(0.01));
            assert_eq!(
                first.filters[0].predicate_estimates.as_ref().unwrap()[0].fraction,
                Some(0.2)
            );
        }
    }

    #[test]
    fn restricted_unknown_and_zero_are_distinct() {
        let mut risks = BTreeSet::new();
        let mut data = plan(None, "Seq Scan");
        data["withheld"] = json!(true);
        assert!(Evidence::read(data.clone(), &mut risks).is_err());
        data["withheld"] = json!(false);
        data["storage_withheld"] = json!(true);
        let restricted = Evidence::read(data.clone(), &mut risks).unwrap();
        assert!(restricted.access_paths.is_empty());
        assert_eq!(restricted.full_scans, None);
        data["storage_withheld"] = json!(false);
        data["native_plan"] = Value::Null;
        let unknown = Evidence::read(data, &mut risks).unwrap();
        assert_eq!(unknown.estimated_output_rows, None);
        assert_eq!(unknown.scan_row_visits_proxy, None);
        let zero = Evidence::read(plan(Some(0.), "Index Seek"), &mut risks).unwrap();
        assert_eq!(zero.estimated_output_rows, Some(0.));
        let parts = vec![Part {
            start_day: 0,
            end_day_exclusive: 1,
            sample_index: None,
            evidence: unknown,
        }];
        let result = Comparison::new(Some(1), parts, &zero, &mut risks);
        assert_eq!(result.estimated_output_sum, None);
        assert_eq!(result.peak_output_rows, None);
        assert_eq!(result.scan_visits_vs_baseline, None);
    }
}
