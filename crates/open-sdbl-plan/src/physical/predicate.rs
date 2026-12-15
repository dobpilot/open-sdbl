//! Direct column references in simple PostgreSQL comparisons.
use super::ColumnRef;
use std::iter::Peekable;
use std::str::Chars;

/// Tokens of the supported PostgreSQL comparison syntax.
enum Token {
    Name(String),
    Dot,
    Value,
    Compare,
    Connective,
    Open,
    Close,
}

/// Consume a quoted identifier or literal, interpreting doubled quotes.
fn quoted(chars: &mut Peekable<Chars<'_>>, delimiter: char) -> Option<String> {
    let mut value = String::new();
    while let Some(c) = chars.next() {
        if c == delimiter && chars.next_if_eq(&delimiter).is_none() {
            return Some(value);
        }
        value.push(c);
    }
    None
}

/// Tokenize a bounded native expression, declining unfamiliar syntax as a whole.
fn tokens(expr: &str) -> Option<Vec<Token>> {
    // Preserve long or provider-specific expressions verbatim on the predicate.
    if expr.len() > 8192 {
        return None;
    }
    let mut out = Vec::new();
    let mut chars = expr.chars().peekable();
    while let Some(c) = chars.next() {
        // Recognize identifiers, constants, and the operators used by direct comparisons.
        let token = match c {
            space if space.is_whitespace() => continue,
            '(' => Token::Open,
            ')' => Token::Close,
            '.' => Token::Dot,
            '"' => Token::Name(quoted(&mut chars, '"')?),
            '\'' => {
                quoted(&mut chars, '\'')?;
                Token::Value
            }
            '=' | '<' | '>' => {
                chars.next_if(|next| matches!(next, '=' | '>'));
                Token::Compare
            }
            '-' | '+' | '0'..='9' => {
                let mut value = String::from(c);
                while let Some(next) = chars.next_if(|next| {
                    next.is_ascii_digit() || matches!(next, '.' | 'e' | 'E' | '+' | '-')
                }) {
                    value.push(next);
                }
                value.parse::<f64>().ok()?;
                Token::Value
            }
            c if c == '_' || c.is_alphabetic() => {
                let mut word = String::from(c);
                while let Some(next) =
                    chars.next_if(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
                {
                    word.push(next);
                }
                match word.to_ascii_lowercase().as_str() {
                    "and" | "or" => Token::Connective,
                    "true" | "false" | "null" => Token::Value,
                    _ => Token::Name(word),
                }
            }
            _ => return None,
        };
        out.push(token);
    }
    Some(out)
}

/// Read an identifier path or scalar operand and preserve the closest qualifier.
fn operand(tokens: &mut &[Token], columns: &mut Vec<ColumnRef>) -> Option<()> {
    match tokens.split_first()? {
        (Token::Value, rest) => *tokens = rest,
        (Token::Name(first), rest) => {
            // Retain the range variable immediately preceding the final column name.
            let mut qualifier = None;
            let mut column = first;
            *tokens = rest;
            while let [Token::Dot, Token::Name(next), rest @ ..] = *tokens {
                qualifier = Some(column.clone());
                column = next;
                *tokens = rest;
            }
            columns.push(ColumnRef {
                qualifier,
                column: column.clone(),
            });
        }
        _ => return None,
    }
    Some(())
}

/// Extract references only when the complete expression consists of direct comparisons.
pub(super) fn references(expr: &str) -> Vec<ColumnRef> {
    // Parentheses may group comparisons and connectives; a function call or a cast
    // requires additional syntax and leaves the expression available only as native text.
    let Some(tokens) = tokens(expr) else {
        return vec![];
    };
    let mut rest = tokens.as_slice();
    let mut depth = 0usize;
    let mut columns = Vec::new();
    loop {
        while let [Token::Open, tail @ ..] = rest {
            depth += 1;
            rest = tail;
        }
        if operand(&mut rest, &mut columns).is_none() {
            return vec![];
        }
        let [Token::Compare, tail @ ..] = rest else {
            return vec![];
        };
        rest = tail;
        if operand(&mut rest, &mut columns).is_none() {
            return vec![];
        }
        while let [Token::Close, tail @ ..] = rest {
            if depth == 0 {
                return vec![];
            }
            depth -= 1;
            rest = tail;
        }

        // Accept another direct comparison or finish at the balanced expression boundary.
        match rest {
            [] if depth == 0 => return columns,
            [Token::Connective, tail @ ..] => rest = tail,
            _ => return vec![],
        }
    }
}

/// Recognize a single column without functions, casts or literal operands.
pub(super) fn direct_column(expr: &str) -> Option<ColumnRef> {
    let tokens = tokens(expr)?;
    let mut rest = tokens.as_slice();
    let mut columns = Vec::new();
    operand(&mut rest, &mut columns)?;
    if !rest.is_empty() {
        return None;
    }
    columns.pop()
}
