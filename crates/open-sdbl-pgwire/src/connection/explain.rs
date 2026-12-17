//! Estimated plans for the simple and extended query protocols.
use super::*;
mod structured;
use open_sdbl::query::analysis::StageSource;
use open_sdbl::query::analysis::{QueryStages, StageOperation};
use open_sdbl_plan::{analyze, labels, physical};
use std::collections::BTreeMap;

/// Independent, opt-in operations for one estimated batch.
#[derive(Clone, Copy, Default)]
pub(super) struct Mode {
    json: bool,
    native: bool,
    collect: bool,
    sql: bool,
}

/// Recognize a complete command token and retain diagnostic positions in the batch.
pub(super) fn prefix(text: &str) -> Result<Option<(Mode, String)>, ErrorFields> {
    let mut tokens = Lexer::new(text)
        .map_while(Result::ok)
        .filter(|t| t.kind != TokenKind::Comment);
    let Some(first) = tokens
        .next()
        .filter(|t| t.lexeme.eq_ignore_ascii_case("EXPLAIN"))
    else {
        return Ok(None);
    };
    let unsupported = || {
        ErrorFields::error(
            "0A000",
            "EXPLAIN supports DB_PLAN, COLLECT_STATS, SQL and FORMAT JSON",
        )
    };
    let invalid = || ErrorFields::error("42601", "invalid or duplicate EXPLAIN option");
    let missing = || ErrorFields::error("42601", "EXPLAIN requires an SDBL query");
    let mut mode = Mode::default();
    let next = tokens.next().ok_or_else(missing)?;
    let start = if next.lexeme == "(" {
        loop {
            let option = tokens.next().ok_or_else(invalid)?.lexeme;
            let flag = if option.eq_ignore_ascii_case("DB_PLAN") {
                &mut mode.native
            } else if option.eq_ignore_ascii_case("COLLECT_STATS") {
                &mut mode.collect
            } else if option.eq_ignore_ascii_case("SQL") {
                &mut mode.sql
            } else if option.eq_ignore_ascii_case("FORMAT")
                && tokens
                    .next()
                    .is_some_and(|t| t.lexeme.eq_ignore_ascii_case("JSON"))
            {
                &mut mode.json
            } else if matches!(option, ")" | ",") {
                return Err(invalid());
            } else {
                return Err(unsupported());
            };
            if *flag {
                return Err(invalid());
            }
            *flag = true;
            match tokens.next().ok_or_else(invalid)?.lexeme {
                ")" => break,
                "," => continue,
                _ => return Err(invalid()),
            }
        }
        tokens.next().ok_or_else(missing)?
    } else {
        next
    };
    if mode.json && (mode.sql || mode.collect) {
        return Err(unsupported());
    }
    if start.lexeme.eq_ignore_ascii_case("ANALYZE")
        || start.lexeme.eq_ignore_ascii_case("ANALYSE")
        || start.lexeme == "-"
    {
        return Err(unsupported());
    }
    // Keep the original line and character offsets, including comments between tokens.
    let mut body = text.to_owned();
    let padding: String = text[first.span.start..start.span.start]
        .chars()
        .map(|c| if c == '\n' { c } else { ' ' })
        .collect();
    body.replace_range(first.span.start..start.span.start, &padding);
    Ok(Some((mode, body)))
}

/// A bound graph contains no session or mutable temporary-table manager.
struct Request {
    query: Option<CompiledQuery>,
    graph: QueryStages,
    statement_roots: Option<Vec<open_sdbl::query::analysis::StatementRoot>>,
    mode: Mode,
    scoped: bool,
    hide_storage: bool,
}

/// A suspended portal retains encoded lines and never requests a second estimate.
pub(super) struct PlanPortal {
    pub(super) fields: Vec<FieldDescription>,
    state: std::sync::Weak<GatewayState>,
    request: Option<Request>,
    rows: VecDeque<Vec<u8>>,
}

/// Bound the total response even when the client requests all rows at once.
#[derive(Default)]
struct Lines {
    bytes: usize,
    rows: VecDeque<Vec<u8>>,
}

type StorageField<'a> = (Option<&'a str>, &'a str);
type LogicalField<'a> = (&'a str, &'a str);

/// Resolve only names from this statement's logical sources. Native text can
/// contain bound values even inside an apparently simple grouping expression.
#[derive(Default)]
struct PlanNames<'a> {
    scans: BTreeMap<*const physical::Operator, (usize, &'a StageSource)>,
    columns: BTreeMap<StorageField<'a>, Option<LogicalField<'a>>>,
}

impl<'a> PlanNames<'a> {
    fn new(graph: &'a QueryStages, matched: BTreeMap<usize, physical::Refinement<'a>>) -> Self {
        let mut names = Self::default();
        for (stage, evidence) in matched {
            let StageOperation::Source(source) = &graph.stages[stage].operation else {
                continue;
            };
            for access in evidence.accesses {
                let op = access.operator;
                names.scans.insert(std::ptr::from_ref(op), (stage, source));
                let alias = op.alias.as_deref().or(op.table.as_deref());
                for (column, field) in &source.labels {
                    let mapped = (source.alias.as_str(), field.as_str());
                    for qualifier in [alias, None] {
                        let entry = names
                            .columns
                            .entry((qualifier, column))
                            .or_insert(Some(mapped));
                        if *entry != Some(mapped) {
                            *entry = None;
                        }
                    }
                }
            }
        }
        names
    }

    fn field(&self, column: &physical::ColumnRef, op: &physical::Operator) -> Option<String> {
        let qualifier = column
            .qualifier
            .as_deref()
            .or(op.alias.as_deref())
            .or(op.table.as_deref());
        let (alias, field) = self
            .columns
            .get(&(qualifier, column.column.as_str()))?
            .as_ref()?;
        Some(format!("{alias}.{field}"))
    }
}

impl Lines {
    /// Keep a single display line per text field in either wire format.
    fn push(&mut self, line: &str) -> Result<(), ErrorFields> {
        self.bytes = self.bytes.saturating_add(line.len() + 11);
        if self.bytes > 8 * 1024 * 1024 {
            return Err(ErrorFields::error("54000", "EXPLAIN output exceeds 8 MiB"));
        }
        self.rows.push_back(nullable_text_row(Some(
            &line.replace(char::is_control, " "),
        )));
        Ok(())
    }

    /// Show graph edges by stage number and suppress predicate values.
    fn logical(
        &mut self,
        request: &Request,
        catalog: &open_sdbl_plan::Catalog,
    ) -> Result<open_sdbl_plan::Analysis, ErrorFields> {
        let graph = &request.graph;
        let analysis = analyze(graph, catalog);
        for (name, id) in graph.roots.iter().chain(&graph.nested) {
            self.push(&format!("{name} -> #{}", id + 1))?;
        }
        for (id, stage) in graph.stages.iter().enumerate() {
            let label = match &stage.operation {
                StageOperation::Filter(_) => "Filter".into(),
                StageOperation::SeparationFilter(_) => "Session data-separation filter".into(),
                StageOperation::Join(kind, _) => format!("{kind} join"),
                StageOperation::Source(source) => {
                    // Omit virtual table arguments, which can include predicate literals.
                    let name = source
                        .name
                        .split_once('(')
                        .map_or(source.name.as_str(), |(name, _)| name);
                    format!("Source {name} AS {}", source.alias)
                }
                other => labels::stage_label(other),
            };
            let inputs = stage
                .inputs
                .iter()
                .map(|i| format!(" #{}", i + 1))
                .collect::<String>();
            let estimate = &analysis.estimates[id];
            self.push(&format!(
                "#{} {label}{inputs}  {} ({})",
                id + 1,
                labels::rows(estimate.rows),
                labels::stage_basis_label(&stage.operation, estimate.basis)
            ))?;
            if !request.scoped
                && let Some(details) = analysis.filter_details.get(&id)
            {
                for line in details {
                    self.push(line)?;
                }
            }
            if !request.scoped
                && let Some(findings) = analysis.findings.get(&id)
            {
                for line in findings.iter().flat_map(labels::finding_lines) {
                    self.push(&line)?;
                }
            }
        }
        if graph.stages.is_empty() {
            self.push("No database read")?;
        }
        Ok(analysis)
    }

    /// Keep the main and nested reads in the same order as native plans.
    fn generated_sql(&mut self, query: &CompiledQuery) -> Result<(), ErrorFields> {
        for (i, sql) in reads(query).enumerate() {
            self.push(&format!("SQL #{}", i + 1))?;
            for line in sql.lines() {
                self.push(line)?;
            }
        }
        Ok(())
    }

    /// Traverse in provider order without returning expressions or plan documents.
    fn operators(
        &mut self,
        ops: &[physical::Operator],
        catalog: &open_sdbl_plan::Catalog,
        names: &PlanNames<'_>,
        snapshot: &MetadataSnapshot,
    ) -> Result<(), ErrorFields> {
        let mut stack: Vec<_> = ops.iter().rev().map(|op| (op, 0usize)).collect();
        while let Some((op, depth)) = stack.pop() {
            self.push(&format!(
                "{}{}",
                "  ".repeat(depth.min(64)),
                labels::physical_header(op, catalog)
            ))?;
            if let Some(pg) = &op.postgres {
                let indent = "  ".repeat((depth + 1).min(64));
                if let Some((id, source)) = names.scans.get(&std::ptr::from_ref(op)) {
                    let name = source.name.split('(').next().unwrap_or_default();
                    self.push(&format!(
                        "{indent}1C #{} {name} AS {}",
                        id + 1,
                        source.alias
                    ))?;
                } else if op.schema.as_deref() == Some("public")
                    && let Some(table) = &op.table
                    && let Ok(id) = snapshot.object_id_by_physical_table(table)
                    && let Some(object) = snapshot.object_by_id(id)
                    && let Some(name) = open_sdbl::query::object_query_name(snapshot, object)
                {
                    // A dereference can add a physical table without a source stage.
                    self.push(&format!("{indent}1C {name}"))?;
                }
                for predicate in &op.predicates {
                    let fields = predicate
                        .columns
                        .iter()
                        .filter_map(|c| names.field(c, op))
                        .collect::<Vec<_>>();
                    let fields = if fields.is_empty() {
                        "expression".to_owned()
                    } else {
                        fields.join(", ")
                    };
                    self.push(&format!("{indent}{} (fields): {fields}", predicate.role))?;
                }
                if !pg.group_keys.is_empty() {
                    let fields = (0..pg.group_keys.len())
                        .map(|i| {
                            pg.group_column(i)
                                .and_then(|c| names.field(&c, op))
                                .unwrap_or_else(|| "expression".into())
                        })
                        .collect::<Vec<_>>();
                    self.push(&format!("{indent}Group Key: {}", fields.join(", ")))?;
                }
            }
            stack.extend(op.inputs.iter().rev().map(|child| (child, depth + 1)));
        }
        Ok(())
    }
}

fn reads(query: &CompiledQuery) -> impl Iterator<Item = &str> {
    std::iter::once(query.sql.as_str()).chain(query.nested.iter().map(|n| n.sql.as_str()))
}

async fn estimated_operators(
    db: &mut impl EngineSession,
    dialect: DatabaseDialect,
    sql: &str,
) -> Option<Vec<physical::Operator>> {
    if db.is_dead() {
        return None;
    }
    let document = db.estimated_plan(sql).await.ok()?;
    match dialect {
        DatabaseDialect::Postgres => physical::postgres(&document).ok(),
        DatabaseDialect::MsSql { .. } => physical::mssql(&document).ok(),
    }
}

/// Collect missing evidence only after authorization, before requesting native plans.
async fn acquire(
    db: &mut impl EngineSession,
    state: &GatewayState,
    request: &Request,
    query: &CompiledQuery,
) -> Result<Lines, ErrorFields> {
    let dialect = state.dialect();
    let (catalog, actions, warnings) = db
        .plan_statistics(&request.graph, request.mode.collect)
        .await;
    let mut lines = Lines::default();
    let analysis = lines.logical(request, &catalog)?;
    if request.mode.collect {
        lines.push(&format!(
            "Statistics maintenance: {} commands completed",
            actions
        ))?;
    }
    if warnings {
        lines.push("Some statistics unavailable")?;
    }
    if request.mode.sql {
        lines.generated_sql(query)?;
    }
    if request.mode.native {
        for (i, sql) in reads(query).enumerate() {
            lines.push(&format!("Database plan #{}", i + 1))?;
            let ops = estimated_operators(db, dialect, sql).await;
            match ops {
                Some(ops) if !ops.is_empty() => {
                    let graph = &request.graph;
                    let root = if i == 0 {
                        graph.roots.last()
                    } else {
                        graph.nested.get(i - 1)
                    };
                    let names = if let Some((_, root)) =
                        root.filter(|_| dialect == DatabaseDialect::Postgres)
                    {
                        let matched = physical::refine(graph, *root, &ops, false);
                        if !request.scoped {
                            for line in
                                physical::postgres_comparisons(graph, &analysis, &ops, &matched)
                                    .values()
                            {
                                lines.push(line)?;
                            }
                        }
                        PlanNames::new(graph, matched)
                    } else {
                        PlanNames::default()
                    };
                    lines.operators(&ops, &catalog, &names, state.snapshot())?;
                }
                _ => lines.push("Database plan unavailable")?,
            }
        }
    }
    Ok(lines)
}

impl<E: Engine, S: AsyncRead + AsyncWrite + Unpin + Send + 'static> Client<E, S> {
    /// Bind with ordinary authorization while leaving temporary definitions untouched.
    fn explain_batch(
        &mut self,
        mode: Mode,
        text: &str,
        values: &[QueryParameter],
    ) -> Result<Request, ErrorFields> {
        let state = Arc::clone(&self.state);
        let manager = self.temp.clone();
        let (prepared, decisions, plans) = self.authorized(&state, text, &manager)?;
        let options = CompileOptions::new()
            .presentations(&plans)
            .parameters(values)
            .session(&self.parameters)
            .decisions(&decisions);
        let (query, graph) = match prepared {
            AnyPrepared::Postgres(q) => q.explain_batch(state.snapshot(), &options, &manager),
            AnyPrepared::MsSql(q) => q.explain_batch(state.snapshot(), &options, &manager),
        }
        .map_err(|d| diagnostic_error(text, &d))?;
        // Never expose whole-table counts or provider filters across access boundaries.
        let scoped = decisions
            .iter()
            .any(|d| !matches!(d, AccessDecision::Unrestricted(_)))
            || graph.stages.iter().any(|s| match &s.operation {
                StageOperation::Source(src) => {
                    src.restricted
                        || src
                            .extension_branches
                            .iter()
                            .any(|b| !b.equalities.is_empty())
                }
                StageOperation::SeparationFilter(_) => true,
                _ => false,
            });
        // An index can mention fields the SELECT itself does not use.
        // Only expose structured storage details for fully visible sources.
        let hide_storage = scoped
            || (mode.json && !self.shared.unrestricted_access && {
                let catalog = self.catalog();
                decisions.iter().any(|decision| {
                    let AccessDecision::Unrestricted(target) = decision else {
                        return true;
                    };
                    !catalog.candidates.iter().any(|candidate| {
                        !candidate.view
                            && catalog.access.get(&candidate.oid).is_some_and(|access| {
                                access.request.targets.as_slice() == std::slice::from_ref(target)
                                    && access.columns.len() == candidate.columns.len()
                            })
                    })
                })
            });
        let statement_roots = mode.json.then(|| graph.report_roots(text)).flatten();
        Ok(Request {
            statement_roots,
            query,
            graph,
            mode,
            scoped,
            hide_storage,
        })
    }

    /// Skip the session entirely for local and row-scoped batches.
    async fn explain_rows(&mut self, request: Request) -> Result<Lines, ErrorFields> {
        if request.mode.json {
            if request.statement_roots.is_none() || request.query.is_none() {
                return Err(ErrorFields::error("0A000", "single_report_required"));
            }
            let mut lines = Lines::default();
            lines.push(&self.json_plan(&request).await?.to_string())?;
            return Ok(lines);
        }
        let Some(query) = request.query.as_ref().filter(|_| !request.scoped) else {
            let mut lines = Lines::default();
            lines.logical(&request, &Default::default())?;
            if request.scoped {
                lines.push("Statistics and database plan withheld for restricted inputs")?;
                if request.mode.sql {
                    lines.push("SQL withheld for restricted inputs")?;
                }
            } else if request.mode.sql || request.mode.collect {
                lines.push("No SQL to plan")?;
            }
            return Ok(lines);
        };
        // Maintenance uses the gateway's shared database login.
        if request.mode.collect {
            if !self
                .access
                .current_user()
                .is_some_and(|user| user.administrative)
            {
                return Err(ErrorFields::error(
                    "42501",
                    "COLLECT_STATS requires an administrative user",
                ));
            }
            if self.transaction != TransactionStatus::Idle {
                return Err(ErrorFields::error(
                    "25001",
                    "COLLECT_STATS requires autocommit",
                ));
            }
        }
        // A failed connection may still yield a local estimate outside a transaction.
        if self.session().await.is_err() {
            if self.transaction != TransactionStatus::Idle {
                return Err(ErrorFields::error(
                    "08006",
                    "EXPLAIN lost its database transaction",
                ));
            }
            let mut lines = Lines::default();
            lines.logical(&request, &Default::default())?;
            lines.push("Statistics and database plan unavailable")?;
            if request.mode.sql {
                lines.generated_sql(query)?;
            }
            return Ok(lines);
        }
        let db = self.db.as_mut().expect("the session is open");
        let cancellation = db.cancellation();
        let mut signal = self.key.signal.clone();
        signal.mark_unchanged();
        tokio::select! {
            result = acquire(db, &self.state, &request, query) => {
                // A failed provider operation can roll back an explicit transaction.
                if self.transaction == TransactionStatus::Block && !db.transaction_active().await.unwrap_or(false) {
                    return Err(ErrorFields::error("08006","EXPLAIN lost its database transaction"));
                }
                result
            }
            _ = signal.changed() => {
                let _ = db.cancel(cancellation).await;
                Err(cancelled())
            }
        }
    }

    /// Emit one result set for the whole batch.
    pub(super) async fn simple_explain(
        &mut self,
        mode: Mode,
        text: &str,
    ) -> Result<(), ErrorFields> {
        if self.transaction == TransactionStatus::Failed {
            return Err(aborted());
        }
        let request = self.explain_batch(mode, text, &[])?;
        let lines = self.explain_rows(request).await?;
        self.out.row_description(&[text_field("QUERY PLAN", 0)]);
        for row in lines.rows {
            self.out.raw(&row);
        }
        self.out.command_complete("EXPLAIN");
        Ok(())
    }

    /// Defer all database access until Execute.
    pub(super) fn bind_explain(
        &mut self,
        mode: Mode,
        text: &str,
        values: &[QueryParameter],
        format: i16,
    ) -> Result<PortalBody, ErrorFields> {
        let request = self.explain_batch(mode, text, values)?;
        Ok(PortalBody::Explain(Box::new(PlanPortal {
            fields: vec![text_field("QUERY PLAN", format)],
            state: Arc::downgrade(&self.state),
            request: Some(request),
            rows: VecDeque::new(),
        })))
    }

    /// Enforce the suspended-row budget before sending the first row.
    pub(super) async fn execute_explain(
        &mut self,
        p: &mut PlanPortal,
        limit: usize,
    ) -> Result<(), ErrorFields> {
        self.follow_state();
        if !p.state.ptr_eq(&Arc::downgrade(&self.state)) {
            return Err(ErrorFields::error(
                "0A000",
                "EXPLAIN must be rebound after metadata refresh",
            ));
        }
        if let Some(request) = p.request.take() {
            p.rows = self.explain_rows(request).await?.rows;
            if limit != 0 && p.rows.len().saturating_sub(limit) > self.shared.portal_buffer_rows {
                p.rows.clear();
                return Err(too_many_rows(self.shared.portal_buffer_rows));
            }
        }
        let count = if limit == 0 {
            p.rows.len()
        } else {
            limit.min(p.rows.len())
        };
        for row in p.rows.drain(..count) {
            self.out.raw(&row);
        }
        if p.rows.is_empty() {
            self.out.command_complete("EXPLAIN");
        } else {
            self.out.portal_suspended();
        }
        Ok(())
    }
}
