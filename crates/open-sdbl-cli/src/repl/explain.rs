//! One-shot explain command and terminal output.
use crate::error::CliError;
use crate::output::escape_field;
use crate::terminal::Surface;
use labels::{access_lines, finding_lines, physical_line, rows, stage_label};
#[cfg(test)]
use labels::{basis_label, finding_line};
use open_sdbl::query::{CompiledQuery, analysis::*};
use open_sdbl_db::{DatabaseDialect, DatabaseSession};
use open_sdbl_plan::labels;
use open_sdbl_plan::{
    Analysis, Catalog, analyze,
    physical::{self, Operator},
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Logical,
    Native,
    NativeWithSql,
}

/// Parse the one-shot explain command at an empty console prompt.
pub(super) fn command(line: &str) -> Option<Result<Mode, ()>> {
    let mut words = line.split_whitespace();
    if words.next() != Some("\\explain") {
        return None;
    }
    Some(match (words.next(), words.next(), words.next()) {
        (None, None, None) => Ok(Mode::Logical),
        (Some("--db-plan"), None, None) => Ok(Mode::Native),
        (Some("--db-plan"), Some("--sql"), None) => Ok(Mode::NativeWithSql),
        _ => Err(()),
    })
}
/// Print each logical stage and the findings attached to it.
fn render(
    graph: &QueryStages,
    analysis: &Analysis,
    details: &BTreeMap<usize, Vec<String>>,
    out: &mut impl Write,
) -> io::Result<()> {
    let palette = Surface::stdout().palette;
    let mut seen = BTreeSet::new();
    for (name, root) in graph.roots.iter().chain(&graph.nested) {
        writeln!(out, "{}", palette.bold(&escape_field(name)))?;
        let mut stack = vec![(*root, String::new(), true)];
        while let Some((id, pad, last)) = stack.pop() {
            let edge = if last { "└─" } else { "├─" };
            if !seen.insert(id) {
                writeln!(out, "{pad}{edge} see stage #{}", id + 1)?;
                continue;
            }
            let stage = &graph.stages[id];
            let e = &analysis.estimates[id];
            writeln!(
                out,
                "{pad}{edge} #{} {}  {} ({})",
                id + 1,
                escape_field(&stage_label(&stage.operation)),
                rows(e.rows),
                labels::stage_basis_label(&stage.operation, e.basis)
            )?;
            if let Some(lines) = analysis.filter_details.get(&id) {
                for line in lines {
                    writeln!(out, "{pad}   {}", escape_field(line))?;
                }
            }
            if let StageOperation::Source(source) = &stage.operation {
                let fields: BTreeSet<_> = source.labels.iter().map(|(_, f)| f.as_str()).collect();
                if !fields.is_empty() {
                    let names = fields.into_iter().collect::<Vec<_>>().join(", ");
                    writeln!(out, "{pad}   Fields (1C): {}", escape_field(&names))?;
                }
                if source.restricted {
                    writeln!(out, "{pad}   Session data-separation filter")?;
                }
            }
            // Render base statistics and logical findings before optional provider details.
            if let Some(n) = e.base_rows_before_filter {
                writeln!(
                    out,
                    "{pad}   {}",
                    palette.label(&format!("Base table before session filter: ~{n} rows"))
                )?;
            }
            for note in analysis
                .findings
                .get(&id)
                .into_iter()
                .flatten()
                .flat_map(finding_lines)
                .chain(details.get(&id).into_iter().flatten().cloned())
            {
                writeln!(out, "{pad}   {}", palette.label(&escape_field(&note)))?;
            }
            let mut child_pad = pad;
            if child_pad.len() < 256 {
                child_pad.push_str(if last { "   " } else { "│  " });
            }
            stack.extend(
                stage
                    .inputs
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, id)| (*id, child_pad.clone(), i + 1 == stage.inputs.len())),
            );
        }
    }
    Ok(())
}
/// Print the ordered provider tree for a single statement.
fn print_ops(
    ops: &[Operator],
    catalog: &Catalog,
    indent: &str,
    out: &mut impl Write,
) -> io::Result<()> {
    for (i, op) in ops.iter().enumerate() {
        let last = i + 1 == ops.len();
        let edge = if last { "└─" } else { "├─" };
        writeln!(
            out,
            "{indent}{edge} {}",
            escape_field(&physical_line(op, catalog))
        )?;
        let next = if last { "   " } else { "│  " };
        print_ops(&op.inputs, catalog, &format!("{indent}{next}"), out)?;
    }
    Ok(())
}
/// Only the explicit local option may print the generated statement text.
fn print_sql(mode: Mode, label: &str, sql: &str, output: &mut impl Write) -> io::Result<()> {
    if mode == Mode::NativeWithSql {
        writeln!(output, "{label} SQL: {}", escape_field(sql))?;
    }
    Ok(())
}

/// Acquire optional evidence, analyze the batch, and render its results.
pub(super) async fn display(
    session: &mut DatabaseSession,
    compiled: Option<&CompiledQuery>,
    graph: &QueryStages,
    mode: Mode,
    output: &mut impl Write,
) -> Result<(), CliError> {
    // Maintenance precedes both analysis and SHOWPLAN. No-SQL batches remain read-only.
    let (catalog, notices, warnings) = if compiled.is_some() {
        session.collect_plan_statistics(graph).await
    } else {
        let (catalog, warnings) = session.plan_statistics(graph).await;
        (catalog, Vec::new(), warnings)
    };
    let analysis = analyze(graph, &catalog);
    #[cfg(test)]
    live::observe_analysis(&analysis);
    let mut details = BTreeMap::<usize, Vec<String>>::new();
    let mut documents = Vec::new();
    if let Some(query) = compiled {
        let statements = std::iter::once(("Main", query.sql.as_str())).chain(
            query
                .nested
                .iter()
                .map(|n| (n.label.as_str(), n.sql.as_str())),
        );
        for (i, (label, sql)) in statements.enumerate() {
            if mode == Mode::Logical {
                if i > 0 && graph.nested.get(i - 1).is_none() {
                    documents.push((label, sql, Ok(vec![])));
                }
                continue;
            }
            let result = if session.is_dead() {
                Err("session unavailable".to_owned())
            } else {
                #[cfg(test)]
                live::observe_request(i, sql);
                session
                    .estimated_plan(sql)
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|doc| {
                        #[cfg(test)]
                        live::observe_document(i, &doc);
                        match session.dialect() {
                            DatabaseDialect::Postgres => physical::postgres(&doc),
                            DatabaseDialect::MsSql { .. } => physical::mssql(&doc),
                        }
                    })
            };
            // Attach optional database evidence while the original document is available.
            if let Ok(ops) = &result {
                let logical_root = if i == 0 {
                    graph.roots.last()
                } else {
                    graph.nested.get(i - 1)
                };
                if let Some((_, root)) = logical_root
                    && !ops.is_empty()
                {
                    let unrestricted = query.forbidden_row_column.is_none();
                    let matched = physical::refine(graph, *root, ops, unrestricted);
                    if unrestricted && session.dialect() == DatabaseDialect::Postgres {
                        for (id, line) in
                            physical::postgres_comparisons(graph, &analysis, ops, &matched)
                        {
                            details.entry(id).or_default().push(line);
                        }
                    }
                    for (id, evidence) in matched {
                        let lines = details.entry(id).or_default();
                        if evidence.output_rows.is_some() {
                            #[cfg(test)]
                            live::observe_attachment(i, id, evidence.output_rows);
                            lines.push(format!("Optimizer output: {}", rows(evidence.output_rows)));
                        }
                        // Render mappings immediately after their owning storage access.
                        for access in evidence.accesses {
                            lines.extend(access_lines(access, &catalog));
                        }
                    }
                }
            }
            documents.push((label, sql, result));
        }
    }
    let print = || -> io::Result<()> {
        render(graph, &analysis, &details, output)?;
        for notice in notices {
            writeln!(output, "Statistics maintenance: {}", escape_field(&notice))?;
        }
        for w in warnings {
            writeln!(output, "Statistics unavailable: {}", escape_field(&w))?;
        }
        if compiled.is_none() {
            writeln!(output, "No SQL to plan.")?;
        }
        for (label, sql, result) in documents {
            let label = escape_field(label);
            print_sql(mode, &label, sql, output)?;
            match result {
                Ok(ops) if !ops.is_empty() => {
                    writeln!(output, "{label} — database plan")?;
                    print_ops(&ops, &catalog, "", output)?;
                }
                Ok(_) => writeln!(output, "Nested result: {label} (rows unknown)")?,
                Err(e) => writeln!(
                    output,
                    "{label} — database plan unavailable: {}",
                    escape_field(&e)
                )?,
            }
        }
        if compiled.is_some_and(|q| !q.deferred_presentations.is_empty()) {
            writeln!(output, "Deferred presentation lookups: runtime only")?;
        }
        Ok(())
    };
    print().map_err(CliError::standard_output)
}

#[cfg(test)]
#[path = "../tests/repl_explain.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/plan_corpus.rs"]
mod plan_corpus;

#[cfg(test)]
#[path = "../tests/plan_live.rs"]
mod live;
