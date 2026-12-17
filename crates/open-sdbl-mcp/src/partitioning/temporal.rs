//! Find date roles from clause syntax. Unknown expressions need manual review.
use open_sdbl::{Lexer, TokenKind, query::inspection::inspect};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Risks = BTreeSet<&'static str>;

pub(super) fn analyze(query: &str, start: &str, end: &str, risks: &mut Risks) -> Vec<Value> {
    let Ok(v) = inspect(query) else {
        risks.insert("review_temporal_dependencies");
        return vec![];
    };
    if v.statements.len() > 512 {
        risks.insert("review_temporal_dependencies");
        return vec![];
    }
    let bounds = [
        format!("&{start}").to_lowercase(),
        format!("&{end}").to_lowercase(),
    ];
    let mut details = vec![];
    let mut legs = BTreeMap::new();
    let mut unresolved = v.partial.is_some();
    let mut resolved = false;
    for (i, s) in v.statements.iter().enumerate() {
        let mut consumers = BTreeSet::new();
        for (j, other) in v.statements.iter().enumerate().skip(i + 1) {
            if other.dependencies.contains(&i) || !consumers.is_disjoint(&other.dependencies) {
                consumers.insert(j);
            }
        }
        let affected = consumers
            .iter()
            .flat_map(|&j| {
                v.statements[j]
                    .branches
                    .iter()
                    .enumerate()
                    .filter_map(move |(b, branch)| {
                        let reads = branch.clauses.iter().any(|c| {
                            matches!(c.role, "source" | "join")
                                && s.placement.as_ref().is_some_and(|t| {
                                    c.tokens
                                        .iter()
                                        .any(|x| x.to_lowercase() == t.to_lowercase())
                                })
                        });
                        reads.then_some([j, b])
                    })
            })
            .collect::<Vec<_>>();
        for (j, b) in s.branches.iter().enumerate() {
            let mut fields = BTreeMap::<String, BTreeSet<String>>::new();
            let mut source = String::new();
            let mut predicates = Vec::new();
            let mut joined = false;
            let mut sign = None;
            for c in &b.clauses {
                if c.role == "projection" {
                    sign = sign.or(c.sign);
                    continue;
                }
                if !matches!(c.role, "join" | "source" | "where") {
                    continue;
                }
                if c.role == "source" {
                    source = c
                        .tokens
                        .iter()
                        .skip(1)
                        .take_while(|t| t.as_str() != "AS")
                        .cloned()
                        .collect::<String>()
                        .to_lowercase();
                }
                if c.role == "join" {
                    joined = true;
                }
                if c.role == "where"
                    || c.role == "join" && c.tokens.iter().any(|t| t.starts_with('&'))
                {
                    // Public inspection masks literals. Compare their original tokens
                    // locally so otherwise identical filters with different cutoffs
                    // still trigger review. Only branch locations leave this scope.
                    let literals = Lexer::new(&query[c.span.start..c.span.end])
                        .flatten()
                        .filter(|t| t.kind != TokenKind::Comment)
                        .zip(&c.tokens)
                        .filter_map(|(t, masked)| (masked == "?").then_some(t.lexeme))
                        .collect::<Vec<_>>();
                    predicates.push((c.tokens.join(" ").to_lowercase(), literals));
                }
                let ts = &c.tokens;
                for (n, t) in ts.iter().enumerate() {
                    if !matches!(t.as_str(), "BETWEEN" | "=" | ">=" | "<=" | ">" | "<") || n == 0 {
                        continue;
                    }
                    let field = if n >= 3 && ts[n - 2] == "." {
                        ts[n - 3..n].join("")
                    } else {
                        ts[n - 1].clone()
                    };
                    for delta in if t == "BETWEEN" {
                        &[1, 3][..]
                    } else {
                        &[1][..]
                    } {
                        if let Some(p) = ts.get(n + delta).filter(|p| p.starts_with('&')) {
                            fields
                                .entry(field.clone())
                                .or_default()
                                .insert(p.to_lowercase());
                        }
                    }
                }
            }
            if joined && let Some(sgn) = sign {
                let key = (
                    b.clauses
                        .iter()
                        .filter(|c| c.sign.is_some())
                        .map(|c| &c.fields)
                        .collect::<Vec<_>>(),
                    source,
                );
                if let Some((other, prior, location)) = legs.get(&key) {
                    if *other != sgn && *prior != predicates {
                        risks.insert("asymmetric_transfer_filters");
                        details.push(json!({"risk":"asymmetric_transfer_filters","branches":[location,[i,j]],"review":["join","where"]}));
                    }
                } else {
                    legs.insert(key, (sgn, predicates, [i, j]));
                }
            }
            let mut moving = vec![];
            let mut fixed = vec![];
            for (field, params) in fields {
                let count = bounds.iter().filter(|p| params.contains(*p)).count();
                if count == 2 {
                    moving.push(field)
                } else if count == 1 {
                    unresolved = true
                } else if params.len() >= 2 {
                    fixed.push(field)
                }
            }
            if moving.len() > 1 && joined {
                risks.insert("cross_window_match_loss");
            }
            if !moving.is_empty() && joined {
                resolved = true;
                details.push(json!({"statement":i,"branch":j,"moving_fields":moving,"fixed_fields":fixed,"consumers":affected,"dependent_statements":consumers}));
            }
        }
    }
    if risks.contains("shared_window_parameters")
        && risks.contains("check_join_multiplicity")
        && (unresolved || !resolved)
    {
        risks.insert("review_temporal_dependencies");
    }
    details
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_shared_movement_from_joined_event() {
        let q = include_str!("../../tests/transfer.sdbl");
        let run = |s: &str| {
            let mut risks = Risks::new();
            let d = analyze(s, "WindowStart", "WindowEnd", &mut risks);
            (risks, d)
        };
        let (r, d) = run(q);
        assert!(!r.contains("cross_window_match_loss"));
        assert_eq!(d[0]["moving_fields"], json!(["M.MovementDate"]));
        assert_eq!(d[0]["fixed_fields"], json!(["D.EventDate"]));
        assert!(
            run(&q.replacen("&MonthStart", "&Other", 1))
                .0
                .contains("asymmetric_transfer_filters")
        );
        let literal_filters = q.replace(
            "WHERE M.MovementDate",
            "WHERE M.Cost > 123456 AND M.MovementDate",
        );
        assert!(
            !run(&literal_filters)
                .0
                .contains("asymmetric_transfer_filters")
        );
        let (r, d) = run(&literal_filters.replacen("123456", "654321", 1));
        assert!(r.contains("asymmetric_transfer_filters"));
        let exposed = json!(d).to_string();
        assert!(!exposed.contains("123456") && !exposed.contains("654321"));
        let q = "SELECT M.Qty AS Q INTO Temp FROM Movements M JOIN Deliveries D ON M.Doc=D.Doc AND D.EventDate BETWEEN &WindowStart AND &WindowEnd WHERE M.MovementDate BETWEEN &WindowStart AND &WindowEnd; SELECT Q FROM Temp UNION ALL SELECT -Q FROM Temp";
        let (r, d) = run(q);
        assert!(r.contains("cross_window_match_loss"));
        assert_eq!(d[0]["consumers"], json!([[1, 0], [1, 1]]));
    }
}
