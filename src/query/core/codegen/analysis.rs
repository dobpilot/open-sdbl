//! Capture resolved source occurrences while the compiler still owns their scopes.
mod filter;
mod flags;
mod having;
mod metadata_values;
use super::context::CompilationContext;
use super::expression::resolve_named_field;
use super::scalar_policy::ScalarStringEquality;
use super::sources::projection_is_aggregated;
use crate::query::analysis::*;
use crate::query::core::ast::*;
use crate::query::core::names::names_equal;
use crate::query::core::params::{ParameterValue, Parameters};
use crate::query::core::{QueryableField, SqlDialect};
use crate::{Keyword, Token, TokenKind};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(super) struct Captured {
    /// A scalar resource sum wraps this particular virtual source.
    scalar_rollup: bool,
    lookups: Vec<LookupTarget>,
    source: StageSource,
    separation: Option<StagePredicate>,
    fields: Arc<[QueryableField]>,
    qualifier: String,
    sections: Vec<(usize, String, StageSource)>,
}
struct LookupTarget {
    source: String,
    table: String,
    identifier: String,
    fields: Arc<[QueryableField]>,
}
pub(super) type Sources = BTreeMap<usize, Captured>;

// Walk compiler-emitted identifiers. SQL literals can contain arbitrary user
// text, including a complete fake FROM clause, and must be skipped as a unit.
#[derive(PartialEq)]
enum SqlWord {
    Identifier(String),
    Word(String),
    Dot,
    Other,
}

fn sql_words(sql: &str) -> Vec<SqlWord> {
    let mut chars = sql.chars().peekable();
    let mut words = Vec::new();
    while let Some(c) = chars.next() {
        let token = match c {
            c if c.is_whitespace() => continue,
            '"' | '[' | '\'' => {
                let end = if c == '[' { ']' } else { c };
                let mut value = String::new();
                while let Some(c) = chars.next() {
                    if c == end && chars.next_if_eq(&end).is_none() {
                        break;
                    }
                    if end != '\'' {
                        value.push(c);
                    }
                }
                if end == '\'' {
                    SqlWord::Other
                } else {
                    SqlWord::Identifier(value)
                }
            }
            '.' => SqlWord::Dot,
            c if c.is_ascii_alphabetic() => {
                let mut word = String::from(c);
                while let Some(c) = chars.next_if(|c| c.is_ascii_alphanumeric() || *c == '_') {
                    word.push(c);
                }
                SqlWord::Word(word)
            }
            _ => SqlWord::Other,
        };
        words.push(token);
    }
    words
}

fn logical_label(f: &QueryableField) -> String {
    if f.name == f.schema_name
        && let Some(name) = crate::query::core::resolve::standard_field_aliases(&f.schema_name)
            .iter()
            .find(|name| !name.is_ascii())
    {
        return (*name).to_owned();
    }
    f.name.clone()
}

/// Capture the same active equalities used by each physical table renderer.
fn session_equalities(
    context: &CompilationContext<'_, '_>,
    table: &str,
) -> Option<Vec<(String, String)>> {
    use crate::query::core::resolve::SeparatorState;
    // An unsupported value invalidates the branch instead of dropping a restriction.
    let mut equalities = Vec::new();
    for (separator, column) in context
        .catalog
        .table_separators(context.snapshot.live_table(table)?)
    {
        match &separator.state {
            SeparatorState::Disabled => continue,
            SeparatorState::Value(value) => equalities.push((
                column.name.clone(),
                parameter_statistic(value, context.dialect)?,
            )),
            _ => return None,
        }
    }
    Some(equalities)
}

/// Bind the final register grain to physical columns before the compiler drops the scope.
fn movement_groups(
    context: &CompilationContext<'_, '_>,
    scope: &super::context::SourceScope,
    storage: &BTreeSet<String>,
) -> Option<Box<MovementGroups>> {
    use super::windowed::{AUTO_LINE_POSITION, AUTO_PERIOD_POSITION, AUTO_RECORDER_POSITION};
    // Keep only compiler-approved, single-table movement relations.
    let aggregate = scope.aggregate.as_ref()?;
    let active = aggregate.movement_active.as_ref()?;
    if aggregate.scalar_rollup || storage.len() != 1 {
        return None;
    }
    let table = context.snapshot.live_table(storage.first()?)?;
    let used = scope.used_fields.borrow();
    let mut dimensions = Vec::new();
    let mut recorder = Vec::new();
    let mut calendar = false;
    let mut raw = false;
    let mut identity = false;

    // Automatic levels are functions of one timestamp. Only physical keys carry statistics.
    for (index, columns) in &aggregate.dimensions {
        if !used.contains(index) {
            continue;
        }
        match aggregate.split_dimensions.iter().position(|id| id == index) {
            None | Some(AUTO_LINE_POSITION) => dimensions.push(columns.clone()),
            Some(AUTO_PERIOD_POSITION) => {
                raw = true;
                recorder.extend_from_slice(columns);
            }
            Some(AUTO_RECORDER_POSITION) => {
                identity = true;
                recorder.extend_from_slice(columns);
            }
            Some(_) => calendar = true,
        }
    }
    // Explicit recorder and record splits retain their keys even when not projected.
    if !aggregate.split.is_empty() {
        identity = true;
        raw = true;
        for column in &aggregate.split {
            if let Some(line) = scope
                .fields
                .iter()
                .find(|field| field.schema_name.eq_ignore_ascii_case("LineNo"))
                && line.columns.iter().any(|c| c.physical_name == *column)
            {
                dimensions.push(vec![column.clone()]);
            } else {
                recorder.push(column.clone());
            }
        }
    }
    // Calendar-only projections need statistics for the actual truncation expression.
    if !identity && (calendar || raw || !aggregate.split_dimensions.is_empty()) {
        return None;
    }
    if (dimensions.is_empty() && recorder.is_empty())
        || dimensions
            .iter()
            .flatten()
            .chain(&recorder)
            .any(|name| !table.columns.iter().any(|column| column.name == *name))
    {
        return None;
    }

    // Only the activity predicate and enabled separators constrain this population.
    let flag = table.columns.iter().find(|c| c.name == *active)?;
    let value = if flag.data_type.eq_ignore_ascii_case("bit") {
        "true".to_owned()
    } else {
        context.dialect.boolean_literal(true).to_ascii_lowercase()
    };
    let mut equalities = vec![(active.clone(), value)];
    equalities.extend(session_equalities(context, &table.name)?);
    Some(Box::new(MovementGroups {
        dimensions,
        recorder,
        derived_period: calendar && !raw,
        equalities,
    }))
}

pub(super) fn capture(
    captured: &mut Sources,
    ast: &SelectAst<'_, '_>,
    context: &CompilationContext<'_, '_>,
    sql: &str,
    sections: &[super::nested::PendingSection],
) {
    let words = sql_words(sql);
    for (ast_source, scope) in ast
        .source
        .iter()
        .chain(ast.joins.iter().map(|j| &j.source))
        .zip(&context.sources)
    {
        let relation = sql_words(&scope.relation);
        let mut storage = BTreeSet::new();
        let mut storage_aliases = Vec::new();
        let direct = if let [SqlWord::Identifier(table)] = &relation[..] {
            if let Some(table) = context.snapshot.live_table(table) {
                storage.insert(table.name.clone());
                true
            } else {
                false
            }
        } else {
            for (position, word) in relation.iter().enumerate() {
                if let SqlWord::Word(keyword) = word
                    && let Some(SqlWord::Identifier(table)) = relation.get(position + 1)
                    && matches!(keyword.as_str(), "FROM" | "JOIN")
                    && let Some(live) = context.snapshot.live_table(table)
                {
                    storage.insert(live.name.clone());
                    let mut rest = &relation[position + 2..];
                    if matches!(rest.first(),Some(SqlWord::Word(w)) if w == "AS") {
                        rest = &rest[1..];
                    }
                    if let Some(SqlWord::Identifier(alias)) = rest.first() {
                        storage_aliases.push((live.name.clone(), alias.clone()));
                    }
                }
            }
            false
        };
        let mut columns = BTreeSet::new();
        for window in words.windows(3) {
            if let [
                SqlWord::Identifier(alias),
                SqlWord::Dot,
                SqlWord::Identifier(column),
            ] = window
                && alias == &scope.sql_alias
            {
                columns.insert(column.clone());
            }
        }
        let occurrence = ast_source.kind.span.start;
        let mut separation = None;
        if direct
            && !scope.separator_predicates.is_empty()
            && !ast.joins.iter().any(|join| join.kind == JoinKind::Full)
            && let Some(table) = storage
                .first()
                .and_then(|name| context.snapshot.live_table(name))
        {
            // A FULL JOIN can preserve unmatched rows even when its ON predicate fails.
            // For a plain read, these are exactly the typed session equalities emitted in SQL.
            separation = context
                .catalog
                .table_separators(table)
                .filter_map(|(separator, column)| {
                    let crate::query::core::resolve::SeparatorState::Value(value) =
                        &separator.state
                    else {
                        return None;
                    };
                    let field = StageField {
                        occurrence,
                        field: None,
                        name: separator.name.clone(),
                        qualifier: None,
                        columns: vec![column.name.clone()],
                        fixed_bytes: None,
                        direct_key: true,
                        trimmed_text_equality: false,
                    };
                    Some(StagePredicate::Compare(
                        field,
                        "=".into(),
                        StageOperand::Value {
                            label: "session value".into(),
                            value: parameter_statistic(value, context.dialect),
                        },
                    ))
                })
                .reduce(|a, b| StagePredicate::And(Box::new(a), Box::new(b)));
        }
        // Preserve branch-specific separators only for ordinary live UNION ALL reads.
        let extension_branches = if scope.plain_storage && storage.len() > 1 {
            storage
                .iter()
                .map(|name| {
                    Some(ExtensionBranch {
                        table: name.clone(),
                        equalities: session_equalities(context, name)?,
                    })
                })
                .collect::<Option<Box<[_]>>>()
                .unwrap_or_default()
        } else {
            Box::default()
        };
        // Retain the ranking key separately from direct scan and movement evidence.
        let slice_key = ast_source.slice.as_ref().and_then(|slice| {
            if storage.len() != 1 {
                return None;
            }
            let object = context.snapshot.object_by_id(scope.object)?;
            let (period, partition) =
                super::sources::slice_columns(slice, context.snapshot, object, &scope.fields)
                    .ok()?;
            let equalities = session_equalities(context, storage.first()?)?;
            Some(Box::new(SliceKey {
                period: period.to_owned(),
                partition: partition.into_iter().map(str::to_owned).collect(),
                fixed: equalities.into_iter().map(|(key, _)| key).collect(),
            }))
        });
        // Request the hidden activity and separator statistics alongside dimension keys.
        let movement_groups = movement_groups(context, scope, &storage);
        if let Some(groups) = &movement_groups {
            columns.extend(groups.equalities.iter().map(|(name, _)| name.clone()));
            columns.extend(groups.dimensions.iter().flatten().cloned());
            columns.extend(groups.recorder.iter().cloned());
        }
        captured.insert(
            occurrence,
            Captured {
                lookups: scope
                    .reference_joins
                    .iter()
                    .filter_map(|join| {
                        // Only a plain compiler-emitted join can use global target statistics.
                        if !direct
                            || join.source_alias != scope.sql_alias
                            || join.database_type.is_some()
                            || join.source_type_column.is_some()
                            || join.source_value_sql.is_some()
                            || !join.target_predicates.is_empty()
                        {
                            return None;
                        }
                        let relation = sql_words(&join.target_relation);
                        let [SqlWord::Identifier(table)] = relation.as_slice() else {
                            return None;
                        };
                        let object = context.snapshot.object_by_id(join.target_object)?;
                        Some(LookupTarget {
                            source: join.source_column.clone(),
                            table: context.snapshot.live_table(table)?.name.clone(),
                            identifier: join.target_id_column.clone(),
                            fields: context.catalog.fields(object, None).ok()?,
                        })
                    })
                    .collect(),
                scalar_rollup: scope.aggregate.as_ref().is_some_and(|a| a.scalar_rollup),
                separation,
                source: StageSource {
                    projected: vec![],
                    occurrence,
                    name: String::new(),
                    object: context
                        .snapshot
                        .object_by_id(scope.object)
                        .map(|_| scope.object),
                    alias: scope.sql_alias.clone(),
                    storage: storage.into_iter().collect(),
                    storage_aliases,
                    direct,
                    slice_key,
                    extension_branches,
                    movement_groups,
                    predicates: Vec::new(),
                    labels: scope
                        .fields
                        .iter()
                        .flat_map(|f| {
                            f.columns
                                .iter()
                                .filter(|c| columns.contains(&c.physical_name))
                                .map(|c| (c.physical_name.clone(), logical_label(f)))
                        })
                        .collect(),
                    columns: columns.into_iter().collect(),
                    restricted: !scope.separator_predicates.is_empty(),
                },
                sections: sections
                    .iter()
                    .filter(|s| std::ptr::eq(context.source(s.owner_scope), scope))
                    .map(|s| {
                        let owner_name = context
                            .snapshot
                            .object_by_id(scope.object)
                            .and_then(|o| crate::query::object_query_name(context.snapshot, o))
                            .unwrap_or_else(|| scope.object_name.clone());
                        let labels: Vec<_> = s
                            .fields
                            .iter()
                            .flat_map(|f| {
                                f.columns
                                    .iter()
                                    .map(|c| (c.physical_name.clone(), logical_label(f)))
                            })
                            .collect();
                        let mut columns: Vec<_> = labels.iter().map(|(c, _)| c.clone()).collect();
                        columns.push(s.owner_column.clone());
                        (
                            s.position,
                            s.label.clone(),
                            StageSource {
                                projected: vec![],
                                occurrence: s.occurrence,
                                name: format!("{owner_name}.{}", s.section_name),
                                object: Some(scope.object),
                                alias: "__section".into(),
                                storage: vec![s.table.clone()],
                                storage_aliases: vec![],
                                direct: true,
                                slice_key: None,
                                extension_branches: Box::default(),
                                movement_groups: None,
                                columns,
                                labels,
                                restricted: false,
                                predicates: vec![],
                            },
                        )
                    })
                    .collect(),
                fields: scope.fields.clone(),
                qualifier: scope
                    .source_alias
                    .as_ref()
                    .unwrap_or(&scope.object_name)
                    .clone(),
            },
        );
    }
}

fn projection_path<'a, 't, 's>(
    item: &'a ProjectionItem<'t, 's>,
) -> Option<&'a FieldReference<'t, 's>> {
    match &item.expression {
        Projection::Field(path) | Projection::Scalar(Expression::Field(path)) => Some(path),
        _ => None,
    }
}

struct Builder<'a> {
    snapshot: &'a crate::metadata::MetadataSnapshot,
    graph: &'a mut QueryStages,
    sources: Sources,
    tokens: &'a [Token<'a>],
    text: &'a str,
    parameters: Parameters<'a>,
    dialect: SqlDialect,
    temporary: BTreeMap<String, usize>,
}

pub(super) fn build(
    graph: &mut QueryStages,
    ast: &BatchAst<'_, '_>,
    (tokens, text): (&[Token<'_>], &str),
    snapshot: &crate::metadata::MetadataSnapshot,
    sources: Sources,
    parameters: Parameters<'_>,
    dialect: SqlDialect,
) {
    let mut b = Builder {
        snapshot,
        graph,
        sources,
        tokens,
        text,
        parameters,
        dialect,
        temporary: BTreeMap::new(),
    };
    for (i, stmt) in ast.statements.iter().enumerate() {
        match stmt {
            StatementAst::Drop { name } => {
                b.temporary.remove(&name.lexeme.to_lowercase());
            }
            StatementAst::Query(query) => {
                let mut root = b.query(query);
                let label = if let Some(into) = &query.into {
                    let key = into.name.lexeme.to_lowercase();
                    if into.append
                        && let Some(&prior) = b.temporary.get(&key)
                    {
                        root = b.node(StageOperation::Union(true), vec![prior, root]);
                    }
                    // Preserve the relation itself for subsequent reads within the batch.
                    b.temporary.insert(key, root);
                    // A final placement emits COUNT(*) even when the relation is empty.
                    if i + 1 == ast.statements.len() {
                        root = b.node(StageOperation::Aggregate(Vec::new()), vec![root]);
                    }
                    into.name.lexeme.to_owned()
                } else {
                    format!("Statement {}", i + 1)
                };
                b.graph.roots.push((label, root));
                if i + 1 == ast.statements.len() {
                    let mut sections: Vec<_> = query
                        .branches
                        .iter()
                        .flat_map(|q| q.source.iter().chain(q.joins.iter().map(|j| &j.source)))
                        .filter_map(|s| b.sources.get(&s.kind.span.start))
                        .flat_map(|c| c.sections.iter().cloned())
                        .collect();
                    sections.sort_by_key(|s| s.0);
                    for (_, label, source) in sections {
                        let storage = b.node(StageOperation::Source(source), vec![]);
                        let nested = b.node(StageOperation::Section, vec![storage, root]);
                        b.graph.nested.push((label, nested));
                    }
                }
            }
        }
    }
}

impl Builder<'_> {
    fn node(&mut self, operation: StageOperation, inputs: Vec<usize>) -> usize {
        let id = self.graph.stages.len();
        self.graph.stages.push(QueryStage { operation, inputs });
        id
    }
    fn query(&mut self, query: &QueryAst<'_, '_>) -> usize {
        let mut branches = query.branches.iter();
        let mut root = self.branch(branches.next().expect("query has a branch"));
        for (link, branch) in query.unions.iter().zip(branches) {
            let other = self.branch(branch);
            root = self.node(StageOperation::Union(link.all), vec![root, other]);
        }
        if !query.order.is_empty() {
            root = self.node(StageOperation::Sort, vec![root]);
        }
        if query.totals.is_some() {
            root = self.node(StageOperation::Totals, vec![root]);
        }
        root
    }
    fn branch(&mut self, branch: &SelectAst<'_, '_>) -> usize {
        let mut scope = Vec::new();
        let mut root = match &branch.source {
            Some(source) => {
                scope.push(source.kind.span.start);
                self.source(source)
            }
            None => self.node(StageOperation::Constant, vec![]),
        };
        for join in &branch.joins {
            let other = self.source(&join.source);
            scope.push(join.source.kind.span.start);
            // Only a cross-source ON equality has the renderer's reference type guard.
            let predicate = join.condition.as_ref().map(|p| {
                self.reference_join(p, &scope)
                    .unwrap_or_else(|| self.predicate(p, &scope))
            });
            root = self.node(
                StageOperation::Join(format!("{:?}", join.kind), predicate),
                vec![root, other],
            );
        }
        if let Some(filter) = &branch.filter {
            let condition = self.filter(filter, &scope);
            let mut inputs = vec![root];
            self.subqueries(filter, &mut inputs);
            root = self.node(StageOperation::Filter(condition), inputs);
        }
        if !branch.group.is_empty()
            || branch
                .projection
                .iter()
                .any(|p| projection_is_aggregated(&p.expression))
        {
            let mut months = Vec::new();
            let mut keys = Vec::new();
            for key in &branch.group {
                if let Expression::EndOfPeriod {
                    value,
                    period: PeriodKind::Month,
                    ..
                } = &key.expression
                    && let Some(field) = self.field(value, &scope)
                    && field.direct_key
                {
                    if !months.contains(&field) {
                        months.push(field);
                    }
                } else {
                    keys.push(self.field(&key.expression, &scope));
                }
            }
            let aggregate = if months.is_empty() {
                StageOperation::Aggregate(keys)
            } else {
                StageOperation::MonthlyAggregate(keys, months)
            };
            root = self.node(aggregate, vec![root]);
        }
        if let Some(having) = &branch.having {
            let mut cond = self.filter(having, &scope);
            self.resolve_having(&mut cond, having, branch, &scope);
            root = self.node(StageOperation::Filter(cond), vec![root]);
        }
        root = self.node(StageOperation::Project, vec![root]);
        if branch.distinct {
            let fields = branch
                .projection
                .iter()
                .map(|item| self.path_field(projection_path(item)?, &scope))
                .collect::<Option<Vec<_>>>();
            let operation = match fields {
                Some(mut keys)
                    if branch.joins.is_empty() && branch.group.is_empty() && !keys.is_empty() =>
                {
                    let mut seen = BTreeSet::new();
                    keys.retain(|key| seen.insert((key.occurrence, key.columns.clone())));
                    if keys.len() == 1 {
                        StageOperation::DistinctField(Box::new(keys.remove(0)))
                    } else {
                        StageOperation::DistinctFields(keys)
                    }
                }
                _ => StageOperation::Distinct,
            };
            root = self.node(operation, vec![root]);
        }
        if let Some(limit) = branch.top {
            root = self.node(StageOperation::Limit(limit), vec![root]);
        }
        root
    }
    fn subqueries(&mut self, expr: &Expression<'_, '_>, inputs: &mut Vec<usize>) {
        match expr {
            Expression::InQuery { query, .. } => inputs.push(self.query(query)),
            Expression::Binary { left, right, .. } => {
                self.subqueries(left, inputs);
                self.subqueries(right, inputs);
            }
            Expression::Unary { value, .. } => self.subqueries(value, inputs),
            _ => {}
        }
    }
    fn source(&mut self, source: &SourceAst<'_, '_>) -> usize {
        let id = source.kind.span.start;
        let mut inputs = Vec::new();
        let name = if let Some(query) = &source.nested {
            inputs.push(self.query(query));
            "Subquery".to_owned()
        } else {
            if source.temporary
                && let Some(&prior) = self.temporary.get(&source.object.lexeme.to_lowercase())
            {
                inputs.push(prior);
            }
            let mut end = source.table_part.unwrap_or(source.object).span.end;
            if let Some(token) = source
                .slice
                .as_ref()
                .map(|s| s.token)
                .or(source.accumulation.as_ref().map(|a| a.token))
            {
                end = token.span.end;
                let start = self.tokens.partition_point(|t| t.span.start < end);
                let mut depth = 0;
                for t in self.tokens[start..].iter() {
                    match t.lexeme {
                        "(" => depth += 1,
                        ")" if depth > 0 => depth -= 1,
                        _ if depth == 0 => break,
                        _ => {}
                    }
                    end = t.span.end;
                    if depth == 0 {
                        break;
                    }
                }
            }
            self.text[id..end].to_owned()
        };
        let mut info = self
            .sources
            .get(&id)
            .map(|c| c.source.clone())
            .unwrap_or_else(|| StageSource {
                projected: vec![],
                occurrence: id,
                name: String::new(),
                object: None,
                alias: source.alias.unwrap_or(source.object).lexeme.to_owned(),
                storage: vec![],
                storage_aliases: vec![],
                direct: false,
                slice_key: None,
                extension_branches: Box::default(),
                movement_groups: None,
                columns: vec![],
                labels: vec![],
                predicates: vec![],
                restricted: false,
            });
        // Preserve lineage separately from index provenance: the derived source
        // itself has no physical access path or unfiltered value frequencies.
        if let Some(q) = &source.nested
            && let [branch] = q.branches.as_slice()
            && let Some(base) = &branch.source
            && branch.joins.is_empty()
            && branch.group.is_empty()
            && branch.having.is_none()
            && branch.top.is_none()
            && q.totals.is_none()
            && let Some(outer) = self.sources.get(&id)
            && self
                .sources
                .get(&base.kind.span.start)
                .is_some_and(|s| s.source.direct)
        {
            for item in &branch.projection {
                let Some(path) = projection_path(item) else {
                    continue;
                };
                let alias = item.alias.unwrap_or(path.last());
                if let Ok((_, field)) = resolve_named_field(&outer.fields, alias)
                    && let [col] = field.columns.as_slice()
                    && let Some(inner) = self.path_field(path, &[base.kind.span.start])
                    && inner.direct_key
                {
                    info.projected.push((col.physical_name.clone(), inner));
                }
            }
        }
        let args = source
            .slice
            .iter()
            .filter_map(|s| s.condition.as_ref())
            .chain(
                source
                    .accumulation
                    .iter()
                    .flat_map(|t| t.arguments.iter().flatten()),
            );
        for expr in args {
            let p = self.predicate(expr, &[id]);
            if !matches!(p, StagePredicate::Other) {
                info.predicates.push(p);
            }
        }
        info.name = name;
        // Preserve the expanded input even when its outer sum has a known result size.
        if self.sources.get(&id).is_some_and(|c| c.scalar_rollup) {
            let input = self.node(StageOperation::Source(info), inputs);
            return self.node(StageOperation::Aggregate(Vec::new()), vec![input]);
        }
        let separation = self.sources.get(&id).and_then(|c| c.separation.clone());
        if let Some(predicate) = separation {
            info.restricted = false;
            let table = self.node(StageOperation::Source(info), inputs);
            self.node(StageOperation::SeparationFilter(predicate), vec![table])
        } else {
            self.node(StageOperation::Source(info), inputs)
        }
    }
    /// Recover the two physical comparisons of a simple compound reference lookup.
    fn reference_join(&self, expr: &Expression<'_, '_>, scope: &[usize]) -> Option<StagePredicate> {
        use super::select::{JoinOperand, classify_join_operand};
        let Expression::Binary {
            left,
            operator,
            right,
        } = expr
        else {
            return None;
        };
        if operator.lexeme != "=" {
            return None;
        }

        // Restrict evidence to direct paths on different sources including the new join.
        let resolve = |expr: &Expression<'_, '_>| {
            let Expression::Field(path) = expr else {
                return None;
            };
            let (field, metadata) = self.path_binding(path, scope)?;
            self.sources
                .get(&field.occurrence)?
                .source
                .direct
                .then(|| (field, classify_join_operand(metadata)))
        };
        let a = resolve(left)?;
        let b = resolve(right)?;
        if a.0.occurrence == b.0.occurrence
            || ![a.0.occurrence, b.0.occurrence].contains(scope.last()?)
        {
            return None;
        }

        // The extra value tag is not constrained by this SQL equality.
        let (compound, fixed) = if matches!(a.1, JoinOperand::Compound { .. }) {
            (a, b)
        } else {
            (b, a)
        };
        let JoinOperand::Compound {
            type_column,
            value_column,
        } = compound.1
        else {
            return None;
        };
        if !matches!(fixed.1, JoinOperand::Single { fixed: true, .. }) {
            return None;
        }
        Some(StagePredicate::ReferenceJoin {
            compound: Box::new(compound.0),
            fixed: Box::new(fixed.0),
            identifier: value_column.physical_name.clone(),
            type_column: type_column.physical_name.clone(),
        })
    }

    fn field(&self, expr: &Expression<'_, '_>, scope: &[usize]) -> Option<StageField> {
        let Expression::Field(path) = expr else {
            return None;
        };
        self.path_field(path, scope)
    }

    /// Resolve a field path consistently for projections and expressions.
    fn path_field(&self, path: &FieldReference<'_, '_>, scope: &[usize]) -> Option<StageField> {
        self.path_binding(path, scope).map(|(field, _)| field)
    }

    /// Keep resolved metadata available to consumers that require physical operand types.
    fn path_binding(
        &self,
        path: &FieldReference<'_, '_>,
        scope: &[usize],
    ) -> Option<(StageField, &QueryableField)> {
        let (qualifier, token) = match path.segments.as_slice() {
            [name] => (None, name),
            [q, name] => (Some(q.lexeme), name),
            _ => return None,
        };
        let mut candidates = scope.iter().filter_map(|id| {
            let c = self.sources.get(id)?;
            if qualifier.is_some_and(|q| !names_equal(q, &c.qualifier)) {
                return None;
            }
            let (_, field) = resolve_named_field(&c.fields, token).ok()?;
            Some((
                StageField {
                    occurrence: *id,
                    field: field.field,
                    name: token.lexeme.to_owned(),
                    qualifier: qualifier.map(str::to_owned),
                    fixed_bytes: field.columns.first().and_then(|c| match &c.kind {
                        crate::query::ColumnKind::Reference {
                            runtime_typed: false,
                            ..
                        } => Some(16),
                        crate::query::ColumnKind::Binary { length: Some(len) } => {
                            Some(*len as usize)
                        }
                        _ => None,
                    }),
                    trimmed_text_equality: false,
                    direct_key: field.columns.len() == 1
                        && !(self.dialect == SqlDialect::Postgres
                            && matches!(
                                field.columns[0].kind,
                                crate::query::ColumnKind::String { .. }
                            )),
                    columns: field
                        .columns
                        .iter()
                        .map(|c| c.physical_name.clone())
                        .collect(),
                },
                field,
            ))
        });
        let first = candidates.next()?;
        candidates.next().is_none().then_some(first)
    }
    fn operand(&self, expr: &Expression<'_, '_>, scope: &[usize]) -> Option<StageOperand> {
        if let Some(field) = self.field(expr, scope) {
            return Some(StageOperand::Field(Box::new(field)));
        }
        let (label, value) = match expr {
            Expression::Literal(t) => (
                t.lexeme,
                match t.kind {
                    TokenKind::String => {
                        Some(t.lexeme[1..t.lexeme.len() - 1].replace("\"\"", "\""))
                    }
                    TokenKind::Number => Some(t.lexeme.to_owned()),
                    TokenKind::Binary => Some(format!("0x{}", t.lexeme[2..].to_ascii_lowercase())),
                    TokenKind::Keyword(Keyword::True) => Some("true".into()),
                    TokenKind::Keyword(Keyword::False) => Some("false".into()),
                    _ => None,
                },
            ),
            Expression::Parameter(t) => (
                t.lexeme,
                self.parameters
                    .lookup(t)
                    .ok()
                    .flatten()
                    .and_then(|v| parameter_statistic(v, self.dialect)),
            ),
            Expression::DateTime { token, value } => (
                {
                    let i = self
                        .tokens
                        .partition_point(|t| t.span.start < token.span.end);
                    let end = self.tokens[i..]
                        .iter()
                        .find(|t| t.lexeme == ")")
                        .map_or(token.span.end, |t| t.span.end);
                    &self.text[token.span.start..end]
                },
                Some(statistic_date(
                    self.dialect,
                    value.year,
                    value.month,
                    value.day,
                    value.hour,
                    value.minute,
                    value.second,
                )),
            ),
            _ => return None,
        };
        Some(StageOperand::Value {
            label: label.to_owned(),
            value,
        })
    }
    fn resolve_comparison(
        &self,
        field: &mut StageField,
        op: &str,
        other: &Expression<'_, '_>,
        scope: &[usize],
    ) {
        use crate::query::ColumnKind;
        let kind_of = |f: &StageField| {
            self.sources
                .get(&f.occurrence)?
                .fields
                .iter()
                .find(|q| {
                    q.columns.len() == 1 && Some(&q.columns[0].physical_name) == f.columns.first()
                })
                .map(|q| q.columns[0].kind.clone())
        };
        let left = kind_of(field);
        let right = match other {
            Expression::Parameter(t) => self
                .parameters
                .lookup(t)
                .ok()
                .flatten()
                .map(super::params::parameter_kind),
            Expression::Literal(t) => match t.kind {
                TokenKind::String => Some(ColumnKind::String { length: None }),
                TokenKind::Number => Some(ColumnKind::Number {
                    precision: None,
                    scale: None,
                }),
                TokenKind::Keyword(Keyword::True | Keyword::False) => Some(ColumnKind::Boolean),
                TokenKind::Binary => Some(ColumnKind::Binary { length: None }),
                _ => None,
            },
            Expression::DateTime { .. } => Some(ColumnKind::DateTime),
            _ => self.field(other, scope).as_ref().and_then(kind_of),
        };
        let Some((left, right)) = left.zip(right) else {
            field.direct_key = false;
            return;
        };
        field.direct_key &= left.is_compatible_with(&right);
        field.trimmed_text_equality = self.dialect == SqlDialect::Postgres
            && op == "="
            && field.columns.len() == 1
            && matches!(
                ScalarStringEquality::for_kinds(&left, &right),
                Some(ScalarStringEquality::Strings)
            );
    }
    /// Recognize only explicit SQL NULLs in strict PostgreSQL comparisons.
    fn null_comparison(
        &self,
        field: &StageField,
        op: &str,
        other: &Expression<'_, '_>,
    ) -> Option<StagePredicate> {
        // Composite comparisons and other dialects can use different type or null rules.
        if self.dialect != SqlDialect::Postgres || field.columns.len() != 1 {
            return None;
        }
        let token = match other {
            Expression::Literal(t) if t.kind == TokenKind::Keyword(Keyword::Null) => t,
            Expression::Parameter(t)
                if matches!(self.parameters.lookup(t), Ok(Some(ParameterValue::Null))) =>
            {
                t
            }
            _ => return None,
        };
        Some(StagePredicate::NullComparison(
            Box::new(field.clone()),
            op.to_owned(),
            token.lexeme.to_owned(),
        ))
    }

    /// Evaluate bound and literal truth tests without treating an absent binding as NULL.
    fn constant_test(&self, expr: &Expression<'_, '_>) -> Option<StagePredicate> {
        // Keep negation inside the three-valued domain until selection.
        let (operand, negated) = match expr {
            Expression::Unary { operator, value }
                if operator.kind == TokenKind::Keyword(Keyword::Not) =>
            {
                (value.as_ref(), true)
            }
            _ => (expr, false),
        };
        let postgres = self.dialect == SqlDialect::Postgres;
        let (token, truth) = match operand {
            Expression::Parameter(t) => (
                t,
                match self.parameters.lookup(t).ok()?? {
                    ParameterValue::Boolean(value) => Some(*value),
                    ParameterValue::Null if postgres => None,
                    _ => return None,
                },
            ),
            Expression::Literal(t) => (
                t,
                match t.kind {
                    TokenKind::Keyword(Keyword::True) => Some(true),
                    TokenKind::Keyword(Keyword::False) if !negated => {
                        return Some(StagePredicate::False);
                    }
                    TokenKind::Keyword(Keyword::False) => Some(false),
                    TokenKind::Keyword(Keyword::Null) if postgres => None,
                    _ => return None,
                },
            ),
            _ => return None,
        };
        // Preserve the parameter name in console output without substituting its value.
        let label = if negated {
            format!("NOT {}", token.lexeme)
        } else {
            token.lexeme.to_owned()
        };
        Some(StagePredicate::Truth {
            label,
            value: truth.map(|v| v != negated),
        })
    }

    /// Translate a PostgreSQL truth test only for a directly stored boolean.
    fn boolean_test(&self, expr: &Expression<'_, '_>, scope: &[usize]) -> Option<StagePredicate> {
        // Leave computed expressions and provider-specific encodings opaque.
        if self.dialect != SqlDialect::Postgres {
            return None;
        }
        let (expr, truth) = match expr {
            Expression::Unary { operator, value }
                if operator.kind == TokenKind::Keyword(Keyword::Not) =>
            {
                (value.as_ref(), false)
            }
            Expression::Field(_) => (expr, true),
            _ => return None,
        };
        let field = self.field(expr, scope)?;
        let source = self.sources.get(&field.occurrence)?;
        // Require an actual boolean storage column, excluding derived flags.
        if !source.source.direct || !field.direct_key || !source.fields.iter().any(|f| {
            matches!(f.columns.as_slice(), [c] if c.physical_name == field.columns[0] && matches!(c.kind, crate::query::ColumnKind::Boolean))
        }) {
            return None;
        }
        Some(StagePredicate::Compare(
            field,
            "=".into(),
            StageOperand::Value {
                label: truth.to_string(),
                value: Some(truth.to_string()),
            },
        ))
    }

    /// Retain the boolean structure so a rejected alternative never eliminates its siblings.
    fn lookup(
        &self,
        path: &FieldReference<'_, '_>,
        other: &Expression<'_, '_>,
        scope: &[usize],
    ) -> Option<Box<ReferenceLookup>> {
        use crate::query::ColumnKind;
        if self.dialect != SqlDialect::Postgres {
            return None;
        }
        match other {
            Expression::Literal(t) if t.kind == TokenKind::String => {}
            Expression::Parameter(t)
                if matches!(
                    self.parameters
                        .lookup(t)
                        .ok()
                        .flatten()
                        .map(super::params::parameter_kind),
                    Some(ColumnKind::String { .. })
                ) => {}
            _ => return None,
        }
        let (name, prefix) = path.segments.split_last()?;
        let (key, binding) = self.path_binding(
            &FieldReference {
                segments: prefix.to_vec(),
            },
            scope,
        )?;
        let [column] = binding.columns.as_slice() else {
            return None;
        };
        let mut targets = self
            .sources
            .get(&key.occurrence)?
            .lookups
            .iter()
            .filter(|l| l.source == column.physical_name);
        let target = targets.next()?;
        if targets.next().is_some() {
            return None;
        }
        let (_, field) = resolve_named_field(&target.fields, name).ok()?;
        let [column] = field.columns.as_slice() else {
            return None;
        };
        if !matches!(column.kind, ColumnKind::String { .. }) {
            return None;
        }
        let StageOperand::Value {
            value: Some(value), ..
        } = self.operand(other, scope)?
        else {
            return None;
        };
        Some(Box::new(ReferenceLookup {
            key,
            table: target.table.clone(),
            identifier: target.identifier.clone(),
            column: column.physical_name.clone(),
            value,
        }))
    }

    /// Keep range constants in the storage domain used by the compiled comparison.
    fn range_bound(
        &self,
        expr: &Expression<'_, '_>,
        scope: &[usize],
        data_type: &str,
    ) -> Option<String> {
        if let Expression::Unary { operator, value } = expr
            && matches!(operator.lexeme, "+" | "-")
            && let Expression::Literal(t) = value.as_ref()
            && t.kind == TokenKind::Number
        {
            return Some(format!("{}{}", operator.lexeme, t.lexeme));
        }
        let StageOperand::Value { value: Some(v), .. } = self.operand(expr, scope)? else {
            return None;
        };
        // Typed dates and bound date parameters already include the year offset.
        if let Expression::Literal(t) = expr
            && t.kind == TokenKind::String
            && let SqlDialect::MsSql { year_offset, .. } = self.dialect
            && year_offset != 0
            && matches!(
                data_type
                    .split('(')
                    .next()?
                    .trim()
                    .to_ascii_lowercase()
                    .as_str(),
                "date" | "datetime" | "datetime2" | "smalldatetime"
            )
        {
            let year = v.get(..4)?.parse::<u16>().ok()?;
            return Some(format!(
                "{:04}{}",
                i64::from(year) + i64::from(year_offset),
                &v[4..]
            ));
        }
        Some(v)
    }

    fn predicate(&self, expr: &Expression<'_, '_>, scope: &[usize]) -> StagePredicate {
        // SQL compares the storage column itself to the two compiled bounds.
        // This proves a search range even when no histogram estimate is available.
        if let Expression::Between {
            value,
            low,
            high,
            negated: false,
            ..
        } = expr
            && let Expression::Field(path) = value.as_ref()
            && let Some((field, binding)) = self.path_binding(path, scope)
            && field.direct_key
            && self
                .sources
                .get(&field.occurrence)
                .is_some_and(|s| s.source.direct)
            && let [column] = binding.columns.as_slice()
            && let Some(lo) = self.range_bound(low, scope, &column.data_type)
            && let Some(hi) = self.range_bound(high, scope, &column.data_type)
        {
            let mut label = String::new();
            filter::render(expr, &mut label, false);
            return StagePredicate::IndexRange(field, label, Box::new([lo, hi]));
        }
        // Resolve standard flags before falling back to ordinary storage comparisons.
        if let Some(test) = self.flag_test(expr, scope) {
            return test;
        }
        // A bare boolean and its negation reject NULL just like equality.
        if let Some(test) = self.boolean_test(expr, scope) {
            return test;
        }
        if let Some(test) = self.constant_test(expr) {
            return test;
        }
        let Expression::Binary {
            left,
            operator,
            right,
        } = expr
        else {
            return StagePredicate::Other;
        };
        match operator.kind {
            TokenKind::Keyword(Keyword::And) => StagePredicate::And(
                Box::new(self.predicate(left, scope)),
                Box::new(self.predicate(right, scope)),
            ),
            TokenKind::Keyword(Keyword::Or) => StagePredicate::Or(
                Box::new(self.predicate(left, scope)),
                Box::new(self.predicate(right, scope)),
            ),
            _ if matches!(operator.lexeme, "=" | "<>" | "<" | ">" | "<=" | ">=") => {
                // Resolve both operand orders using the exact binding of the reference field.
                if let (Expression::Field(path), value @ Expression::MetadataValue { .. })
                | (value @ Expression::MetadataValue { .. }, Expression::Field(path)) =
                    (left.as_ref(), right.as_ref())
                {
                    return self
                        .metadata_comparison(path, operator.lexeme, value, scope)
                        .unwrap_or(StagePredicate::Other);
                }
                // Normalize reversed inequalities before recording the resolved operand.
                let reversed = match operator.lexeme {
                    "<" => ">",
                    ">" => "<",
                    "<=" => ">=",
                    ">=" => "<=",
                    op => op,
                };
                let (mut field, op, other) = if let Some(field) = self.field(left, scope) {
                    (field, operator.lexeme, right)
                } else if let Some(field) = self.field(right, scope) {
                    (field, reversed, left)
                } else {
                    let (path, op, other) = match (left.as_ref(), right.as_ref()) {
                        (Expression::Field(path), other) => (path, operator.lexeme, other),
                        (other, Expression::Field(path)) => (path, reversed, other),
                        _ => return StagePredicate::Other,
                    };
                    if path.segments.len() < 2
                        || !matches!(other, Expression::Literal(_) | Expression::Parameter(_))
                    {
                        return StagePredicate::Other;
                    }
                    return StagePredicate::ReferenceFilter {
                        path: path
                            .segments
                            .iter()
                            .map(|t| t.lexeme)
                            .collect::<Vec<_>>()
                            .join("."),
                        op: op.into(),
                        lookup: if op == "=" {
                            self.lookup(path, other, scope)
                        } else {
                            None
                        },
                    };
                };
                if let Some(predicate) = self.null_comparison(&field, op, other) {
                    return predicate;
                }
                // Non-null inequalities outside the existing estimator stay opaque.
                if op == "<>" {
                    return StagePredicate::Other;
                }
                let Some(operand) = self.operand(other, scope) else {
                    return StagePredicate::Other;
                };
                self.resolve_comparison(&mut field, op, other, scope);
                StagePredicate::Compare(field, op.to_owned(), operand)
            }
            _ => StagePredicate::Other,
        }
    }
}

fn binary_statistic(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut value = String::from("0x");
    for byte in bytes {
        write!(value, "{byte:02x}").expect("writing to string");
    }
    value
}

fn parameter_statistic(v: &ParameterValue, dialect: SqlDialect) -> Option<String> {
    match v {
        ParameterValue::Number { unscaled, scale } => Some(super::decimal_text(*unscaled, *scale)),
        ParameterValue::String(s) => Some(s.clone()),
        ParameterValue::Boolean(b) => Some(b.to_string()),
        ParameterValue::Uuid(id) => Some(id.to_string()),
        ParameterValue::Reference { id, .. } => Some(binary_statistic(id)),
        ParameterValue::Binary(bytes) => Some(binary_statistic(bytes)),
        ParameterValue::Date(d) => Some(statistic_date(
            dialect,
            d.year(),
            d.month(),
            d.day(),
            d.hour(),
            d.minute(),
            d.second(),
        )),
        _ => None,
    }
}

fn statistic_date(
    dialect: SqlDialect,
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
) -> String {
    let offset = match dialect {
        SqlDialect::Postgres => 0,
        SqlDialect::MsSql { year_offset, .. } => year_offset,
    };
    format!(
        "{:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}",
        i32::from(year) + offset
    )
}
