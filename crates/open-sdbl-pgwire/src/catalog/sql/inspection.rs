//! Grammar for the composable 1C service calls.

use std::sync::Arc;

use super::lex::{Kind, Token, lex};
use crate::codec::{ErrorFields, FieldDescription};
use crate::values::{format_of, oid};

const MAX_ARGUMENT_BYTES: usize = 8192;
const MAX_CALLS: usize = 8;
const MAX_CASE_ARMS: usize = 32;
const MAX_PARAMETERS: usize = 16;

#[derive(Clone)]
pub(crate) struct Call {
    pub(crate) function: Function,
    arguments: Vec<Argument>,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Overview,
    List,
    Describe,
    EnumValues,
    Statistics,
    Fields,
    Indexes,
    Dependencies,
    Explain,
    Compare,
}
#[derive(Clone, Copy)]
pub(crate) enum Function {
    Analysis(Action),
    Find,
    Show,
    FindExternal,
    ShowExternal,
    GetObject,
    AttributeText,
    MetadataRef,
    RefType,
    DcsQueries,
}

#[derive(Clone)]
enum Argument {
    Literal(Option<Arc<String>>),
    Parameter(usize),
    Call(Call),
    Case(Box<SimpleCase<Argument>>),
}

#[derive(Clone)]
pub(crate) struct SimpleCase<T> {
    pub(crate) selector: T,
    pub(crate) arms: Vec<(T, T)>,
    pub(crate) fallback: Option<T>,
}

pub(crate) struct BoundCall {
    pub(crate) function: Function,
    pub(crate) arguments: Vec<BoundArgument>,
}

pub(crate) enum BoundArgument {
    Text(Option<Arc<String>>),
    Call(BoundCall),
    Case(Box<SimpleCase<BoundArgument>>),
}

impl Function {
    pub(crate) fn columns(self) -> &'static [(&'static str, u32)] {
        match self {
            Self::Analysis(_) => &[("result", oid::TEXT)],
            Self::Find | Self::FindExternal => &[("metadata_path", oid::TEXT)],
            Self::Show => &[("onec_show_metadata", oid::TEXT)],
            Self::ShowExternal => &[("onec_show_external", oid::TEXT)],
            Self::GetObject => &[("onec_get_object", oid::JSONB)],
            Self::AttributeText => &[("onec_get_attribute_text", oid::TEXT)],
            Self::MetadataRef => &[("onec_get_metadata_ref", oid::TEXT)],
            Self::RefType => &[("onec_ref_type", oid::TEXT)],
            Self::DcsQueries => &[("name", oid::TEXT), ("query", oid::TEXT)],
        }
    }

    pub(crate) fn fields(self, formats: &[i16]) -> Vec<FieldDescription> {
        self.columns()
            .iter()
            .enumerate()
            .map(|(index, &(name, type_oid))| FieldDescription {
                name: name.into(),
                type_oid,
                type_length: -1,
                type_modifier: -1,
                format: format_of(formats, index),
            })
            .collect()
    }

    fn from_token(token: &Token) -> Option<Self> {
        let (Kind::Word(name) | Kind::Quoted(name)) = &token.kind else {
            return None;
        };
        Some(match name.as_str() {
            "onec_database_overview" => Self::Analysis(Action::Overview),
            "onec_list_objects" => Self::Analysis(Action::List),
            "onec_list_enum_values" => Self::Analysis(Action::EnumValues),
            "onec_describe_object" => Self::Analysis(Action::Describe),
            "onec_relation_statistics" => Self::Analysis(Action::Statistics),
            "onec_metadata_fields" => Self::Analysis(Action::Fields),
            "onec_metadata_indexes" => Self::Analysis(Action::Indexes),
            "onec_metadata_dependencies" => Self::Analysis(Action::Dependencies),
            "onec_explain_query" => Self::Analysis(Action::Explain),
            "onec_compare_queries" => Self::Analysis(Action::Compare),
            "onec_find_metadata" => Self::Find,
            "onec_show_metadata" => Self::Show,
            "onec_find_external" => Self::FindExternal,
            "onec_show_external" => Self::ShowExternal,
            "onec_get_object" => Self::GetObject,
            "onec_get_attribute_text" => Self::AttributeText,
            "onec_get_metadata_ref" => Self::MetadataRef,
            "onec_ref_type" => Self::RefType,
            "onec_dcs_queries" => Self::DcsQueries,
            _ => return None,
        })
    }

    fn scalar_text(self) -> bool {
        matches!(
            self,
            Self::Show
                | Self::ShowExternal
                | Self::AttributeText
                | Self::MetadataRef
                | Self::RefType
        )
    }

    fn arity(self) -> usize {
        match self {
            Self::Analysis(Action::Overview) => 0,
            Self::Analysis(Action::Compare) => 3,
            Self::Analysis(_) => 1,
            Self::Find | Self::Show | Self::GetObject | Self::RefType | Self::DcsQueries => 1,
            Self::AttributeText | Self::MetadataRef | Self::FindExternal | Self::ShowExternal => 2,
        }
    }

    pub(crate) fn optional_filter(self, position: usize) -> bool {
        matches!((self, position), (Self::Find, 0) | (Self::FindExternal, 1))
    }

    pub(crate) fn check_argument(self, value: Option<&str>) -> Result<(), ErrorFields> {
        let invalid = match (self, value) {
            (Self::Show, None | Some("")) => Some("a nonempty metadata path is required"),
            (Self::GetObject, None | Some("")) => Some("a nonempty 1C object link is required"),
            (Self::AttributeText | Self::MetadataRef | Self::ShowExternal, Some("")) => {
                Some("a nonempty 1C service argument is required")
            }
            (Self::Analysis(_), Some(text)) if text.len() <= 256 * 1024 && !text.contains('\0') => {
                None
            }
            (Self::DcsQueries, Some(xml)) => {
                if xml.len() > crate::inspection::RESOURCE_LIMIT {
                    return Err(ErrorFields::error(
                        "54000",
                        "DCS XML exceeds the gateway limit",
                    ));
                }
                // XML character validation takes place in the parser.
                None
            }
            (_, Some(text)) if text.len() > MAX_ARGUMENT_BYTES || text.contains('\0') => {
                Some(match self {
                    Self::GetObject => "invalid 1C object link",
                    _ => "invalid metadata argument",
                })
            }
            _ => None,
        };
        match invalid {
            Some(message) => Err(ErrorFields::error("22023", message)),
            None => Ok(()),
        }
    }
}

impl Call {
    pub(crate) fn parameter_count(&self) -> usize {
        self.arguments
            .iter()
            .map(Argument::parameter_count)
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn bind(&self, parameters: &[Option<Vec<u8>>]) -> Result<BoundCall, ErrorFields> {
        self.bind_arguments(
            &mut Parameters {
                wire: parameters,
                text: vec![None; parameters.len()],
            },
            true,
        )
    }

    fn bind_arguments(
        &self,
        parameters: &mut Parameters<'_>,
        check_arguments: bool,
    ) -> Result<BoundCall, ErrorFields> {
        let mut arguments = Vec::with_capacity(self.arguments.len());
        for argument in &self.arguments {
            let argument = argument.bind(parameters, check_arguments)?;
            if check_arguments && let BoundArgument::Text(value) = &argument {
                self.function
                    .check_argument(value.as_deref().map(String::as_str))?;
            }
            arguments.push(argument);
        }
        Ok(BoundCall {
            function: self.function,
            arguments,
        })
    }
}

impl Argument {
    fn parameter_count(&self) -> usize {
        match self {
            Self::Literal(_) => 0,
            Self::Parameter(n) => *n,
            Self::Call(call) => call.parameter_count(),
            Self::Case(case) => case
                .arms
                .iter()
                .flat_map(|(value, result)| [value, result])
                .chain(case.fallback.iter())
                .map(Self::parameter_count)
                .fold(case.selector.parameter_count(), usize::max),
        }
    }

    fn bind(
        &self,
        parameters: &mut Parameters<'_>,
        check_arguments: bool,
    ) -> Result<BoundArgument, ErrorFields> {
        Ok(match self {
            Self::Literal(value) => BoundArgument::Text(value.clone()),
            Self::Parameter(n) => BoundArgument::Text(parameters.get(*n)?),
            Self::Call(call) => {
                BoundArgument::Call(call.bind_arguments(parameters, check_arguments)?)
            }
            Self::Case(case) => {
                // Service arguments in a CASE are validated when their expression runs.
                let mut bind = |expression: &Self| expression.bind(parameters, false);
                BoundArgument::Case(Box::new(SimpleCase {
                    selector: bind(&case.selector)?,
                    arms: case
                        .arms
                        .iter()
                        .map(|(value, result)| Ok((bind(value)?, bind(result)?)))
                        .collect::<Result<_, ErrorFields>>()?,
                    fallback: case.fallback.as_ref().map(bind).transpose()?,
                }))
            }
        })
    }
}

struct Parameters<'a> {
    wire: &'a [Option<Vec<u8>>],
    text: Vec<Option<Arc<String>>>,
}

impl Parameters<'_> {
    fn get(&mut self, n: usize) -> Result<Option<Arc<String>>, ErrorFields> {
        let index = n - 1;
        let wire = self
            .wire
            .get(index)
            .ok_or_else(|| ErrorFields::error("42P02", format!("parameter ${n} has no value")))?;
        let Some(wire) = wire else { return Ok(None) };
        let value = &mut self.text[index];
        if let Some(value) = value {
            return Ok(Some(Arc::clone(value)));
        }
        let text = std::str::from_utf8(wire)
            .map_err(|_| ErrorFields::error("22021", "metadata argument is not UTF-8"))?;
        if text.contains('\0') {
            return Err(ErrorFields::error(
                "22021",
                "text parameter contains a zero byte",
            ));
        }
        Ok(Some(Arc::clone(value.insert(Arc::new(text.to_owned())))))
    }
}

pub(crate) fn route(text: &str) -> Option<Result<Call, ErrorFields>> {
    // Avoid a second tokenization for ordinary SDBL and catalog requests.
    if !text
        .as_bytes()
        .windows(5)
        .any(|part| part.eq_ignore_ascii_case(b"onec_"))
    {
        return None;
    }
    let tokens = lex(text).ok()?;
    let [select, tail @ ..] = tokens.as_slice() else {
        return None;
    };
    if !word(select, "select") {
        return None;
    }
    let tail = match tail {
        [star, from, rest @ ..] if symbol(star, "*") && word(from, "from") => rest,
        _ => tail,
    };
    let [name, rest @ ..] = tail else { return None };
    let function = Function::from_token(name)?;
    let mut parser = Parser {
        tokens: rest,
        remaining_calls: MAX_CALLS,
        remaining_case_arms: MAX_CASE_ARMS,
    };
    Some(parser.call(function).and_then(|call| {
        if matches!(parser.tokens, [semi, ..] if symbol(semi, ";")) {
            parser.tokens = &parser.tokens[1..];
        }
        if matches!(
            parser.tokens,
            [Token {
                kind: Kind::End,
                ..
            }]
        ) {
            Ok(call)
        } else {
            Err(syntax(function))
        }
    }))
}

struct Parser<'a> {
    tokens: &'a [Token],
    remaining_calls: usize,
    remaining_case_arms: usize,
}

impl Parser<'_> {
    fn call(&mut self, function: Function) -> Result<Call, ErrorFields> {
        self.remaining_calls = self
            .remaining_calls
            .checked_sub(1)
            .ok_or_else(|| ErrorFields::error("54000", "too many nested 1C service calls"))?;
        self.take_symbol("(", function)?;
        let mut arguments = Vec::with_capacity(function.arity());
        for i in 0..function.arity() {
            if function.optional_filter(i) && matches!(self.tokens, [next, ..] if symbol(next, ")"))
            {
                arguments.push(Argument::Literal(None));
            } else {
                if i > 0 {
                    self.take_symbol(",", function)?;
                }
                arguments.push(self.argument(function)?);
            }
        }
        self.take_symbol(")", function)?;
        Ok(Call {
            function,
            arguments,
        })
    }

    fn argument(&mut self, function: Function) -> Result<Argument, ErrorFields> {
        let [token, tail @ ..] = self.tokens else {
            return Err(syntax(function));
        };
        self.tokens = tail;
        match &token.kind {
            Kind::String(value) => Ok(Argument::Literal(Some(Arc::new(value.clone())))),
            Kind::Word(name) if name == "null" => Ok(Argument::Literal(None)),
            Kind::Word(name) if name == "case" => self.case(function),
            Kind::Parameter(n) if *n <= MAX_PARAMETERS => Ok(Argument::Parameter(*n)),
            _ => {
                let child = Function::from_token(token).ok_or_else(|| syntax(function))?;
                if !child.scalar_text() {
                    return Err(ErrorFields::error(
                        "42804",
                        "a nested 1C service function must return one text value",
                    ));
                }
                self.call(child).map(Argument::Call)
            }
        }
    }

    fn case(&mut self, function: Function) -> Result<Argument, ErrorFields> {
        // Reserve the first arm before parsing the selector to bound recursion.
        self.reserve_case_arm()?;
        let selector = self.argument(function)?;
        if !self.take_keyword("when") {
            return Err(syntax(function));
        }
        let mut arms = Vec::new();
        loop {
            let value = self.argument(function)?;
            if !self.take_keyword("then") {
                return Err(syntax(function));
            }
            arms.push((value, self.argument(function)?));
            if !self.take_keyword("when") {
                break;
            }
            self.reserve_case_arm()?;
        }
        let fallback = if self.take_keyword("else") {
            Some(self.argument(function)?)
        } else {
            None
        };
        if !self.take_keyword("end") {
            return Err(syntax(function));
        }
        Ok(Argument::Case(Box::new(SimpleCase {
            selector,
            arms,
            fallback,
        })))
    }

    fn reserve_case_arm(&mut self) -> Result<(), ErrorFields> {
        self.remaining_case_arms = self
            .remaining_case_arms
            .checked_sub(1)
            .ok_or_else(|| ErrorFields::error("54000", "too many CASE arms in 1C service calls"))?;
        Ok(())
    }

    fn take_keyword(&mut self, expected: &str) -> bool {
        if let [
            Token {
                kind: Kind::Word(word),
                ..
            },
            tail @ ..,
        ] = self.tokens
            && word == expected
        {
            self.tokens = tail;
            return true;
        }
        false
    }

    fn take_symbol(&mut self, expected: &str, function: Function) -> Result<(), ErrorFields> {
        let [token, tail @ ..] = self.tokens else {
            return Err(syntax(function));
        };
        if !symbol(token, expected) {
            return Err(syntax(function));
        }
        self.tokens = tail;
        Ok(())
    }
}

fn syntax(function: Function) -> ErrorFields {
    ErrorFields::error(
        "42601",
        match function {
            Function::GetObject => "expected a standalone onec_get_object call",
            Function::Find | Function::Show | Function::FindExternal | Function::ShowExternal => {
                "expected a standalone metadata inspection function call"
            }
            _ => "invalid 1C service function call",
        },
    )
}

fn word(token: &Token, value: &str) -> bool {
    matches!(&token.kind, Kind::Word(word) | Kind::Quoted(word) if word == value)
}

fn symbol(token: &Token, value: &str) -> bool {
    matches!(&token.kind, Kind::Symbol(symbol) if symbol == value)
}
