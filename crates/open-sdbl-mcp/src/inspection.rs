use super::{Answer, App, Failure};
use open_sdbl::{Span, query::inspection::inspect};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Inspect {
    /// Complete inline SDBL or DCS template up to 65536 UTF-8 bytes, or a prepared query_id.
    query: String,
    /// Names without ampersands. Do not send parameter values.
    #[serde(default)]
    #[schemars(length(max = 128))]
    parameter_names: Vec<String>,
}

fn position(s: Span) -> Value {
    json!({"start":s.start,"end":s.end,"line":s.line,"column":s.column})
}
impl App {
    pub async fn inspect_query(&self, mut args: Inspect) -> Answer {
        self.queries.resolve(&mut args.query)?;
        let mut seen = BTreeSet::new();
        if args.parameter_names.len() > 128
            || args.parameter_names.iter().any(|n| {
                n.is_empty()
                    || n.len() > 256
                    || !n.chars().all(|c| c == '_' || c.is_alphanumeric())
                    || !seen.insert(n.to_lowercase())
            })
        {
            return Err(Failure::new("invalid_parameter"));
        }
        let v = inspect(&args.query)
            .map_err(|e| Failure(json!({"error":e.code,"line":e.line,"column":e.column})))?;
        let (missing, unused) = v.binding_gaps(&args.parameter_names);
        // Avoid allocating a JSON tree that cannot fit the response budget.
        // Each occurrence, region and clause needs at least a span object.
        let spans = v
            .parameters
            .iter()
            .map(|p| p.occurrences.len())
            .sum::<usize>()
            + v.conditional.len()
            + v.statements.len()
            + v.statements
                .iter()
                .flat_map(|s| &s.branches)
                .map(|b| 1 + b.clauses.len())
                .sum::<usize>();
        if spans > 512 * 1024 / 32 {
            return Err(Failure::new("response_too_large"));
        }
        let mut statements = vec![];
        for (i, st) in v.statements.iter().enumerate() {
            let mut branches = vec![];
            for (j, b) in st.branches.iter().enumerate() {
                let clauses=b.clauses.iter().map(|c|json!({
                    "role":c.role,"span":position(c.span),"tokens":c.tokens,"fields":c.fields,
                    "aggregate":c.aggregate,"sign":c.sign
                })).collect::<Vec<_>>();
                branches.push(json!({"id":j,"scope":b.scope,"parent":b.parent,"union_all":b.union_all,"span":position(b.span),"clauses":clauses}));
            }
            statements.push(json!({"id":i,"placement":st.placement,"dependencies":st.dependencies,"span":position(st.span),"branches":branches}));
        }
        let parameters=v.parameters.iter().map(|p|{
            let occurrences=p.occurrences.iter().map(|(s,m)|json!({"span":position(*s),"context":if *m{"membership"}else{"scalar"}})).collect::<Vec<_>>();
            json!({"name":p.name,"occurrences":occurrences})
        }).collect::<Vec<_>>();
        let conditional = v.conditional.into_iter().map(position).collect::<Vec<_>>();
        Ok(
            json!({"complete":v.partial.is_none()&&conditional.is_empty(),"diagnostic":v.partial.map(|(line,column)|json!({"line":line,"column":column})),
            "conditional":conditional,"parameters":parameters,"missing":missing,"unused":unused,"statements":statements}),
        )
    }
}
