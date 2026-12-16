//! Server-side report navigation. The model never gets a general-purpose
//! connection, attribute reader or report executor.
use crate::{Answer, App, Failure};
use open_sdbl_pgwire_client::InspectionError;
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    /// An e1cib/data/ link to ВариантыОтчетов or ДополнительныеОтчетыИОбработки,
    /// or an exact configuration name such as Отчет.Продажи or Обработка.Импорт.
    report: String,
    #[serde(default)]
    offset: usize,
    // Advertise optional inputs by omission for single-type tool importers.
    #[schemars(range(min = 1, max = 100), extend("type" = "integer"))]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// The original report link or configuration name passed to report_resources.
    report: String,
    /// A declared full or relative module, form or template path. Omit for the object module.
    #[schemars(extend("type" = "string"))]
    path: Option<String>,
    /// Unicode character offset. Start at zero and follow next_offset.
    #[serde(default)]
    offset: usize,
    #[schemars(range(min = 1, max = 32768), extend("type" = "integer"))]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Datasets {
    /// The original report link or configuration name passed to report_resources.
    report: String,
    /// Declared template path, e.g. Макеты.СхемаПродаж. Omit to use the main schema.
    #[schemars(extend("type" = "string"))]
    path: Option<String>,
    /// Zero-based index in the ordered query datasets, including nested datasets.
    #[serde(default)]
    dataset_index: usize,
    /// Unicode character offset within the selected query.
    #[serde(default)]
    offset: usize,
    #[schemars(range(min = 1, max = 32768), extend("type" = "integer"))]
    limit: Option<usize>,
}

impl From<InspectionError> for Failure {
    fn from(error: InspectionError) -> Self {
        Self::new(match error {
            InspectionError::InvalidTarget => "invalid_report_or_template",
            InspectionError::NotFound => "report_or_resource_unavailable",
            InspectionError::Denied => "report_access_denied",
            InspectionError::SelectTemplate => "select_template_from_report_resources",
            InspectionError::Ambiguous => "ambiguous_resource",
            InspectionError::Unsupported => "unsupported_report_resource",
            InspectionError::Limit => "report_limit_exceeded",
            _ => "gateway_unavailable",
        })
    }
}

fn page(
    total: usize,
    offset: usize,
    limit: usize,
    max: usize,
) -> Result<(usize, Option<usize>), Failure> {
    if offset > total || !(1..=max).contains(&limit) {
        return Err(Failure::new("invalid_page"));
    }
    let end = offset.saturating_add(limit).min(total);
    Ok((end, (end < total).then_some(end)))
}

fn chunk(text: &str, offset: usize, limit: Option<usize>, key: &str) -> Answer {
    let total = text.chars().count();
    let (end, next) = page(total, offset, limit.unwrap_or(8192), 32768)?;
    let part = text
        .chars()
        .skip(offset)
        .take(end - offset)
        .collect::<String>();
    Ok(json!({(key):part,"offset":offset,"total_chars":total,"next_offset":next}))
}

fn parameters(mut query: &str) -> Option<Vec<String>> {
    let mut names = Vec::<String>::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut depth = 0usize;
    let mut lexer = open_sdbl::Lexer::new(query);
    while let Some(result) = lexer.next() {
        let token = match result {
            Ok(token) => token,
            Err(error) => {
                // Only resume across DCS delimiters outside strings and comments.
                // The core lexer stops at the first unsupported character.
                match error.kind {
                    open_sdbl::DiagnosticKind::UnexpectedCharacter('{') => depth += 1,
                    open_sdbl::DiagnosticKind::UnexpectedCharacter('}') => {
                        depth = depth.checked_sub(1)?
                    }
                    _ => return None,
                }
                query = &query[error.offset + 1..];
                lexer = open_sdbl::Lexer::new(query);
                continue;
            }
        };
        if token.kind == open_sdbl::TokenKind::Parameter {
            let name = token.lexeme.trim_start_matches('&');
            if name.len() > 256 {
                return None;
            }
            if seen.insert(name.to_lowercase()) {
                if names.len() >= 128 {
                    return None;
                }
                names.push(name.to_owned())
            }
        }
    }
    (depth == 0).then_some(names)
}

impl App {
    pub async fn report_resources(&self, args: Resources) -> Answer {
        let gateway = self.gateway.connect().await?;
        let report = gateway.gateway_report(&args.report).await?;
        let paths = report.paths();
        let (end, next) = page(paths.len(), args.offset, args.limit.unwrap_or(50), 100)?;
        Ok(json!({
            "root":report.root(),"main_schema":report.main_schema(),
            "paths":&paths[args.offset..end],"total":paths.len(),"offset":args.offset,"next_offset":next
        }))
    }

    pub async fn report_source(&self, args: Source) -> Answer {
        let gateway = self.gateway.connect().await?;
        let report = gateway.gateway_report(&args.report).await?;
        let path = report.resource(args.path.as_deref().unwrap_or(report.root()))?;
        let text = report.source(path).await?;
        let mut output = chunk(&text, args.offset, args.limit, "text")?;
        output["root"] = json!(report.root());
        output["path"] = json!(path);
        Ok(output)
    }

    pub async fn report_datasets(&self, args: Datasets) -> Answer {
        let gateway = self.gateway.connect().await?;
        let report = gateway.gateway_report(&args.report).await?;
        let (path, sets) = report.datasets(args.path.as_deref()).await?;
        let mut output = match sets.get(args.dataset_index) {
            None if sets.is_empty() && args.dataset_index == 0 && args.offset == 0 => {
                json!({"query":null,"next_offset":null})
            }
            None => return Err(Failure::new("invalid_dataset_index")),
            Some(set) => {
                let mut part = chunk(&set.query, args.offset, args.limit, "query")?;
                part["name"] = json!(set.name);
                part["parameters"] = json!(parameters(&set.query));
                part["dataset_index"] = json!(args.dataset_index);
                part
            }
        };
        output["dataset_count"] = json!(sets.len());
        output["root"] = json!(report.root());
        output["path"] = json!(path);
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dcs_parameters_span_optional_clauses() {
        let query = r#"ВЫБРАТЬ &До, "{ &Строка" // } &Комментарий
            {ВЫБРАТЬ Поле.*}
            ИЗ Источник {ЛЕВОЕ СОЕДИНЕНИЕ Таблица ПО Таблица.Код = &Код}
            {ГДЕ Поле = &ЦФО {И Дата < &до}}
            ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ &После"#;
        assert_eq!(parameters(query).unwrap(), ["До", "Код", "ЦФО", "После"]);
        for invalid in ["{&А", "&А}", "{&А} &", "{&А} @", "{&А} \""] {
            assert_eq!(parameters(invalid), None);
        }
    }

    #[test]
    fn chunks_and_parameters_preserve_source() {
        let text = "А😀\nЁ";
        let a = chunk(text, 0, Some(2), "text").unwrap();
        assert_eq!(a["text"], "А😀");
        assert_eq!(a["next_offset"], 2);
        let b = chunk(text, 2, Some(2), "text").unwrap();
        assert_eq!(b["text"], "\nЁ");
        assert!(b["next_offset"].is_null());
        assert!(chunk(text, 5, None, "query").is_err());
        assert!(chunk(text, 0, Some(0), "text").is_err());
        assert_eq!(
            parameters("ВЫБРАТЬ &Дата, &дата, &ЦФО, \"&Строка\" // &НеПараметр").unwrap(),
            ["Дата", "ЦФО"]
        );
    }
}
