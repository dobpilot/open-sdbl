use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use super::context::{CompilationContext, CompiledBranch, JoinPlan, SourceScope};
use super::expression::{
    CasePart, Operand, binary_operator_sql, check_like_operand, check_scalar_argument,
    compile_case, compile_predicate, count_diagnostic, function_name, is_count_kind,
    is_date_operand_kind, is_unbound_parameter, left_binary_spine, operand_token, reference_column,
    reference_type_column, render_coalesce, render_like, render_scalar_string_equality,
    single_column, source_free_expression_kind, type_literal_value, value_type_sql,
    widen_reference,
};
use super::params::render_scalar_parameter;
use super::scalar_policy::{
    ScalarStringEquality, has_exact_scalar_projection, postgres_string_equality_operands,
};
use super::select::append_reference_join;
use super::select::derived_data_type;
use super::separators::separator_predicates;
use super::virtual_tables::{
    AggregateSource, compile_accumulation_relation, compile_constant_date_expression,
};
use crate::metadata::{
    ConfigFieldPurpose, LiveTable, MetadataKind, MetadataObject, MetadataSnapshot, ObjectId,
};
use crate::query::core::ast::{
    AggregateArgument, AggregateKind, CastTarget, Expression, JoinAst, JoinKind, OrderTerm,
    PresentationArgument, PresentationOperation, Projection, SelectAst, SourceAst,
    expression_children,
};
use crate::query::core::dialect::{OutputLabelAllocator, SqlDialect, compile_literal};
use crate::query::core::names::names_equal;
use crate::query::core::params::Parameters;
use crate::query::core::parser::Parser;
use crate::query::core::resolve::{
    ColumnKind, CompilationCatalog, CompiledColumn, QueryableColumn, QueryableField,
    kind_from_query_name, resolve_source_metadata,
};
use crate::query::core::types::TypeValue;
use crate::query::core::usage::FieldUsage;
use crate::query::core::{QueryDiagnostic, QueryDiagnosticKind};
use crate::{Keyword, Token, TokenKind, tokenize};

/// The access restriction applied to the source being compiled.
pub(super) struct SourceRestriction<'restriction> {
    /// The condition text: what the application decided, or the false
    /// literal a denied target is filtered by.
    pub(super) condition: &'restriction str,
    /// `Справочник.Номенклатура`, for diagnostics.
    pub(super) label: String,
    /// Whether the source's identity column is its base `ID`; copied to
    /// the scope the restriction text resolves against.
    pub(super) identity_is_base: bool,
}

/// The compiled text of a restriction: a predicate over `alias` plus the
/// dereference joins it needs.
pub(super) struct RestrictionPredicate {
    pub(super) sql: String,
    pub(super) reference_joins: Vec<JoinPlan>,
}

/// Compiles restriction text as a `ГДЕ` over one source scope aliased
/// `alias`. Query parameters are hidden and sources read by the text stay
/// unrestricted; any failure is re-labelled as a `Restriction` diagnostic
/// positioned inside the text.
#[allow(clippy::too_many_arguments)]
pub(super) fn compile_restriction_predicate(
    restriction: &SourceRestriction<'_>,
    snapshot: &MetadataSnapshot,
    catalog: &CompilationCatalog<'_>,
    object: &MetadataObject,
    object_name: &str,
    fields: &[QueryableField],
    alias: &str,
    dialect: SqlDialect,
) -> Result<RestrictionPredicate, QueryDiagnostic> {
    let text = restriction.condition;
    catalog
        .in_restriction(|| {
            let tokens = tokenize(text)?
                .into_iter()
                .filter(|token| token.kind != TokenKind::Comment)
                .collect::<Vec<_>>();
            let ast = Parser::new(&tokens, text).parse_restriction()?;
            let mut context = CompilationContext {
                snapshot,
                catalog,
                sources: vec![SourceScope {
                    object: ObjectId::from(&object.guid),
                    table_part: None,
                    fields: fields.to_vec().into(),
                    relation: String::new(),
                    sql_alias: alias.to_owned(),
                    object_name: object_name.to_owned(),
                    source_alias: ast.alias.map(|token| token.lexeme.to_owned()),
                    identity_is_base: restriction.identity_is_base,
                    reference_joins: Vec::new(),
                    separator_predicates: Vec::new(),
                    constants: None,
                    aggregate: None,
                    used_fields: RefCell::new(BTreeSet::new()),
                    plain_storage: false,
                    current_table: true,
                }],
                dialect,
                aggregates_allowed: false,
                compiling_join_condition: false,
                dereference_in_join: false,
                source_elements: vec![0],
                section_aliases: std::cell::Cell::new(0),
                usage: std::cell::Cell::new(FieldUsage::Expression),
                local_sources: 1,
            };
            // The joined sources are visible to every condition of the
            // text, their own included.
            for (index, join) in ast.joins.iter().enumerate() {
                let scope = restriction_join_scope(join, snapshot, catalog, index, dialect)?;
                context.sources.push(scope);
                context.source_elements.push(0);
                context.local_sources += 1;
            }
            let mut conditions = Vec::with_capacity(ast.joins.len());
            for join in &ast.joins {
                let condition = join.condition.as_ref().ok_or_else(|| {
                    QueryDiagnostic::at(
                        QueryDiagnosticKind::UnsupportedFeature,
                        Some(join.token),
                        "a restriction joins only with ПО",
                    )
                })?;
                conditions.push(compile_predicate(condition, &mut context)?);
            }
            let predicate = compile_predicate(&ast.condition, &mut context)?;
            let joined = context.sources.split_off(1);
            let scope = context
                .sources
                .pop()
                .expect("the restriction context has one source");
            let sql = if ast.joins.is_empty() {
                predicate
            } else {
                restriction_exists(&ast.joins, &joined, &conditions, &predicate, dialect)
            };
            Ok(RestrictionPredicate {
                sql,
                reference_joins: scope.reference_joins,
            })
        })
        .map_err(|error: QueryDiagnostic| error.into_restriction(&restriction.label))
}

/// The scope of a table a restriction joins: a plain metadata table read
/// under the alias the clause gives it.
fn restriction_join_scope(
    join: &JoinAst<'_, '_>,
    snapshot: &MetadataSnapshot,
    catalog: &CompilationCatalog<'_>,
    index: usize,
    dialect: SqlDialect,
) -> Result<SourceScope, QueryDiagnostic> {
    let source = &join.source;
    let unsupported = |what: &str| {
        Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(source.object),
            format!("a restriction joins metadata tables only, not {what}"),
        ))
    };
    if source.nested.is_some() {
        return unsupported("a nested query");
    }
    if source.temporary {
        return unsupported("a temporary table");
    }
    if source.parameter {
        return unsupported("a parameter table");
    }
    if source.constants {
        return unsupported("the constants table");
    }
    if source.criterion.is_some() {
        return unsupported("a filter criterion");
    }
    if source.slice.is_some() || source.accumulation.is_some() {
        return unsupported("a virtual table");
    }
    if !matches!(join.kind, JoinKind::Left | JoinKind::Inner) {
        return Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(join.token),
            "a restriction joins with ЛЕВОЕ or ВНУТРЕННЕЕ СОЕДИНЕНИЕ only",
        ));
    }
    let resolved = resolve_source_metadata(source, snapshot, catalog)?;
    let sql_alias = source.alias.map_or_else(
        || format!("__restriction{index}"),
        |token| token.lexeme.to_owned(),
    );
    let relation = compile_live_relation(
        snapshot,
        catalog,
        resolved.live_table,
        &resolved.fields,
        &sql_alias,
        Some(source.object),
        dialect,
    )?;
    Ok(SourceScope {
        object: ObjectId::from(&resolved.object.guid),
        table_part: None,
        fields: resolved.fields,
        relation: relation.sql,
        sql_alias,
        object_name: resolved.qualifier_name,
        source_alias: source.alias.map(|token| token.lexeme.to_owned()),
        identity_is_base: resolved.identity_is_base,
        reference_joins: Vec::new(),
        separator_predicates: relation.separators,
        constants: None,
        aggregate: None,
        used_fields: RefCell::new(BTreeSet::new()),
        plain_storage: false,
        current_table: false,
    })
}

/// Renders the joins of a restriction as one correlated predicate: the
/// joined rows of the restricted row must carry a row the condition
/// holds for, an outer join contributing its unmatched row.
fn restriction_exists(
    joins: &[JoinAst<'_, '_>],
    scopes: &[SourceScope],
    conditions: &[String],
    predicate: &str,
    dialect: SqlDialect,
) -> String {
    let anchor = dialect.quote_identifier("__restriction_row");
    let column = dialect.quote_identifier("__row");
    let mut sql = format!("EXISTS (SELECT 1 FROM (VALUES (1)) AS {anchor}({column})");
    for ((join, scope), condition) in joins.iter().zip(scopes).zip(conditions) {
        sql.push_str(match join.kind {
            JoinKind::Inner => " INNER JOIN ",
            _ => " LEFT JOIN ",
        });
        sql.push_str(&scope.relation);
        sql.push_str(" AS ");
        sql.push_str(&dialect.quote_identifier(&scope.sql_alias));
        sql.push_str(" ON ");
        sql.push_str(condition);
        for reference in &scope.reference_joins {
            append_reference_join(&mut sql, reference, dialect);
        }
    }
    sql.push_str(" WHERE ");
    for scope in scopes {
        for separator in &scope.separator_predicates {
            sql.push_str(separator);
            sql.push_str(" AND ");
        }
    }
    sql.push_str(predicate);
    sql.push(')');
    sql
}

pub(super) fn wrap_restricted_relation(
    relation: &str,
    fields: &[QueryableField],
    predicate: &RestrictionPredicate,
    separators: &[String],
    dialect: SqlDialect,
) -> String {
    let alias = "__restricted";
    let mut seen = BTreeSet::new();
    let projection = fields
        .iter()
        .flat_map(|field| &field.columns)
        .filter(|column| seen.insert(column.physical_name.to_ascii_lowercase()))
        .map(|column| {
            format!(
                "{} AS {}",
                dialect.qualified_column(Some(alias), &column.physical_name),
                dialect.quote_identifier(&column.physical_name)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut sql = format!(
        "(SELECT {projection} FROM {relation} AS {}",
        dialect.quote_identifier(alias)
    );
    for join in &predicate.reference_joins {
        append_reference_join(&mut sql, join, dialect);
    }
    sql.push_str(" WHERE ");
    for separator in separators {
        sql.push_str(separator);
        sql.push_str(" AND ");
    }
    sql.push_str(&predicate.sql);
    sql.push(')');
    sql
}

pub(super) fn compile_source_free_branch(
    ast: &SelectAst<'_, '_>,
    order_terms: &[OrderTerm<'_, '_>],
    snapshot: &MetadataSnapshot,
    dialect: SqlDialect,
    widen: &BTreeSet<usize>,
    parameters: Parameters<'_>,
    storage_domain: bool,
) -> Result<CompiledBranch, QueryDiagnostic> {
    if !ast.joins.is_empty() {
        return Err(QueryDiagnostic::unpositioned(
            QueryDiagnosticKind::UnsupportedFeature,
            "JOIN requires FROM",
        ));
    }

    if let Some(key) = ast.group.first() {
        return Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(key.token),
            "GROUP BY requires FROM",
        ));
    }
    if ast.having.is_some() {
        return Err(QueryDiagnostic::unpositioned(
            QueryDiagnosticKind::UnsupportedFeature,
            "HAVING requires FROM",
        ));
    }
    if !order_terms.is_empty() {
        return Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(order_terms[0].token),
            "ORDER BY requires FROM for a source-free SELECT",
        ));
    }

    let mut projections = Vec::with_capacity(ast.projection.len());
    let mut exact_projection = true;
    let mut columns = Vec::with_capacity(ast.projection.len());
    let mut deferred_presentations = Vec::new();
    let mut labels = OutputLabelAllocator::new(dialect);
    for (index, projection) in ast.projection.iter().enumerate() {
        let (sql, default_label, kind) = match &projection.expression {
            Projection::TabularSection { path, .. } => {
                return Err(QueryDiagnostic::at(
                    QueryDiagnosticKind::UnsupportedFeature,
                    Some(path.last()),
                    "a tabular section can be projected only by the outermost statement",
                ));
            }
            Projection::Aggregate {
                token,
                kind: AggregateKind::Count,
                distinct: false,
                argument: AggregateArgument::All,
            } => (
                "COUNT(*)".to_owned(),
                token.lexeme.to_owned(),
                ColumnKind::Number {
                    precision: None,
                    scale: None,
                },
            ),
            Projection::Aggregate { token, .. } => {
                return Err(QueryDiagnostic::at(
                    QueryDiagnosticKind::UnsupportedFeature,
                    Some(token),
                    "aggregate field argument requires FROM",
                ));
            }
            Projection::Scalar(expression) => {
                let sql = compile_source_free_expression(
                    expression,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain,
                )?;
                let kind = source_free_expression_kind(expression, snapshot, parameters);
                if !has_exact_scalar_projection(expression, &kind) {
                    exact_projection = false;
                }
                (sql, format!("column{}", index + 1), kind)
            }
            Projection::Presentation {
                token,
                operation: PresentationOperation::Reference | PresentationOperation::String,
                argument: PresentationArgument::Literal(literal),
            } => (
                dialect.scalar_text(&compile_literal(literal, dialect)?),
                token.lexeme.to_owned(),
                ColumnKind::String { length: None },
            ),
            Projection::Presentation {
                token,
                operation: PresentationOperation::Reference | PresentationOperation::String,
                argument: PresentationArgument::Expression(expression),
            } if matches!(expression.as_ref(), Expression::MetadataValue { kind, .. }
                if kind_from_query_name(kind.lexeme) == Some(MetadataKind::Enumeration)) =>
            {
                let value = compile_source_free_expression(
                    expression,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain,
                )?;
                let kind = source_free_expression_kind(expression, snapshot, parameters);
                let (payload, _) = widen_reference(&value, &kind, Some(token), snapshot, dialect)?;
                deferred_presentations.push(columns.len());
                exact_projection = false;
                (
                    payload,
                    token.lexeme.to_owned(),
                    ColumnKind::Reference {
                        targets: Vec::new(),
                        runtime_typed: true,
                    },
                )
            }
            Projection::Presentation { token, .. } => {
                return Err(QueryDiagnostic::at(
                    QueryDiagnosticKind::UnsupportedFeature,
                    Some(token),
                    "reference presentation field requires FROM",
                ));
            }
            Projection::Field(reference) => {
                return Err(QueryDiagnostic::at(
                    QueryDiagnosticKind::UnsupportedFeature,
                    Some(reference.last()),
                    "field projection requires FROM",
                ));
            }
            Projection::All => {
                return Err(QueryDiagnostic::unpositioned(
                    QueryDiagnosticKind::UnsupportedFeature,
                    "wildcard projection requires FROM",
                ));
            }
        };
        let requested_label = projection
            .alias
            .map_or(default_label, |alias| alias.lexeme.to_owned());
        let (sql, kind) = if widen.contains(&columns.len()) {
            widen_reference(&sql, &kind, None, snapshot, dialect)?
        } else {
            (sql, kind)
        };
        let label = labels.allocate(&requested_label);
        projections.push(format!("{sql} AS {}", dialect.quote_identifier(&label)));
        columns.push(CompiledColumn::named(requested_label, label, kind));
    }
    let mut sql = dialect.select_prefix(ast.distinct, ast.top);
    sql.push_str(&projections.join(", "));
    // A statement without a source may still carry a condition; both
    // providers accept a `WHERE` with no `FROM`, and so does the platform.
    if let Some(filter) = &ast.filter {
        sql.push_str(" WHERE ");
        sql.push_str(&compile_source_free_predicate(
            filter,
            snapshot,
            dialect,
            parameters,
            storage_domain,
        )?);
    }
    dialect.append_limit(&mut sql, ast.top);
    Ok(CompiledBranch {
        logical_projection: exact_projection.then(|| {
            columns
                .iter()
                .enumerate()
                .map(|(column, value)| crate::query::LogicalResultColumn {
                    name: value.name.clone(),
                    value: crate::query::LogicalResultValue::Scalar { column },
                })
                .collect()
        }),
        sql,
        logical_columns: vec![1; columns.len()],
        logical_width: columns.len(),
        columns,
        deferred_presentations,
        order: Vec::new(),
        keyed_sql: None,
        sections: Vec::new(),
        service_columns: Vec::new(),
    })
}

/// Compiles a date argument of a source-free date function, checking that
/// its kind is a date.
fn compile_source_free_date(
    expression: &Expression<'_, '_>,
    token: &Token<'_>,
    position: &str,
    snapshot: &MetadataSnapshot,
    dialect: SqlDialect,
    parameters: Parameters<'_>,
    storage_domain: bool,
) -> Result<String, QueryDiagnostic> {
    let kind = source_free_expression_kind(expression, snapshot, parameters);
    if !is_date_operand_kind(&kind) {
        return Err(QueryDiagnostic::at(
            QueryDiagnosticKind::Syntax,
            Some(token),
            format!(
                "{} {position} argument must be a date expression",
                function_name(token)
            ),
        ));
    }
    // A value that is `NULL` states the type it stands for, or the server
    // has none to resolve the date function against.
    if kind == ColumnKind::Null {
        return Ok(dialect.typed_null(&derived_data_type(&ColumnKind::DateTime, dialect)));
    }
    compile_source_free_expression(expression, snapshot, dialect, parameters, storage_domain)
}

pub(super) fn compile_source_free_expression(
    expression: &Expression<'_, '_>,
    snapshot: &MetadataSnapshot,
    dialect: SqlDialect,
    parameters: Parameters<'_>,
    storage_domain: bool,
) -> Result<String, QueryDiagnostic> {
    match expression {
        Expression::Field(reference) => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(reference.last()),
            "field expression requires FROM",
        )),
        Expression::Literal(token) => compile_literal(token, dialect),
        Expression::DateTime { token, value } => {
            dialect.datetime_expression(*value, storage_domain, token)
        }
        Expression::BeginOfPeriod {
            token,
            value,
            period,
        } => {
            let value = compile_source_free_date(
                value,
                token,
                "first",
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            Ok(dialect.begin_of_period(&value, *period))
        }
        Expression::EndOfPeriod {
            token,
            value,
            period,
        } => {
            let value = compile_source_free_date(
                value,
                token,
                "first",
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            Ok(dialect.end_of_period(&value, *period))
        }
        Expression::DateAdd {
            token,
            value,
            period,
            count,
        } => {
            let value = compile_source_free_date(
                value,
                token,
                "first",
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            if !is_count_kind(&source_free_expression_kind(count, snapshot, parameters)) {
                return Err(count_diagnostic(token));
            }
            let count = compile_source_free_expression(
                count,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            Ok(dialect.date_add(&value, *period, &count))
        }
        Expression::DateDiff {
            token,
            from,
            to,
            period,
        } => {
            let from = compile_source_free_date(
                from,
                token,
                "first",
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            let to = compile_source_free_date(
                to,
                token,
                "second",
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            Ok(dialect.date_diff(&from, &to, *period, storage_domain))
        }
        Expression::DatePart { token, part, value } => {
            let value = compile_source_free_date(
                value,
                token,
                "first",
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            Ok(dialect.date_part(*part, &value, storage_domain))
        }
        Expression::MetadataValue {
            token,
            kind,
            object,
            value,
        } => compile_metadata_value(token, kind, object, value, snapshot, dialect),
        Expression::SystemValue { code, .. } => Ok(code.to_string()),
        Expression::Tuple { token, .. } => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(token),
            "a tuple is accepted only as the left side of В (ВЫБРАТЬ …)",
        )),
        Expression::Uuid { token, .. } => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(token),
            "UUID requires FROM",
        )),
        Expression::Refs { token, .. } => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(token),
            "REFS requires FROM",
        )),
        Expression::Between {
            value,
            low,
            high,
            negated,
            ..
        } => {
            let operand = |expression| {
                compile_source_free_expression(
                    expression,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain,
                )
            };
            let sql = format!(
                "({} BETWEEN {} AND {})",
                operand(value)?,
                operand(low)?,
                operand(high)?
            );
            Ok(if *negated {
                format!("(NOT {sql})")
            } else {
                sql
            })
        }
        Expression::ScalarFunction {
            token,
            function,
            arguments,
        } => {
            let mut compiled = Vec::with_capacity(arguments.len());
            for (index, argument) in arguments.iter().enumerate() {
                let kind = source_free_expression_kind(argument, snapshot, parameters);
                check_scalar_argument(
                    *function,
                    index,
                    operand_token(argument).unwrap_or(token),
                    &kind,
                )?;
                compiled.push(compile_source_free_expression(
                    argument,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain,
                )?);
            }
            Ok(dialect.scalar_function(*function, &compiled))
        }
        Expression::TypeLiteral { token, name } => {
            Ok(dialect.binary_literal(&type_literal_value(name, snapshot, token)?.encode()))
        }
        Expression::ValueType { token, argument } => {
            let sql = compile_source_free_expression(
                argument,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            let kind = source_free_expression_kind(argument, snapshot, parameters);
            if is_unbound_parameter(argument, &kind) {
                return Ok(dialect.binary_literal(&TypeValue::Null.encode()));
            }
            value_type_sql(
                &sql,
                &kind,
                !matches!(argument.as_ref(), Expression::Literal(_)),
                snapshot,
                dialect,
                token,
            )
        }
        Expression::Cast {
            token,
            target: CastTarget::Reference { .. },
            ..
        } => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(token),
            "CAST to a metadata type requires FROM",
        )),
        Expression::Cast {
            argument, target, ..
        } => {
            let inner = compile_source_free_expression(
                argument,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            Ok(dialect.cast_scalar(&inner, *target))
        }
        Expression::Unary { operator, value } => {
            let operator = match operator.kind {
                TokenKind::Keyword(Keyword::Not) => "NOT ",
                _ if operator.lexeme == "+" => "+",
                _ if operator.lexeme == "-" => "-",
                _ => {
                    return Err(QueryDiagnostic::at(
                        QueryDiagnosticKind::UnsupportedFeature,
                        Some(operator),
                        "unsupported unary operator",
                    ));
                }
            };
            Ok(format!(
                "({operator}{})",
                compile_source_free_expression(
                    value,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain
                )?
            ))
        }
        Expression::Binary {
            left: _,
            operator: _,
            right: _,
        } => compile_source_free_binary_expression(
            expression,
            snapshot,
            dialect,
            parameters,
            storage_domain,
        ),
        Expression::InList {
            token,
            value,
            items,
            negated,
            hierarchy,
        } => {
            if *hierarchy {
                return Err(QueryDiagnostic::at(
                    QueryDiagnosticKind::UnsupportedFeature,
                    Some(token),
                    "IN HIERARCHY requires FROM",
                ));
            }
            let value = compile_source_free_expression(
                value,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            let items = items
                .iter()
                .map(|item| {
                    compile_source_free_expression(
                        item,
                        snapshot,
                        dialect,
                        parameters,
                        storage_domain,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            let sql = format!("({value} IN ({}))", items.join(", "));
            Ok(if *negated {
                format!("(NOT {sql})")
            } else {
                sql
            })
        }
        Expression::InQuery { token, .. } => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(token),
            "IN subquery requires FROM",
        )),
        Expression::IsNull { value, negated } => Ok(format!(
            "({} IS {}NULL)",
            compile_source_free_expression(value, snapshot, dialect, parameters, storage_domain)?,
            if *negated { "NOT " } else { "" }
        )),
        Expression::Parameter(token) => match parameters.lookup(token)? {
            Some(value) => render_scalar_parameter(value, token, dialect, storage_domain),
            None => Ok("NULL".to_owned()),
        },
        Expression::Case {
            subject,
            branches,
            otherwise,
            ..
        } => compile_case(
            subject.as_deref(),
            branches,
            otherwise.as_deref(),
            snapshot,
            dialect,
            |part| match part {
                CasePart::Condition {
                    subject: Some(subject),
                    when,
                    ..
                } => Ok((
                    format!(
                        "({} = {})",
                        compile_source_free_expression(
                            subject,
                            snapshot,
                            dialect,
                            parameters,
                            storage_domain,
                        )?,
                        compile_source_free_expression(
                            when,
                            snapshot,
                            dialect,
                            parameters,
                            storage_domain,
                        )?,
                    ),
                    ColumnKind::Boolean,
                )),
                CasePart::Condition { when, .. } => Ok((
                    compile_source_free_predicate(
                        when,
                        snapshot,
                        dialect,
                        parameters,
                        storage_domain,
                    )?,
                    ColumnKind::Boolean,
                )),
                CasePart::Value(expression) => Ok((
                    compile_source_free_expression(
                        expression,
                        snapshot,
                        dialect,
                        parameters,
                        storage_domain,
                    )?,
                    source_free_expression_kind(expression, snapshot, parameters),
                )),
            },
        )
        .map(|(sql, _)| sql),
        Expression::IsNullFunction {
            token,
            value,
            fallback,
        } => {
            let mut operands = [
                Operand {
                    token,
                    sql: compile_source_free_expression(
                        value,
                        snapshot,
                        dialect,
                        parameters,
                        storage_domain,
                    )?,
                    kind: source_free_expression_kind(value, snapshot, parameters),
                },
                Operand {
                    token,
                    sql: compile_source_free_expression(
                        fallback,
                        snapshot,
                        dialect,
                        parameters,
                        storage_domain,
                    )?,
                    kind: source_free_expression_kind(fallback, snapshot, parameters),
                },
            ];
            render_coalesce(&mut operands, snapshot, dialect).map(|(sql, _)| sql)
        }
        Expression::Like { token, .. } => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(token),
            "LIKE is supported only in predicate positions",
        )),
        Expression::Aggregate { token, .. } => Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(token),
            "aggregate field argument requires FROM",
        )),
    }
}

/// The source-free counterpart of `compile_predicate`: boolean literals and
/// boolean-valued expressions become comparisons on MSSQL.
fn compile_source_free_predicate(
    expression: &Expression<'_, '_>,
    snapshot: &MetadataSnapshot,
    dialect: SqlDialect,
    parameters: Parameters<'_>,
    storage_domain: bool,
) -> Result<String, QueryDiagnostic> {
    match expression {
        Expression::Literal(token) => match token.kind {
            TokenKind::Keyword(Keyword::True) => Ok(dialect.boolean_literal_predicate(true)),
            TokenKind::Keyword(Keyword::False) => Ok(dialect.boolean_literal_predicate(false)),
            _ => compile_source_free_expression(
                expression,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            ),
        },
        Expression::Cast {
            target: CastTarget::Boolean,
            ..
        }
        | Expression::Case { .. }
        | Expression::IsNullFunction { .. }
        | Expression::Parameter(_) => {
            let sql = compile_source_free_expression(
                expression,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            Ok(
                if source_free_expression_kind(expression, snapshot, parameters)
                    == ColumnKind::Boolean
                {
                    dialect.boolean_predicate(&sql)
                } else {
                    sql
                },
            )
        }
        Expression::Like {
            token,
            value,
            pattern,
            escape,
            negated,
        } => {
            for operand in [value.as_ref(), pattern.as_ref()]
                .into_iter()
                .chain(escape.as_deref())
            {
                check_like_operand(
                    token,
                    &source_free_expression_kind(operand, snapshot, parameters),
                )?;
            }
            let escape = escape
                .as_ref()
                .map(|escape| {
                    compile_source_free_expression(
                        escape,
                        snapshot,
                        dialect,
                        parameters,
                        storage_domain,
                    )
                })
                .transpose()?;
            Ok(render_like(
                &compile_source_free_expression(
                    value,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain,
                )?,
                &compile_source_free_expression(
                    pattern,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain,
                )?,
                escape.as_deref(),
                *negated,
            ))
        }
        Expression::Unary { operator, value }
            if operator.kind == TokenKind::Keyword(Keyword::Not) =>
        {
            Ok(format!(
                "(NOT {})",
                compile_source_free_predicate(
                    value,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain
                )?
            ))
        }
        Expression::Binary { operator, .. }
            if matches!(
                operator.kind,
                TokenKind::Keyword(Keyword::And | Keyword::Or)
            ) =>
        {
            let (left, terms) = if dialect == SqlDialect::Postgres {
                // Keep comparisons intact so their scalar equality policy is
                // applied even at the left edge of a long conjunction.
                let mut leftmost = expression;
                let mut terms = Vec::new();
                while let Expression::Binary {
                    left,
                    operator,
                    right,
                } = leftmost
                    && matches!(
                        operator.kind,
                        TokenKind::Keyword(Keyword::And | Keyword::Or)
                    )
                {
                    terms.push((*operator, right.as_ref()));
                    leftmost = left.as_ref();
                }
                terms.reverse();
                (leftmost, terms)
            } else {
                left_binary_spine(expression)
            };
            let mut sql = "(".repeat(terms.len());
            sql.push_str(&compile_source_free_predicate(
                left,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?);
            for (operator, right) in terms {
                sql.push(' ');
                sql.push_str(binary_operator_sql(operator)?);
                sql.push(' ');
                sql.push_str(&compile_source_free_predicate(
                    right,
                    snapshot,
                    dialect,
                    parameters,
                    storage_domain,
                )?);
                sql.push(')');
            }
            Ok(sql)
        }
        _ => compile_source_free_expression(
            expression,
            snapshot,
            dialect,
            parameters,
            storage_domain,
        ),
    }
}

fn compile_source_free_binary_expression(
    expression: &Expression<'_, '_>,
    snapshot: &MetadataSnapshot,
    dialect: SqlDialect,
    parameters: Parameters<'_>,
    storage_domain: bool,
) -> Result<String, QueryDiagnostic> {
    if dialect == SqlDialect::Postgres
        && let Expression::Binary { operator, .. } = expression
        && matches!(
            operator.kind,
            TokenKind::Keyword(Keyword::And | Keyword::Or)
        )
    {
        return compile_source_free_predicate(
            expression,
            snapshot,
            dialect,
            parameters,
            storage_domain,
        );
    }
    if let Some((left, right)) = postgres_string_equality_operands(expression, dialect) {
        let left_kind = source_free_expression_kind(left, snapshot, parameters);
        let right_kind = source_free_expression_kind(right, snapshot, parameters);
        if let Some(equality) = ScalarStringEquality::for_kinds(&left_kind, &right_kind) {
            let left = compile_source_free_expression(
                left,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            let right = compile_source_free_expression(
                right,
                snapshot,
                dialect,
                parameters,
                storage_domain,
            )?;
            return Ok(render_scalar_string_equality(equality, &left, &right));
        }
    }
    let (left, terms) = left_binary_spine(expression);
    let mut sql = "(".repeat(terms.len());
    sql.push_str(&compile_source_free_expression(
        left,
        snapshot,
        dialect,
        parameters,
        storage_domain,
    )?);
    for (operator, right) in terms {
        sql.push(' ');
        sql.push_str(binary_operator_sql(operator)?);
        sql.push(' ');
        sql.push_str(&compile_source_free_expression(
            right,
            snapshot,
            dialect,
            parameters,
            storage_domain,
        )?);
        sql.push(')');
    }
    Ok(sql)
}

/// `ПустаяСсылка` / `EmptyRef`: the 16-byte zero reference of an object.
pub(super) fn is_empty_reference_name(name: &str) -> bool {
    names_equal(name, "ПустаяСсылка") || names_equal(name, "EmptyRef")
}

/// Metadata kinds whose objects have a reference table.
pub(super) fn has_reference_table(kind: MetadataKind) -> bool {
    matches!(
        kind,
        MetadataKind::Catalog
            | MetadataKind::Document
            | MetadataKind::Enumeration
            | MetadataKind::ChartOfCharacteristicTypes
            | MetadataKind::ChartOfAccounts
            | MetadataKind::ChartOfCalculationTypes
            | MetadataKind::ExchangePlan
            | MetadataKind::BusinessProcess
            | MetadataKind::Task
    )
}

/// Distinguish a stored reference from an identifier that requires a row lookup.
pub(super) enum MetadataValue {
    /// Physical RRRef bytes of an enumeration member or empty reference.
    Literal([u8; 16]),
    /// Object and predefined identifier for the reference subquery.
    Lookup(ObjectId, [u8; 16]),
}

/// Resolve the same VALUE operand for SQL generation and offline estimation.
pub(super) fn resolve_metadata_value(
    kind_token: &Token<'_>,
    object_token: &Token<'_>,
    value_token: &Token<'_>,
    snapshot: &MetadataSnapshot,
) -> Result<MetadataValue, QueryDiagnostic> {
    let kind = kind_from_query_name(kind_token.lexeme).ok_or_else(|| {
        QueryDiagnostic::at(
            QueryDiagnosticKind::UnknownObject,
            Some(kind_token),
            format!("unknown VALUE metadata kind {:?}", kind_token.lexeme),
        )
    })?;
    if is_empty_reference_name(value_token.lexeme) {
        if !has_reference_table(kind) {
            return Err(QueryDiagnostic::at(
                QueryDiagnosticKind::UnsupportedFeature,
                Some(kind_token),
                format!("{} has no empty reference", kind.as_str()),
            ));
        }
        snapshot
            .object_id(kind, object_token.lexeme)
            .map_err(|error| {
                QueryDiagnostic::lookup(
                    object_token,
                    error.clone(),
                    format!(
                        "VALUE object {}.{:?} could not be resolved: {error}",
                        kind.as_str(),
                        object_token.lexeme
                    ),
                )
            })?;
        return Ok(MetadataValue::Literal([0; 16]));
    }
    // A chart of accounts keeps its predefined accounts the way a catalog
    // does: by `_PredefinedID` in its own table. The other charts keep
    // theirs in resources not decoded yet.
    if !matches!(
        kind,
        MetadataKind::Catalog
            | MetadataKind::Enumeration
            | MetadataKind::ChartOfAccounts
            | MetadataKind::ChartOfCharacteristicTypes
    ) {
        return Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(kind_token),
            "VALUE supports catalogs, enumerations, charts of accounts and charts of characteristic types only",
        ));
    }
    let object_id = snapshot
        .object_id(kind, object_token.lexeme)
        .map_err(|error| {
            QueryDiagnostic::lookup(
                object_token,
                error.clone(),
                format!(
                    "VALUE object {}.{:?} could not be resolved: {error}",
                    kind.as_str(),
                    object_token.lexeme
                ),
            )
        })?;
    let value = snapshot
        .predefined_value(object_id, value_token.lexeme)
        .map_err(|error| {
            QueryDiagnostic::lookup(
                value_token,
                error.clone(),
                format!(
                    "VALUE {:?}.{:?}.{:?} could not be resolved: {error}",
                    kind_token.lexeme, object_token.lexeme, value_token.lexeme
                ),
            )
        })?;
    // Only enumeration members store the metadata GUID as the row identifier.
    let bytes = value.guid.to_1c_bytes();
    Ok(if kind == MetadataKind::Enumeration {
        MetadataValue::Literal(bytes)
    } else {
        MetadataValue::Lookup(object_id, bytes)
    })
}

/// Render a reference literal or select the row with the matching predefined ID.
pub(super) fn compile_metadata_value(
    token: &Token<'_>,
    kind_token: &Token<'_>,
    object_token: &Token<'_>,
    value_token: &Token<'_>,
    snapshot: &MetadataSnapshot,
    dialect: SqlDialect,
) -> Result<String, QueryDiagnostic> {
    let (object_id, bytes) =
        match resolve_metadata_value(kind_token, object_token, value_token, snapshot)? {
            MetadataValue::Literal(bytes) => return Ok(dialect.binary_literal(&bytes)),
            MetadataValue::Lookup(id, bytes) => (id, bytes),
        };
    // A predefined ID is a lookup key, not the physical reference.
    let literal = dialect.binary_literal(&bytes);
    let object = snapshot.object_by_id(object_id).ok_or_else(|| {
        QueryDiagnostic::at(
            QueryDiagnosticKind::Metadata,
            Some(token),
            "VALUE catalog object disappeared from metadata index",
        )
    })?;
    let physical_table = object.physical_table.as_deref().ok_or_else(|| {
        QueryDiagnostic::at(
            QueryDiagnosticKind::Metadata,
            Some(object_token),
            "VALUE catalog has no physical table",
        )
    })?;
    let table = snapshot.live_table(physical_table).ok_or_else(|| {
        QueryDiagnostic::at(
            QueryDiagnosticKind::NotLive,
            Some(object_token),
            "VALUE catalog table is not live",
        )
    })?;
    let id = table
        .columns
        .iter()
        .find(|column| names_equal(&column.name, "_IDRRef"))
        .ok_or_else(|| {
            QueryDiagnostic::at(
                QueryDiagnosticKind::Metadata,
                Some(object_token),
                "VALUE catalog has no _IDRRef column",
            )
        })?;
    let predefined = table
        .columns
        .iter()
        .find(|column| names_equal(&column.name, "_PredefinedID"))
        .ok_or_else(|| {
            QueryDiagnostic::at(
                QueryDiagnosticKind::Metadata,
                Some(object_token),
                "VALUE catalog has no _PredefinedID column",
            )
        })?;
    let alias = "__open_sdbl_value";
    Ok(format!(
        "(SELECT {} FROM {} AS {} WHERE ({} = {literal}))",
        dialect.qualified_column(Some(alias), &id.name),
        dialect.quote_identifier(&table.name),
        dialect.quote_identifier(alias),
        dialect.qualified_column(Some(alias), &predefined.name),
    ))
}

/// Whether a projection yields an aggregated value: an aggregate call or a
/// scalar expression containing one.
pub(super) fn projection_is_aggregated(projection: &Projection<'_, '_>) -> bool {
    match projection {
        Projection::Aggregate { .. } => true,
        Projection::Scalar(expression) => contains_aggregate(expression),
        // Presenting an aggregate aggregates the branch: the platform
        // answers `ПРЕДСТАВЛЕНИЕ(МАКСИМУМ(Т.Клиент))` with the
        // presentation of the greatest reference, measured on 8.3.27.
        Projection::Presentation {
            argument: PresentationArgument::Expression(expression),
            ..
        } => contains_aggregate(expression),
        Projection::All
        | Projection::Field(_)
        | Projection::Presentation { .. }
        | Projection::TabularSection { .. } => false,
    }
}

/// Whether an expression contains an aggregate call anywhere.
/// Whether an expression reads a field of a source. A projection that
/// reads none is a constant of the row set, which the platform allows in a
/// grouped statement without listing it among the grouping keys.
pub(super) fn references_a_field(expression: &Expression<'_, '_>) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        if matches!(expression, Expression::Field(_)) {
            return true;
        }
        pending.extend(expression_children(expression));
    }
    false
}

pub(super) fn contains_aggregate(expression: &Expression<'_, '_>) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        match expression {
            Expression::Aggregate { .. } => return true,
            Expression::Field(_)
            | Expression::Literal(_)
            | Expression::Parameter(_)
            | Expression::DateTime { .. }
            | Expression::MetadataValue { .. }
            | Expression::SystemValue { .. }
            | Expression::TypeLiteral { .. }
            | Expression::Uuid { .. } => {}
            Expression::Tuple { items, .. } => pending.extend(items),
            Expression::ScalarFunction { arguments, .. } => pending.extend(arguments),
            Expression::Between {
                value, low, high, ..
            } => {
                pending.push(value);
                pending.push(low);
                pending.push(high);
            }
            Expression::BeginOfPeriod { value, .. }
            | Expression::EndOfPeriod { value, .. }
            | Expression::DatePart { value, .. }
            | Expression::Refs { value, .. }
            | Expression::ValueType {
                argument: value, ..
            }
            | Expression::Unary { value, .. }
            | Expression::IsNull { value, .. }
            | Expression::Cast {
                argument: value, ..
            } => pending.push(value),
            Expression::DateAdd { value, count, .. } => {
                pending.push(value);
                pending.push(count);
            }
            Expression::DateDiff { from, to, .. } => {
                pending.push(from);
                pending.push(to);
            }
            Expression::Binary { left, right, .. } => {
                pending.push(left);
                pending.push(right);
            }
            Expression::InList { value, items, .. } => {
                pending.push(value);
                pending.extend(items.iter());
            }
            Expression::InQuery { value, .. } => pending.push(value),
            Expression::Case {
                branches,
                otherwise,
                ..
            } => {
                pending.extend(otherwise.as_deref());
                for branch in branches {
                    pending.push(&branch.when);
                    pending.push(&branch.then);
                }
            }
            Expression::IsNullFunction {
                value, fallback, ..
            } => {
                pending.push(value);
                pending.push(fallback);
            }
            Expression::Like {
                value,
                pattern,
                escape,
                ..
            } => {
                pending.push(value);
                pending.push(pattern);
                pending.extend(escape.as_deref());
            }
        }
    }
    false
}

/// Without `GROUP BY`, a branch projects either only aggregated values or
/// none; grouped branches are validated against their keys later.
pub(super) fn validate_aggregate_projection(
    ast: &SelectAst<'_, '_>,
) -> Result<(), QueryDiagnostic> {
    if !ast.group.is_empty() {
        if let Some(projection) = ast
            .projection
            .iter()
            .find(|projection| matches!(projection.expression, Projection::All))
        {
            return Err(QueryDiagnostic::at(
                QueryDiagnosticKind::UnsupportedFeature,
                projection.alias,
                "'*' cannot be combined with GROUP BY",
            ));
        }
        return Ok(());
    }
    let aggregated = ast
        .projection
        .iter()
        .find(|projection| projection_is_aggregated(&projection.expression));
    if let Some(aggregated) = aggregated
        && let Some(plain) = ast.projection.iter().find(|projection| {
            if projection_is_aggregated(&projection.expression) {
                return false;
            }
            // A projection that reads no field is a constant of the row
            // set; the platform answers it beside an aggregate.
            !matches!(&projection.expression, Projection::Scalar(expression)
                if !references_a_field(expression))
        })
    {
        let token = projection_token(&plain.expression)
            .or_else(|| projection_token(&aggregated.expression));
        return Err(QueryDiagnostic::at_or_unpositioned(
            QueryDiagnosticKind::UnsupportedFeature,
            token,
            "aggregates cannot be mixed with non-aggregate projections without GROUP BY",
        ));
    }
    Ok(())
}

/// A token positioning diagnostics about a projection.
pub(super) fn projection_token<'tokens, 'source>(
    projection: &Projection<'tokens, 'source>,
) -> Option<&'tokens Token<'source>> {
    match projection {
        Projection::All => None,
        Projection::TabularSection { path, .. } => Some(path.last()),
        Projection::Field(reference) => Some(reference.last()),
        Projection::Scalar(expression) => operand_token(expression),
        Projection::Aggregate { token, .. } | Projection::Presentation { token, .. } => Some(token),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ReferencePresentationTargets {
    Scalar,
    Static(Vec<(ObjectId, u32)>),
    Deferred,
}

pub(super) fn presentation_targets(
    snapshot: &MetadataSnapshot,
    owner: ObjectId,
    field: &QueryableField,
    token: &Token<'_>,
) -> Result<ReferencePresentationTargets, QueryDiagnostic> {
    if names_equal(&field.schema_name, "ID") {
        let object = snapshot.object_by_id(owner).ok_or_else(|| {
            QueryDiagnostic::at(
                QueryDiagnosticKind::Metadata,
                Some(token),
                "reference owner was not resolved",
            )
        })?;
        return Ok(ReferencePresentationTargets::Static(vec![(
            owner,
            object.number.unwrap_or_default(),
        )]));
    }
    if field.reference_targets.is_empty() {
        return Ok(ReferencePresentationTargets::Scalar);
    }
    if field.reference_targets.iter().any(String::is_empty) {
        let derived_payload = matches!(
            field.columns.as_slice(),
            [column] if matches!(
                column.kind,
                ColumnKind::Reference {
                    runtime_typed: true,
                    ..
                }
            )
        );
        if !derived_payload {
            let _ = reference_column(field, token)?;
            let _ = reference_type_column(field, token)?;
        }
        return Ok(ReferencePresentationTargets::Deferred);
    }
    let mut targets = Vec::new();
    for target in &field.reference_targets {
        let physical = format!("_{}", target.strip_prefix('_').unwrap_or(target));
        let matches = snapshot
            .objects()
            .iter()
            .filter(|object| {
                object
                    .physical_table
                    .as_deref()
                    .is_some_and(|table| names_equal(table, &physical))
            })
            .collect::<Vec<_>>();
        let object = match matches.as_slice() {
            [object] => *object,
            [] => {
                return Err(QueryDiagnostic::at(
                    QueryDiagnosticKind::UnknownObject,
                    Some(token),
                    format!("reference target {physical:?} was not resolved"),
                ));
            }
            _ => {
                return Err(QueryDiagnostic::at(
                    QueryDiagnosticKind::AmbiguousObject,
                    Some(token),
                    format!("reference target {physical:?} is ambiguous"),
                ));
            }
        };
        let id = ObjectId::from(&object.guid);
        if !targets.iter().any(|(candidate, _)| *candidate == id) {
            targets.push((id, object.number.unwrap_or_default()));
        }
    }
    Ok(ReferencePresentationTargets::Static(targets))
}

pub(super) fn compile_deferred_reference_presentation(
    source_alias: &str,
    field: &QueryableField,
    token: &Token<'_>,
    dialect: SqlDialect,
) -> Result<String, QueryDiagnostic> {
    // A derived runtime-typed column already carries the payload.
    if let [column] = field.columns.as_slice()
        && matches!(
            column.kind,
            ColumnKind::Reference {
                runtime_typed: true,
                ..
            }
        )
    {
        return Ok(dialect.qualified_column(Some(source_alias), &column.physical_name));
    }
    let reference = reference_column(field, token)?;
    let type_column = reference_type_column(field, token)?;
    Ok(dialect.reference_payload(
        &dialect.qualified_column(Some(source_alias), &type_column.physical_name),
        &dialect.qualified_column(Some(source_alias), &reference.physical_name),
    ))
}

pub(super) fn wrap_reference_presentation(
    source_alias: &str,
    reference_column: &str,
    type_column: Option<&str>,
    variants: &[(u32, String)],
    dialect: SqlDialect,
) -> String {
    let reference = dialect.qualified_column(Some(source_alias), reference_column);
    if variants.len() == 1 {
        return format!(
            "CASE WHEN {reference} IS NULL THEN {} ELSE {} END",
            dialect.string_literal(""),
            variants[0].1
        );
    }
    let type_column = type_column.expect("multiple reference targets have RTRef");
    let type_value = dialect.qualified_column(Some(source_alias), type_column);
    let empty = dialect.string_literal("");
    let mut sql = format!("CASE WHEN {reference} IS NULL THEN {empty}");
    for (number, expression) in variants {
        use std::fmt::Write as _;
        write!(
            sql,
            " WHEN {type_value} = {} THEN {expression}",
            dialect.binary_u32(*number)
        )
        .expect("writing to String cannot fail");
    }
    sql.push_str(&format!(" ELSE {empty} END"));
    sql
}

pub(super) struct CompiledSourceRelation {
    pub(super) sql: String,
    pub(super) fields: Arc<[QueryableField]>,
    /// Set for an aggregating register table, whose relation is narrowed to
    /// the dimensions the statement resolves against it.
    pub(super) aggregate: Option<AggregateSource>,
    /// Data-separator predicates the caller places around the relation,
    /// already qualified with the source alias; empty when the relation
    /// filters its branches itself.
    pub(super) separators: Vec<String>,
}

/// A live table rendered as a relation plus the separator predicates that
/// still have to be placed by the caller.
pub(super) struct LiveRelation {
    pub(super) sql: String,
    pub(super) separators: Vec<String>,
}

/// Renders the relation of a live table: the quoted table, or a `UNION ALL`
/// of the base and extension tables. Data-separator predicates are placed
/// inside each `UNION ALL` branch that declares the column and otherwise
/// returned for `alias`; `token` positions their diagnostics, and `None`
/// (a presentation batch, which reads by primary reference) skips them.
pub(super) fn compile_live_relation(
    snapshot: &MetadataSnapshot,
    catalog: &CompilationCatalog<'_>,
    canonical: &LiveTable,
    fields: &[QueryableField],
    alias: &str,
    token: Option<&Token<'_>>,
    dialect: SqlDialect,
) -> Result<LiveRelation, QueryDiagnostic> {
    let canonical_name = extension_table_base(&canonical.name).unwrap_or(&canonical.name);
    let mut tables = snapshot
        .live_table(canonical_name)
        .into_iter()
        .chain(snapshot.extension_live_tables(canonical_name))
        .collect::<Vec<_>>();
    tables.sort_by_key(|table| table.name.to_ascii_lowercase());
    if tables.len() == 1 {
        let separators = match token {
            Some(token) => separator_predicates(catalog, tables[0], alias, token, dialect)?,
            None => Vec::new(),
        };
        return Ok(LiveRelation {
            sql: dialect.quote_identifier(&tables[0].name),
            separators,
        });
    }

    let mut seen = BTreeSet::new();
    let columns = fields
        .iter()
        .flat_map(|field| &field.columns)
        .filter(|column| seen.insert(column.physical_name.to_ascii_lowercase()))
        .collect::<Vec<_>>();
    let mut branches = Vec::with_capacity(tables.len());
    for table in tables {
        let separators = match token {
            Some(token) => separator_predicates(catalog, table, &table.name, token, dialect)?,
            None => Vec::new(),
        };
        branches.push(compile_extension_branch(
            table,
            &columns,
            &separators,
            dialect,
        ));
    }
    Ok(LiveRelation {
        sql: format!("({})", branches.join(" UNION ALL ")),
        separators: Vec::new(),
    })
}

fn compile_extension_branch(
    table: &LiveTable,
    columns: &[&QueryableColumn],
    separators: &[String],
    dialect: SqlDialect,
) -> String {
    {
        {
            let projection = columns
                .iter()
                .map(|column| {
                    let value = table
                        .columns
                        .iter()
                        .find(|candidate| names_equal(&candidate.name, &column.physical_name))
                        .map_or_else(
                            || "NULL".to_owned(),
                            |candidate| dialect.quote_identifier(&candidate.name),
                        );
                    format!(
                        "{value} AS {}",
                        dialect.quote_identifier(&column.physical_name)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let mut sql = format!(
                "SELECT {projection} FROM {}",
                dialect.quote_identifier(&table.name)
            );
            if !separators.is_empty() {
                sql.push_str(" WHERE ");
                sql.push_str(&separators.join(" AND "));
            }
            sql
        }
    }
}

fn extension_table_base(candidate: &str) -> Option<&str> {
    let position = candidate.rfind(['X', 'x'])?;
    let (prefix, suffix) = candidate.split_at(position);
    let number = &suffix[1..];
    prefix
        .as_bytes()
        .last()
        .is_some_and(u8::is_ascii_digit)
        .then_some(())
        .filter(|()| number.bytes().all(|digit| digit.is_ascii_digit()))
        .map(|()| prefix)
}

/// Resolve the exact storage columns used by the register ranking window.
pub(super) fn slice_columns<'a>(
    slice: &crate::query::core::ast::SliceAst<'_, '_>,
    snapshot: &MetadataSnapshot,
    object: &MetadataObject,
    fields: &'a [QueryableField],
) -> Result<(&'a str, Vec<&'a str>), QueryDiagnostic> {
    // Every slice orders the input by the stored period.
    let period = fields
        .iter()
        .find(|field| names_equal(&field.schema_name, "Period"))
        .ok_or_else(|| {
            QueryDiagnostic::at(
                QueryDiagnosticKind::NotLive,
                Some(slice.token),
                format!("{} requires a live Period field", slice.kind.name()),
            )
        })?;
    let period_column = single_column(period, slice.token)?;

    // Config dimensions and data separators define each independent partition.
    let physical_table = object
        .physical_table
        .as_deref()
        .expect("a live information register has a physical table");
    let owned_fields = snapshot
        .fields()
        .iter()
        .filter(|field| {
            field
                .owner_tables
                .iter()
                .any(|owner| names_equal(owner, physical_table))
        })
        .collect::<Vec<_>>();
    if !owned_fields.is_empty() && owned_fields.iter().all(|field| field.purpose.is_none()) {
        return Err(QueryDiagnostic::at(
            QueryDiagnosticKind::Metadata,
            Some(slice.token),
            format!(
                "{} dimension roles are unavailable in Config metadata",
                slice.kind.name()
            ),
        ));
    }

    // Composite dimensions contribute each storage member exactly once.
    let mut partition_names = BTreeSet::new();
    let mut partition_columns = Vec::new();
    for metadata_field in owned_fields.iter().filter(|field| {
        field.data_separator
            || field.purpose == Some(ConfigFieldPurpose::InformationRegisterDimension)
    }) {
        let schema_name = format!("Fld{}", metadata_field.number);
        let field = fields
            .iter()
            .find(|field| names_equal(&field.schema_name, &schema_name))
            .ok_or_else(|| {
                QueryDiagnostic::at(
                    QueryDiagnosticKind::NotLive,
                    Some(slice.token),
                    format!(
                        "{} dimension {:?} has no live physical representation",
                        slice.kind.name(),
                        metadata_field.name.as_deref().unwrap_or(&schema_name)
                    ),
                )
            })?;
        for column in &field.columns {
            if partition_names.insert(column.physical_name.to_lowercase()) {
                partition_columns.push(column.physical_name.as_str());
            }
        }
    }

    Ok((&period_column.physical_name, partition_columns))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compile_source_relation(
    source: &SourceAst<'_, '_>,
    snapshot: &MetadataSnapshot,
    catalog: &CompilationCatalog<'_>,
    object: &MetadataObject,
    live_table: &LiveTable,
    fields: &[QueryableField],
    alias: &str,
    restriction: Option<&SourceRestriction<'_>>,
    dialect: SqlDialect,
) -> Result<CompiledSourceRelation, QueryDiagnostic> {
    if let Some(accumulation) = &source.accumulation {
        return compile_accumulation_relation(
            source,
            accumulation,
            snapshot,
            catalog,
            object,
            live_table,
            fields,
            restriction,
            dialect,
        );
    }
    let Some(slice) = &source.slice else {
        return match restriction {
            Some(restriction) => {
                let relation = compile_live_relation(
                    snapshot,
                    catalog,
                    live_table,
                    fields,
                    "__restricted",
                    Some(source.object),
                    dialect,
                )?;
                let predicate = compile_restriction_predicate(
                    restriction,
                    snapshot,
                    catalog,
                    object,
                    source.object.lexeme,
                    fields,
                    "__restricted",
                    dialect,
                )?;
                Ok(CompiledSourceRelation {
                    aggregate: None,
                    sql: wrap_restricted_relation(
                        &relation.sql,
                        fields,
                        &predicate,
                        &relation.separators,
                        dialect,
                    ),
                    fields: fields.to_vec().into(),
                    separators: Vec::new(),
                })
            }
            None => {
                let relation = compile_live_relation(
                    snapshot,
                    catalog,
                    live_table,
                    fields,
                    alias,
                    Some(source.object),
                    dialect,
                )?;
                Ok(CompiledSourceRelation {
                    aggregate: None,
                    sql: relation.sql,
                    fields: fields.to_vec().into(),
                    separators: relation.separators,
                })
            }
        };
    };
    if object.kind != Some(MetadataKind::InformationRegister) {
        return Err(QueryDiagnostic::at(
            QueryDiagnosticKind::UnsupportedFeature,
            Some(slice.token),
            format!(
                "{} is supported only for information registers",
                slice.kind.name()
            ),
        ));
    }
    // Use the same physical partition and ordering columns as plan capture.
    let (period_column, dimensions) = slice_columns(slice, snapshot, object, fields)?;
    let partition_columns = dimensions
        .into_iter()
        .map(|name| dialect.qualified_column(Some("__slice_base"), name))
        .collect::<Vec<_>>();
    let period_bound = slice
        .period
        .as_ref()
        .map(|expression| match expression {
            Expression::Literal(token) => compile_literal(token, dialect),
            Expression::DateTime { .. }
            | Expression::BeginOfPeriod { .. }
            | Expression::EndOfPeriod { .. }
            | Expression::DateAdd { .. }
            | Expression::Parameter(_) => {
                compile_constant_date_expression(expression, catalog.parameters(), dialect)
            }
            _ => Err(QueryDiagnostic::at(
                QueryDiagnosticKind::UnsupportedFeature,
                Some(slice.token),
                format!("{} period must be a scalar literal", slice.kind.name()),
            )),
        })
        .transpose()?;
    let virtual_condition = if let Some(condition) = &slice.condition {
        let mut condition_context = CompilationContext {
            snapshot,
            catalog,
            sources: vec![SourceScope {
                object: ObjectId::from(&object.guid),
                table_part: None,
                fields: fields.to_vec().into(),
                relation: String::new(),
                sql_alias: "__slice_base".to_owned(),
                object_name: source.object.lexeme.to_owned(),
                source_alias: Some("__slice_base".to_owned()),
                identity_is_base: true,
                reference_joins: Vec::new(),
                separator_predicates: Vec::new(),
                constants: None,
                aggregate: None,
                used_fields: RefCell::new(BTreeSet::new()),
                plain_storage: false,
                current_table: false,
            }],
            dialect,
            aggregates_allowed: false,
            compiling_join_condition: false,
            dereference_in_join: false,
            source_elements: vec![0],
            section_aliases: std::cell::Cell::new(0),
            usage: std::cell::Cell::new(FieldUsage::Expression),
            local_sources: 1,
        };
        let sql = compile_predicate(condition, &mut condition_context)?;
        if !condition_context.sources[0].reference_joins.is_empty() {
            return Err(QueryDiagnostic::at(
                QueryDiagnosticKind::UnsupportedFeature,
                Some(slice.token),
                format!(
                    "{} condition supports direct fields only",
                    slice.kind.name()
                ),
            ));
        }
        Some(sql)
    } else {
        None
    };

    let qualified_period = dialect.qualified_column(Some("__slice_base"), period_column);
    let mut predicates =
        separator_predicates(catalog, live_table, "__slice_base", slice.token, dialect)?;
    if let Some(period_bound) = period_bound {
        predicates.push(format!(
            "({qualified_period} {} {period_bound})",
            slice.kind.period_operator()
        ));
    }
    if let Some(condition) = virtual_condition {
        predicates.push(condition);
    }
    if let Some(restriction) = restriction {
        let predicate = compile_restriction_predicate(
            restriction,
            snapshot,
            catalog,
            object,
            source.object.lexeme,
            fields,
            "__slice_base",
            dialect,
        )?;
        if !predicate.reference_joins.is_empty() {
            return Err(QueryDiagnostic::unpositioned(
                QueryDiagnosticKind::UnsupportedFeature,
                format!(
                    "{} condition supports direct fields only",
                    slice.kind.name()
                ),
            )
            .into_restriction(&restriction.label));
        }
        predicates.push(predicate.sql);
    }
    let partition = if partition_columns.is_empty() {
        String::new()
    } else {
        format!("PARTITION BY {} ", partition_columns.join(", "))
    };
    let slice_base = dialect.quote_identifier("__slice_base");
    let slice_ranked = dialect.quote_identifier("__slice_ranked");
    let slice_rank = dialect.quote_identifier("__open_sdbl_slice_rank");
    let qualified_rank = dialect.qualified_column(Some("__slice_ranked"), "__open_sdbl_slice_rank");
    let mut relation = format!(
        "(SELECT {slice_ranked}.* FROM (SELECT {slice_base}.*, DENSE_RANK() OVER ({partition}ORDER BY {qualified_period} {}) AS {slice_rank} FROM {} AS {slice_base}",
        slice.kind.order(),
        dialect.quote_identifier(&live_table.name),
    );
    if !predicates.is_empty() {
        relation.push_str(" WHERE ");
        relation.push_str(&predicates.join(" AND "));
    }
    relation.push_str(&format!(") AS {slice_ranked} WHERE {qualified_rank} = 1)"));
    Ok(CompiledSourceRelation {
        aggregate: None,
        sql: relation,
        fields: fields.to_vec().into(),
        separators: Vec::new(),
    })
}
