//! Resolve statistical inputs only from the compiled HAVING expression.
use super::*;
use crate::query::ColumnKind;

impl Builder<'_> {
    pub(super) fn resolve_having(
        &self,
        predicate: &mut StagePredicate,
        expr: &Expression<'_, '_>,
        branch: &SelectAst<'_, '_>,
        scope: &[usize],
    ) {
        let Expression::Binary {
            left,
            operator,
            right,
        } = expr
        else {
            return;
        };
        match predicate {
            StagePredicate::And(a, b) | StagePredicate::Or(a, b) => {
                self.resolve_having(a, left, branch, scope);
                self.resolve_having(b, right, branch, scope);
            }
            StagePredicate::Unsupported(label) => {
                let (agg, op) = if self.numeric_zero(right) {
                    (left.as_ref(), operator.lexeme)
                } else if self.numeric_zero(left) {
                    (
                        right.as_ref(),
                        match operator.lexeme {
                            "<" => ">",
                            "<=" => ">=",
                            ">" => "<",
                            ">=" => "<=",
                            op => op,
                        },
                    )
                } else {
                    return;
                };
                let Expression::Aggregate {
                    kind,
                    argument,
                    distinct: false,
                    ..
                } = agg
                else {
                    return;
                };
                let test = match (kind, argument) {
                    (AggregateKind::Count, AggregateArgument::All)
                        if matches!(op, "=" | "<>" | ">" | "<=") =>
                    {
                        AggregateTest::CountAll
                    }
                    (
                        AggregateKind::Sum | AggregateKind::Avg,
                        AggregateArgument::Expression(value),
                    ) if matches!(op, "=" | "<>") => {
                        let mut factors = Vec::new();
                        if self.factors(value, branch, scope, &mut factors).is_none() {
                            return;
                        }
                        AggregateTest::Product(factors)
                    }
                    _ => return,
                };
                *predicate = StagePredicate::AggregateZero {
                    label: std::mem::take(label),
                    test,
                    nonzero: matches!(op, "<>" | ">"),
                };
            }
            _ => {}
        }
    }

    fn numeric_zero(&self, expr: &Expression<'_, '_>) -> bool {
        match expr {
            Expression::Literal(t) if t.kind == TokenKind::Number => {
                t.lexeme.bytes().all(|c| matches!(c, b'0' | b'.'))
            }
            Expression::Parameter(t) => matches!(
                self.parameters.lookup(t),
                Ok(Some(ParameterValue::Number { unscaled: 0, .. }))
            ),
            _ => false,
        }
    }

    fn factors(
        &self,
        expr: &Expression<'_, '_>,
        branch: &SelectAst<'_, '_>,
        scope: &[usize],
        out: &mut Vec<AggregateFactor>,
    ) -> Option<()> {
        if let Expression::Binary {
            left,
            operator,
            right,
        } = expr
            && operator.lexeme == "*"
        {
            self.factors(left, branch, scope, out)?;
            return self.factors(right, branch, scope, out);
        }
        let (value, null_as_zero) = match expr {
            Expression::IsNullFunction {
                value, fallback, ..
            } if self.numeric_zero(fallback) => (value.as_ref(), true),
            _ => (expr, false),
        };
        let Expression::Field(path) = value else {
            return None;
        };
        let (field, binding) = self.path_binding(path, scope)?;
        let field = if self.sources.get(&field.occurrence)?.source.direct {
            if !matches!(binding.columns.as_slice(),[col] if matches!(col.kind,ColumnKind::Number{..}))
            {
                return None;
            }
            field
        } else {
            // Trace only a bare field from a single-table projected source. DISTINCT
            // can change the distribution, so these remain base-column estimates.
            let source = branch
                .source
                .iter()
                .chain(branch.joins.iter().map(|j| &j.source))
                .find(|s| s.kind.span.start == field.occurrence)?;
            let query = source.nested.as_ref()?;
            let [inner] = query.branches.as_slice() else {
                return None;
            };
            if !inner.joins.is_empty()
                || !inner.group.is_empty()
                || inner.having.is_some()
                || query.totals.is_some()
            {
                return None;
            }
            let mut candidates = inner.projection.iter().filter_map(|item| {
                let (Projection::Field(path) | Projection::Scalar(Expression::Field(path))) =
                    &item.expression
                else {
                    return None;
                };
                names_equal(item.alias.unwrap_or(path.last()).lexeme, &field.name).then_some(path)
            });
            let path = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            let (base, binding) =
                self.path_binding(path, &[inner.source.as_ref()?.kind.span.start])?;
            if !self.sources.get(&base.occurrence)?.source.direct
                || !matches!(binding.columns.as_slice(),[col] if matches!(col.kind,ColumnKind::Number{..}))
            {
                return None;
            }
            base
        };
        out.push(AggregateFactor {
            field,
            null_as_zero,
        });
        Some(())
    }
}
