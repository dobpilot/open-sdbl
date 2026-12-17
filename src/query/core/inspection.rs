//! Bounded structural evidence from unbound SDBL and conditional DCS text.
use super::parser::Parser;
use crate::{DiagnosticKind, Keyword as K, Lexer, Span, Token, TokenKind as T};
use std::collections::{BTreeMap, BTreeSet};

/// A statement, including any nested selection scopes.
#[derive(Debug)]
pub struct Statement {
    /// Temporary destination, if any.
    pub placement: Option<String>,
    /// Top-level branches followed by their nested scopes.
    pub branches: Vec<Branch>,
    /// Zero-based indices of earlier temporary producers.
    pub dependencies: BTreeSet<usize>,
    /// Source extent including trailing clauses.
    pub span: Span,
}

/// One SELECT. Parent indices address the same statement's branch array.
#[derive(Debug)]
pub struct Branch {
    /// Enclosing branch, absent for a top-level SELECT.
    pub parent: Option<usize>,
    /// Sequential set expression within this statement.
    pub scope: usize,
    /// Whether this branch follows UNION ALL, UNION, or starts a set.
    pub union_all: Option<bool>,
    /// Clauses in source order. Projection items have separate entries.
    pub clauses: Vec<Clause>,
    /// Source extent.
    pub span: Span,
}

/// Bounded syntax evidence. All literals are masked.
#[derive(Debug)]
pub struct Clause {
    /// Projection, source, join kind, predicate or grouping.
    pub role: &'static str,
    /// Position and byte range.
    pub span: Span,
    /// Canonical keyword spelling and original identifiers.
    pub tokens: Vec<String>,
    /// Qualified field paths in order of occurrence.
    pub fields: Vec<String>,
    /// Outer aggregate for a projected measure.
    pub aggregate: Option<&'static str>,
    /// Syntactic sign of a direct aggregate. Data signs are unknown.
    pub sign: Option<i8>,
}

/// A parameter in first-use order.
#[derive(Debug)]
pub struct ParameterUse {
    /// First spelling without the ampersand.
    pub name: String,
    /// Source positions and whether used directly in an IN list.
    pub occurrences: Vec<(Span, bool)>,
}

/// Structural report inventory. No metadata binding is attempted.
#[derive(Debug, Default)]
pub struct Inspection {
    /// Ordered statements.
    pub statements: Vec<Statement>,
    /// Balanced DCS regions, including delimiters.
    pub conditional: Vec<Span>,
    /// Distinct parameter names in source order.
    pub parameters: Vec<ParameterUse>,
    /// First parser limitation, if only partial structure was recovered.
    pub partial: Option<(usize, usize)>,
}

impl Inspection {
    /// Missing and unused names, in query and caller order respectively.
    pub fn binding_gaps(&self, supplied: &[String]) -> (Vec<String>, Vec<String>) {
        let required = self
            .parameters
            .iter()
            .map(|p| p.name.to_lowercase())
            .collect::<BTreeSet<_>>();
        let bound = supplied
            .iter()
            .map(|s| s.to_lowercase())
            .collect::<BTreeSet<_>>();
        (
            self.parameters
                .iter()
                .filter(|p| !bound.contains(&p.name.to_lowercase()))
                .map(|p| p.name.clone())
                .collect(),
            supplied
                .iter()
                .filter(|p| !required.contains(&p.to_lowercase()))
                .cloned()
                .collect(),
        )
    }
}

/// Safe diagnostic for lexical, delimiter and size failures.
#[derive(Debug)]
pub struct InspectionError {
    /// Machine-readable diagnostic.
    pub code: &'static str,
    /// One-based line.
    pub line: usize,
    /// One-based Unicode column.
    pub column: usize,
}

fn bounds(ts: &[Token<'_>]) -> Span {
    Span {
        end: ts.last().unwrap().span.end,
        ..ts[0].span
    }
}
fn safe(t: &Token<'_>) -> String {
    match t.kind {
        T::String
        | T::Number
        | T::Binary
        | T::Keyword(K::True | K::False | K::Null | K::Undefined) => "?",
        T::Keyword(k) => k.as_str(),
        _ => t.lexeme,
    }
    .into()
}
fn paths(tokens: &[Token<'_>]) -> Vec<String> {
    let mut fields = vec![];
    let mut i = 0;
    while i < tokens.len() {
        let start = i;
        i += 1;
        if tokens[start].kind != T::Identifier {
            continue;
        }
        while i + 1 < tokens.len()
            && tokens[i].lexeme == "."
            && matches!(tokens[i + 1].kind, T::Identifier | T::Keyword(_))
        {
            i += 2;
        }
        if i > start + 1 || tokens.get(i).is_none_or(|t| t.lexeme != "(") {
            fields.push(tokens[start..i].iter().map(|t| t.lexeme).collect());
        }
    }
    fields
}
fn clause(role: &'static str, ts: &[Token<'_>]) -> Clause {
    let mut c = Clause {
        role,
        span: bounds(ts),
        tokens: ts.iter().map(safe).collect(),
        fields: vec![],
        aggregate: None,
        sign: None,
    };
    if role != "projection" {
        c.fields = paths(ts);
        return c;
    }
    let expr = if ts.len() >= 2 && ts[ts.len() - 2].kind == T::Keyword(K::As) {
        &ts[..ts.len() - 2]
    } else {
        ts
    };
    c.fields = paths(expr);
    let negative = expr.first().is_some_and(|t| t.lexeme == "-");
    let expr = &expr[usize::from(negative)..];
    if let [
        Token {
            kind: T::Keyword(k @ (K::Sum | K::Avg | K::Max | K::Min | K::Count)),
            ..
        },
        Token { lexeme: "(", .. },
        body @ ..,
        Token { lexeme: ")", .. },
    ] = expr
    {
        c.aggregate = Some(k.as_str());
        if !body.is_empty()
            && body.iter().enumerate().all(|(i, t)| {
                if i % 2 == 0 {
                    matches!(t.kind, T::Identifier | T::Keyword(_))
                } else {
                    t.lexeme == "."
                }
            })
        {
            c.sign = Some(if negative { -1 } else { 1 });
        }
    }
    c
}

// Collect source ranges at this parenthesis level only. Recursive calls
// consume disjoint nested SELECTs. The lexer enforces a depth budget first.
fn scope(st: &mut Statement, ts: &[Token<'_>], parent: Option<usize>, next: &mut usize) {
    let id = *next;
    *next += 1;
    let mut depth = 0;
    let mut union = None;
    let mut current = None;
    let mut role = "projection";
    let mut start = 0;
    let mut nested = vec![];
    let mut child = None;
    for (i, t) in ts.iter().enumerate() {
        if t.lexeme == "(" {
            if child.is_none()
                && ts
                    .get(i + 1)
                    .is_some_and(|t| t.kind == T::Keyword(K::Select))
            {
                child = Some((depth, i + 1, current));
            }
            depth += 1;
            continue;
        }
        if t.lexeme == ")" {
            depth -= 1;
            if let Some((_, a, Some(p))) = child.filter(|(d, _, _)| depth == *d) {
                nested.push((a, i, p));
                child = None;
            }
            continue;
        }
        if depth != 0 || (i > 0 && ts[i - 1].lexeme == ".") {
            continue;
        }
        let new = match t.kind {
            // DCS can add a {SELECT ...} field list to the current branch.
            // A new top-level set member must follow UNION, never another
            // projection in the same scope.
            T::Keyword(K::Select) if current.is_some() => "conditional_projection",
            T::Keyword(K::Select) => "projection",
            T::Keyword(K::Union) => "union",
            T::Keyword(K::From) => "source",
            T::Keyword(K::Into | K::Add) => "placement",
            T::Keyword(K::Left | K::Right | K::Full | K::Inner)
                if ts
                    .get(i + 1)
                    .is_some_and(|t| matches!(t.kind, T::Keyword(K::Join | K::Outer))) =>
            {
                "join"
            }
            T::Keyword(K::Join)
                if i == 0
                    || !matches!(
                        ts[i - 1].kind,
                        T::Keyword(K::Left | K::Right | K::Full | K::Inner | K::Outer)
                    ) =>
            {
                "join"
            }
            T::Keyword(K::Where) => "where",
            T::Keyword(K::Group) => "group",
            T::Keyword(K::Having) => "having",
            T::Keyword(K::Order) => "order",
            T::Keyword(K::Index) => "index",
            T::Keyword(K::Totals) => "totals",
            _ if t.lexeme == "," && role == "projection" => "projection",
            _ => continue,
        };
        if let Some(b) = current {
            let branch: &mut Branch = &mut st.branches[b];
            if i > start {
                branch.clauses.push(clause(role, &ts[start..i]))
            }
            branch.span.end = ts[i.saturating_sub(1)].span.end;
        }
        if new == "union" {
            current = None;
            union = Some(ts.get(i + 1).is_some_and(|t| t.kind == T::Keyword(K::All)));
        } else if new == "projection" && t.kind == T::Keyword(K::Select) {
            current = Some(st.branches.len());
            st.branches.push(Branch {
                parent,
                scope: id,
                union_all: union,
                clauses: vec![],
                span: t.span,
            });
        } else if new == "placement" && parent.is_none() {
            st.placement = ts.get(i + 1).filter(|v| v.kind == T::Identifier).map(safe);
        }
        role = new;
        start = i + usize::from(new == "projection");
    }
    if let Some(b) = current {
        if start < ts.len() {
            st.branches[b].clauses.push(clause(role, &ts[start..]))
        }
        st.branches[b].span.end = ts.last().unwrap().span.end;
    }
    for (a, b, p) in nested {
        scope(st, &ts[a..b], Some(p), next)
    }
}

/// Inspect one UTF-8 batch without executing or resolving it.
///
/// ```
/// use open_sdbl::query::inspection::inspect;
/// let view = inspect("SELECT -SUM(M.Qty) AS Q FROM Movements AS M").unwrap();
/// assert_eq!(view.statements[0].branches[0].clauses[0].sign, Some(-1));
/// ```
///
/// # Errors
/// Returns positional diagnostics for unsafe or oversized inputs.
pub fn inspect(source: &str) -> Result<Inspection, InspectionError> {
    let mut view = Inspection::default();
    let tokens = scan(source, &mut view)?;
    if let Err(e) = Parser::new(&tokens, source).parse() {
        view.partial = Some((e.line(), e.column()));
    }
    let mut producers = BTreeMap::<String, usize>::new();
    for ts in tokens.split(|t| t.lexeme == ";").filter(|s| !s.is_empty()) {
        let mut st = Statement {
            placement: None,
            branches: vec![],
            dependencies: BTreeSet::new(),
            span: bounds(ts),
        };
        scope(&mut st, ts, None, &mut 0);
        for pair in ts.windows(2) {
            if matches!(pair[0].kind, T::Keyword(K::From | K::Join)) {
                st.dependencies
                    .extend(producers.get(&pair[1].lexeme.to_lowercase()).copied());
            }
        }
        if let Some(name) = &st.placement {
            producers.insert(name.to_lowercase(), view.statements.len());
        }
        view.statements.push(st);
    }
    Ok(view)
}

fn scan<'a>(s: &'a str, view: &mut Inspection) -> Result<Vec<Token<'a>>, InspectionError> {
    let error = |code, line, column| InspectionError { code, line, column };
    if s.len() > 65536 {
        return Err(error("report_too_large", 1, 1));
    }
    let mut braces = Vec::<Span>::new();
    let mut levels = Vec::new();
    let mut names = BTreeMap::<String, usize>::new();
    let mut out = Vec::<Token>::new();
    let (mut offset, mut row, mut col) = (0, 0, 0);
    let mut lexer = Lexer::new(s);
    while let Some(item) = lexer.next() {
        let mut t = match item {
            Ok(t) => t,
            Err(e) => {
                let line = row + e.line;
                let column = e.column + if e.line == 1 { col } else { 0 };
                let start = offset + e.offset;
                match e.kind {
                    DiagnosticKind::UnexpectedCharacter('{') if braces.len() < 64 => {
                        braces.push(Span {
                            start,
                            end: start + 1,
                            line,
                            column,
                        })
                    }
                    DiagnosticKind::UnexpectedCharacter('}') if !braces.is_empty() => {
                        let mut span = braces.pop().unwrap();
                        span.end = start + 1;
                        view.conditional.push(span);
                    }
                    _ => return Err(error("invalid_source", line, column)),
                }
                (offset, row, col) = (start + 1, line - 1, column);
                lexer = Lexer::new(&s[offset..]);
                continue;
            }
        };
        if t.kind == T::Comment {
            continue;
        }
        if t.span.line == 1 {
            t.span.column += col
        }
        t.span.line += row;
        t.span.start += offset;
        t.span.end += offset;
        let failure = |code| error(code, t.span.line, t.span.column);
        match t.lexeme {
            "(" if levels.len() < 64 => levels.push((
                t.span,
                out.last().is_some_and(|p| p.kind == T::Keyword(K::In)),
            )),
            ")" if !levels.is_empty() => {
                levels.pop();
            }
            "(" | ")" => return Err(failure("invalid_source")),
            _ if t.kind == T::Keyword(K::Select) => {
                if let Some((_, list)) = levels.last_mut() {
                    *list = false;
                }
            }
            ";" if !levels.is_empty() => return Err(failure("invalid_source")),
            _ => {}
        }
        if t.kind == T::Parameter {
            let name = &t.lexeme[1..];
            let idx = *names
                .entry(name.to_lowercase())
                .or_insert_with(|| view.parameters.len());
            if idx >= 128 || name.len() > 256 {
                return Err(failure("invalid_parameter"));
            }
            if idx == view.parameters.len() {
                view.parameters.push(ParameterUse {
                    name: name.into(),
                    occurrences: vec![],
                });
            }
            // IN (SELECT ... WHERE Status = &Status) is a scalar use.
            // Only a direct list item inherits the enclosing IN.
            let member = out.last().is_some_and(|p| {
                p.kind == T::Keyword(K::In)
                    || (matches!(p.lexeme, "(" | ",")
                        && levels.last().is_some_and(|(_, list)| *list))
            });
            view.parameters[idx].occurrences.push((t.span, member));
        }
        out.push(t);
    }
    if let Some(span) = braces.first().or_else(|| levels.first().map(|p| &p.0)) {
        return Err(error("invalid_source", span.line, span.column));
    }
    if out.is_empty() {
        return Err(error("invalid_source", 1, 1));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report() {
        let view = inspect(include_str!(
            "../../../crates/open-sdbl-mcp/tests/transfer.sdbl"
        ))
        .unwrap();
        let branches = &view.statements[0].branches;
        assert_eq!(branches.len(), 5);
        assert_eq!(branches[3].parent, Some(0));
        assert_eq!(branches[4].scope, 1);
        for (i, b) in branches[..3].iter().enumerate() {
            let sign = if i == 1 { -1 } else { 1 };
            assert_eq!(b.clauses[1].sign, Some(sign));
            assert_eq!(b.clauses[2].sign, Some(sign));
            assert_eq!(
                b.clauses[0].fields,
                [if i == 2 { "M.DroneCentre" } else { "M.Centre" }]
            );
        }
        assert!(
            branches[1]
                .clauses
                .iter()
                .any(|c| c.role == "join" && c.fields.contains(&"D.EventDate".into()))
        );
        let v=inspect("SELECT SUM(CASE WHEN Flag THEN A ELSE B END), -SUM(Qty) INTO Temp FROM Movements; SELECT * FROM Temp").unwrap();
        assert_eq!(v.statements[1].dependencies, BTreeSet::from([0]));
        assert_eq!(v.statements[0].branches[0].clauses[0].sign, None);
        assert_eq!(v.statements[0].branches[0].clauses[1].sign, Some(-1));
    }
    #[test]
    fn template_projection_is_not_a_set_member() {
        let text = "ВЫБРАТЬ СУММА(Д.Количество) КАК Количество {ВЫБРАТЬ Количество} ИЗ Движения Д {ЛЕВОЕ СОЕДИНЕНИЕ Карта К ПО К.Код = Д.Код} ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ -СУММА(Д.Количество) ИЗ Движения Д";
        let v = inspect(text).unwrap();
        let branches = &v.statements[0].branches;
        assert_eq!(branches.len(), 2);
        assert_eq!(branches[0].clauses[0].sign, Some(1));
        assert_eq!(branches[1].clauses[0].sign, Some(-1));
        assert_eq!(branches[0].clauses[1].role, "conditional_projection");
        assert_eq!(v.conditional.len(), 2);
    }

    #[test]
    fn membership_does_not_leak_into_subquery() {
        let v =
            inspect("SELECT X FROM A WHERE X IN (SELECT Y FROM B WHERE Y = &P AND Z IN (&List))")
                .unwrap();
        assert!(!v.parameters[0].occurrences[0].1);
        assert!(v.parameters[1].occurrences[0].1);
    }

    #[test]
    fn conditional() {
        let v = inspect("ВЫБРАТЬ &Да, \"&скрыт\" // &нет\n{ГДЕ Код В (&Список)} И &да").unwrap();
        assert_eq!(v.conditional.len(), 1);
        assert_eq!(v.parameters.len(), 2);
        assert_eq!(
            v.binding_gaps(&["ДА".into(), "B".into()]),
            (vec!["Список".into()], vec!["B".into()])
        );
        assert_eq!(v.parameters[0].occurrences.len(), 2);
        let (s, m) = v.parameters[1].occurrences[0];
        assert_eq!((s.line, s.column, m), (2, 13, true));
        assert_eq!(v.parameters[0].occurrences[1].0.column, 25);
        for bad in [
            "{SELECT &x",
            "SELECT }",
            "SELECT @",
            "SELECT (x;y)",
            "SELECT \"",
        ] {
            assert!(inspect(bad).is_err())
        }
        assert!(inspect(&"a".repeat(65537)).is_err());
    }
}
