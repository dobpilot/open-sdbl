//! Keep display-only comparisons separate from statistical evidence.
use super::{AggregateArgument, Builder, Expression, StagePredicate};

impl Builder<'_> {
    pub(super) fn filter(&self, expr: &Expression<'_, '_>, scope: &[usize]) -> StagePredicate {
        let mut predicate = self.predicate(expr, scope);
        annotate(&mut predicate, expr);
        predicate
    }
}

/// Follow the existing connective tree without changing the estimator's decisions.
fn annotate(predicate: &mut StagePredicate, expr: &Expression<'_, '_>) {
    match (predicate, expr) {
        (
            StagePredicate::And(a, b) | StagePredicate::Or(a, b),
            Expression::Binary { left, right, .. },
        ) => {
            annotate(a, left);
            annotate(b, right);
        }
        (slot @ StagePredicate::Other, Expression::Binary { .. } | Expression::Between { .. }) => {
            let mut label = String::new();
            render(expr, &mut label, false);
            *slot = StagePredicate::Unsupported(label);
        }
        _ => {}
    }
}

/// Only emit parsed identifiers, function names and operators. Never copy a source span.
pub(super) fn render(expr: &Expression<'_, '_>, out: &mut String, nested: bool) {
    use Expression::*;
    match expr {
        Field(path) => {
            for (i, segment) in path.segments.iter().enumerate() {
                if i > 0 {
                    out.push('.');
                }
                out.push_str(segment.lexeme);
            }
        }
        Binary {
            left,
            operator,
            right,
        } => {
            if nested {
                out.push('(');
            }
            render(left, out, true);
            out.push(' ');
            out.push_str(operator.lexeme);
            out.push(' ');
            render(right, out, true);
            if nested {
                out.push(')');
            }
        }
        Unary { operator, value } => {
            out.push_str(operator.lexeme);
            out.push(' ');
            render(value, out, true);
        }
        Aggregate {
            token,
            distinct,
            argument,
            ..
        } => {
            out.push_str(token.lexeme);
            out.push('(');
            if *distinct {
                out.push_str("DISTINCT ");
            }
            match argument {
                AggregateArgument::All => out.push('*'),
                AggregateArgument::Expression(arg) => render(arg, out, false),
            }
            out.push(')');
        }
        IsNullFunction {
            token,
            value,
            fallback,
        } => {
            out.push_str(token.lexeme);
            out.push('(');
            render(value, out, false);
            out.push_str(", ");
            render(fallback, out, false);
            out.push(')');
        }
        ScalarFunction {
            token, arguments, ..
        } => {
            out.push_str(token.lexeme);
            out.push('(');
            for (i, arg) in arguments.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                render(arg, out, false);
            }
            out.push(')');
        }
        Between {
            token,
            value,
            low,
            high,
            negated,
        } => {
            let english = token.lexeme.eq_ignore_ascii_case("BETWEEN");
            render(value, out, true);
            if *negated {
                out.push_str(if english { " NOT" } else { " НЕ" });
            }
            out.push(' ');
            out.push_str(token.lexeme);
            out.push(' ');
            render(low, out, true);
            out.push_str(if english { " AND " } else { " И " });
            render(high, out, true);
        }
        Literal(_)
        | Parameter(_)
        | DateTime { .. }
        | MetadataValue { .. }
        | SystemValue { .. }
        | TypeLiteral { .. } => out.push('?'),
        _ => out.push_str("expression"),
    }
}
