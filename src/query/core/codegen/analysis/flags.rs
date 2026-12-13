//! Translate computed PostgreSQL truth tests into storage comparisons.
use super::super::context::StandardFlag;
use super::{Builder, binary_statistic, names_equal, resolve_named_field};
use crate::query::analysis::{StageField, StageOperand, StagePredicate};
use crate::query::core::{SqlDialect, ast::Expression};
use crate::{Keyword, TokenKind};

impl Builder<'_> {
    /// Keep the logical label separate from the physical value used for statistics.
    pub(super) fn flag_test(
        &self,
        expr: &Expression<'_, '_>,
        scope: &[usize],
    ) -> Option<StagePredicate> {
        // SQL Server renders CASE with ELSE false, which maps a NULL input to false.
        if self.dialect != SqlDialect::Postgres {
            return None;
        }
        // Normalize literal comparisons and direct negation to the requested truth value.
        let (path, truth) = match expr {
            Expression::Field(path) => (path, true),
            Expression::Unary { operator, value }
                if operator.kind == TokenKind::Keyword(Keyword::Not) =>
            {
                let Expression::Field(path) = value.as_ref() else {
                    return None;
                };
                (path, false)
            }
            Expression::Binary {
                left,
                operator,
                right,
            } if matches!(operator.lexeme, "=" | "<>") => {
                let (path, literal) = match (left.as_ref(), right.as_ref()) {
                    (Expression::Field(path), Expression::Literal(literal))
                    | (Expression::Literal(literal), Expression::Field(path)) => (path, literal),
                    _ => return None,
                };
                (
                    path,
                    literal_truth(literal.kind)? == (operator.lexeme == "="),
                )
            }
            _ => return None,
        };

        // Bind only a single local direct source, respecting ordinary field precedence.
        let (qualifier, name) = match path.segments.as_slice() {
            [name] if scope.len() == 1 => (None, name),
            [q, name] => (Some(q.lexeme), name),
            _ => return None,
        };
        let mut sources = scope
            .iter()
            .filter_map(|id| self.sources.get(id))
            .filter(|s| qualifier.is_none_or(|q| names_equal(q, &s.qualifier)));
        let source = sources.next()?;
        if sources.next().is_some()
            || !source.source.direct
            || resolve_named_field(&source.fields, name).is_ok()
        {
            return None;
        }
        let (flag, stored) = StandardFlag::resolve(&source.fields, name.lexeme)?;
        let [column] = stored.columns.as_slice() else {
            return None;
        };

        // Folder stores true for items. A predefined identity differs from sixteen zero bytes.
        let (op, label, value, fixed_bytes) = match flag {
            StandardFlag::Folder => ("=", truth, (!truth).to_string(), None),
            StandardFlag::Predefined => (
                if truth { "<>" } else { "=" },
                false,
                binary_statistic(&[0; 16]),
                Some(16),
            ),
        };
        let field = StageField {
            occurrence: source.source.occurrence,
            field: stored.field,
            name: name.lexeme.to_owned(),
            qualifier: qualifier.map(str::to_owned),
            columns: vec![column.physical_name.clone()],
            fixed_bytes,
            direct_key: true,
            trimmed_text_equality: false,
        };
        Some(StagePredicate::Compare(
            field,
            op.into(),
            StageOperand::Value {
                label: label.to_string(),
                value: Some(value),
            },
        ))
    }
}

/// Accept literal Boolean operands without coercing numbers, strings or NULL.
fn literal_truth(kind: TokenKind) -> Option<bool> {
    match kind {
        TokenKind::Keyword(Keyword::True) => Some(true),
        TokenKind::Keyword(Keyword::False) => Some(false),
        _ => None,
    }
}
