//! Compare bounded sets of estimates from an authenticated gateway.
mod evidence;
mod request;
mod temporal;

pub(super) use request::Partitioning;

use crate::{Answer, App, Failure};
use evidence::{Comparison, Evidence, Part};
use open_sdbl_pgwire_client::{GatewayClient, request::Explain};
use serde_json::json;
use std::collections::BTreeSet;

struct Planner {
    gateway: GatewayClient,
    risks: BTreeSet<&'static str>,
    plans: usize,
    bytes: usize,
}

impl Planner {
    async fn estimate(&mut self, request: Explain) -> Result<Evidence, Failure> {
        let response = self.gateway.explain_query(request).await?;
        let evidence = Evidence::read(response, &mut self.risks)?;
        self.plans += 1;
        // Bound memory use throughout the comparison, before the final HTTP/MCP limit.
        self.bytes += serde_json::to_vec(&evidence)
            .map_err(|_| Failure::new("invalid_gateway_plan"))?
            .len();
        if self.bytes > 512 * 1024 {
            return Err(Failure::new("response_too_large"));
        }
        Ok(evidence)
    }
}

impl App {
    pub async fn analyze_partitioning(&self, mut args: Partitioning) -> Answer {
        self.queries.resolve(&mut args.query)?;
        let mut schedule = args.schedule()?;
        let mut planner = Planner {
            gateway: self.gateway.connect().await?,
            risks: std::mem::take(&mut schedule.risks),
            plans: 0,
            bytes: 0,
        };
        let days = schedule.days();
        let baseline = planner.estimate(schedule.explain(0, days, None)).await?;
        let mut strategies = Vec::new();
        for &width in schedule.widths() {
            let mut parts = Vec::new();
            for start in (0..days).step_by(width) {
                let end = (start + width).min(days);
                parts.push(Part {
                    start_day: start,
                    end_day_exclusive: end,
                    sample_index: None,
                    evidence: planner.estimate(schedule.explain(start, end, None)).await?,
                });
            }
            strategies.push(Comparison::new(
                Some(width),
                parts,
                &baseline,
                &mut planner.risks,
            ));
        }
        if schedule.probes() > 0 {
            let mut parts = Vec::new();
            for index in 0..schedule.probes() {
                parts.push(Part {
                    start_day: 0,
                    end_day_exclusive: days,
                    sample_index: Some(index),
                    evidence: planner
                        .estimate(schedule.explain(0, days, Some(index)))
                        .await?,
                });
            }
            strategies.push(Comparison::new(None, parts, &baseline, &mut planner.risks));
        }
        let mut checks = vec![
            "Compare totals by business key across boundaries. Plans do not establish row equivalence.",
        ];
        if planner.risks.contains("cross_window_match_loss") {
            checks.push("Keep the related event's business period fixed. Vary only the driving movement dates and verify matches across windows.");
        }
        if planner.risks.contains("asymmetric_transfer_filters")
            || planner.risks.contains("review_temporal_dependencies")
        {
            checks.push(
                "Review movement and event predicates in both signed branches before splitting.",
            );
        }
        if planner.risks.contains("key_coverage_unverified") {
            checks.push("Verify that sampled keys are disjoint and exhaustive before treating their sum as a whole-period estimate.");
        }
        if planner.risks.contains("repeated_full_scans") {
            checks.push("Compare repeated full scans with the baseline before trading throughput for smaller batches.");
        }
        Ok(json!({
            "days":days,"plan_count":planner.plans,"baseline":baseline,"strategies":strategies,
            "temporal":schedule.temporal,"risks":planner.risks,"checks":checks,"equivalence":"unverified",
            "scan_basis":"One table population per planned full rowstore scan. Excludes loops and index-only work. Not measured I/O."
        }))
    }
}

pub(super) fn predicate_schema() -> serde_json::Value {
    json!({"type":["array","null"],
        "description":"Marginal estimates for isolated conditions. Do not multiply them or attribute the joint estimate to a single condition.",
        "items":{"type":"object","properties":{
            "condition":{"type":"string"},
            "fraction":{"type":["number","null"],"minimum":0,"maximum":1},
            "basis":{"type":"string"}
        }}
    })
}

pub(super) fn response_schema() -> serde_json::Value {
    let count = json!({"type":"integer","minimum":0});
    let estimate = json!({"type":["number","null"],"minimum":0});
    let name = json!({"type":["string","null"]});
    let filters = json!({"type":"array","items":{"type":"object","properties":{
        "stage":count,"estimated_input_rows":estimate,"estimated_rows":estimate,
        "estimated_selectivity":{"type":["number","null"],"minimum":0,"maximum":1,
            "description":"Joint surviving fraction of the immediate input."},
        "basis":{"type":"string"},"predicate_estimates":predicate_schema()
    }}});
    let paths = json!({"type":"array","items":{"type":"object","properties":{
        "operation":{"type":"string"},"table":name,"index":name,"access":name,
        "estimated_rows":estimate
    }}});
    let strings = json!({"type":"array","items":{"type":"string"}});
    let mut evidence = json!({"type":"object","properties":{
        "estimated_output_rows":estimate, "output_basis":{"type":"string"},
        "filters":filters,"access_paths":paths,"storage_withheld":{"type":"boolean"},
        "warning_count":count,"full_scans":{"type":["integer","null"],"minimum":0},
        "scan_row_visits_proxy":estimate
    }});
    let baseline = evidence.clone();
    for field in ["start_day", "end_day_exclusive", "sample_index"] {
        evidence["properties"][field] = count.clone();
    }
    json!({"type":"object","properties":{
        "days":count,"plan_count":count,"temporal":{"type":"array","items":{"type":"object"}},"risks":strings,"checks":strings,
        "equivalence":{"enum":["unverified"]},"scan_basis":{"type":"string"},
        "baseline":baseline,"strategies":{"type":"array","items":{"type":"object","properties":{
            "kind":{"enum":["calendar","key_samples"]},
            "window_days":{"type":["integer","null"]},
            "partitions":{"type":"array","items":evidence},
            "estimated_output_sum":estimate, "peak_output_rows":estimate,
            "mean_output_rows":estimate,"peak_to_mean":estimate,
            "full_scans":{"type":["integer","null"],"minimum":0},
            "scan_row_visits_proxy":estimate,"scan_visits_vs_baseline":estimate,
            "repeated_scan_tables":{"type":"object","additionalProperties":count}
        }}}
    }})
}
