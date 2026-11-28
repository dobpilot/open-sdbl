use open_sdbl::metadata::{ExternalReport, ExternalReportSource, StoredValueRef};
use open_sdbl::query::{ColumnKind, CompiledQuery};
use open_sdbl_db::DatabaseDialect;

use super::{text_row, xml_source};
use crate::codec::ErrorFields;

pub(crate) fn find(
    report: &ExternalReport<'_>,
    filter: &str,
    budget: usize,
    row_limit: usize,
) -> Result<Vec<Vec<u8>>, ErrorFields> {
    let filter = filter.to_lowercase();
    let mut remaining = budget;
    let mut rows = Vec::new();
    for resource in report.resources() {
        let path = resource.path();
        if !path.to_lowercase().contains(&filter) {
            continue;
        }
        remaining = remaining
            .checked_sub(path.len() + 11 + size_of::<Vec<u8>>())
            .filter(|_| rows.len() < row_limit)
            .ok_or_else(limit_error)?;
        rows.push(text_row(path));
    }
    Ok(rows)
}

pub(crate) fn show(
    report: &ExternalReport<'_>,
    path: &str,
    limit: usize,
) -> Result<String, ErrorFields> {
    let mut path = path.to_lowercase();
    // The decoder lists the report's root before its children.
    if (path.starts_with("макеты.") || path.starts_with("формы."))
        && let Some(root) = report.resources().first()
    {
        path = format!("{}.{path}", root.path().to_lowercase());
    }
    let mut matches = report
        .resources()
        .iter()
        .filter(|item| item.path().to_lowercase() == path);
    let resource = matches
        .next()
        .ok_or_else(|| ErrorFields::error("42704", "external report path was not found"))?;
    if matches.next().is_some() {
        return Err(ErrorFields::error(
            "42725",
            "external report path is ambiguous",
        ));
    }
    let text = match resource.read().map_err(|_| unsupported())? {
        ExternalReportSource::Bsl(text) => Some(text),
        ExternalReportSource::Template(bytes) => xml_source(&bytes, limit),
        ExternalReportSource::Form { body, has_module } => {
            let text = xml_source(&body, limit);
            if text.is_none() && has_module {
                return Err(ErrorFields::error(
                    "0A000",
                    format!(
                        "form description is unavailable as XML, read {}.Модуль.bsl for its BSL",
                        resource.path()
                    ),
                ));
            }
            text
        }
    };
    text.ok_or_else(unsupported)
}

/// Bound the authorized result on the database side. One extra byte lets the
/// caller distinguish overflow from an exactly full value in the same read.
pub(crate) fn bound_storage_projection(
    query: &mut CompiledQuery,
    limit: usize,
) -> Result<(), ErrorFields> {
    let mut names = Vec::new();
    let mut projection = Vec::new();
    for (index, column) in query.columns.iter().enumerate() {
        let name = format!("c{index}");
        let expression = if query.forbidden_row_column == Some(index) {
            name.clone()
        } else if matches!(column.kind, ColumnKind::Binary { .. }) {
            format!("SUBSTRING({name}, 1, {})", limit + 1)
        } else {
            return Err(unsupported());
        };
        names.push(name);
        projection.push(expression);
    }
    query.sql = format!(
        "SELECT {} FROM ({}) AS storage({})",
        projection.join(", "),
        query.sql,
        names.join(", ")
    );
    Ok(())
}

pub(crate) fn parts_query(dialect: DatabaseDialect, reference: &StoredValueRef) -> String {
    let key = reference.key_hex();
    let length = reference.length;
    match dialect {
        DatabaseDialect::Postgres => format!(
            "SELECT CASE WHEN octet_length(f_data) <= {length} THEN f_data END \
             FROM binarydata WHERE f_key = decode('{key}', 'hex') ORDER BY f_off"
        ),
        DatabaseDialect::MsSql { .. } => format!(
            "SELECT CASE WHEN DATALENGTH([f_data]) <= {length} THEN CONVERT(varbinary(max), [f_data]) END \
             FROM [dbo].[BinaryData] WHERE [f_key] = 0x{key} ORDER BY [f_off]"
        ),
    }
}

pub(crate) fn unsupported() -> ErrorFields {
    ErrorFields::error("0A000", "unsupported or invalid external report resource")
}

pub(crate) fn limit_error() -> ErrorFields {
    ErrorFields::error("54000", "external report exceeds the gateway limit")
}
