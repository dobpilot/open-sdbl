//! Authorized report inspection through an open-sdbl pgwire gateway.
//!
//! The target is a gateway, even when its backing provider is SQL Server.
//! All inputs travel as bound text. Only report and processor roots are exposed.

use futures_util::TryStreamExt;
use tokio_postgres::Client;

const VARIANT: &str = "Справочник.ВариантыОтчетов";
const REGISTERED: &str = "Справочник.ДополнительныеОтчетыИОбработки";
const IDENTIFIER: &str = "Справочник.ИдентификаторыОбъектовМетаданных";
const MAIN: &str = "Макеты.ОсновнаяСхемаКомпоновкиДанных";
const MAX_ROWS: usize = 4096;
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// Sanitized service diagnostics. Hidden and absent rows are indistinguishable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InspectionError {
    /// Invalid link, object type or an out-of-scope resource.
    InvalidTarget,
    /// The gateway did not expose a matching resource.
    NotFound,
    /// The gateway refused the requested access.
    Denied,
    /// An ambiguous resource name needs disambiguation.
    Ambiguous,
    /// Select a declared DCS template explicitly.
    SelectTemplate,
    /// Unsupported representation, including binary resources.
    Unsupported,
    /// The service or local result budget was exceeded.
    Limit,
    /// The gateway could not establish or retain its provider session.
    DatabaseUnavailable,
    /// The configured gateway login was refused.
    AuthenticationFailed,
    /// The gateway reported a connection limit.
    ConnectionPoolExhausted,
    /// The statement exceeded its deadline.
    QueryTimeout,
    /// The gateway acknowledged an explicit cancellation.
    Cancelled,
    /// The gateway did not complete the request.
    Unavailable,
}

impl From<tokio_postgres::Error> for InspectionError {
    fn from(error: tokio_postgres::Error) -> Self {
        match error.code().map(|state| state.code()) {
            Some("08006") => Self::DatabaseUnavailable,
            Some("28000" | "28P01") => Self::AuthenticationFailed,
            Some("53300") => Self::ConnectionPoolExhausted,
            // pgwire uses the same SQLSTATE for cancellation and statement timeout.
            Some("57014")
                if error.as_db_error().is_some_and(|db| {
                    db.message() == "canceling statement due to user request"
                }) =>
            {
                Self::Cancelled
            }
            Some("57014") => Self::QueryTimeout,
            Some("42501") => Self::Denied,
            Some("42704") => Self::NotFound,
            Some("42725") => Self::Ambiguous,
            Some("22023" | "22021") => Self::InvalidTarget,
            Some("0A000" | "2200M") => Self::Unsupported,
            Some("54000") => Self::Limit,
            _ => Self::Unavailable,
        }
    }
}

type Result<T> = std::result::Result<T, InspectionError>;

/// One query dataset in original DCS traversal order.
pub struct Dataset {
    /// Optional dataset name.
    pub name: Option<String>,
    /// Original SDBL, without execution or substitutions.
    pub query: String,
}

/// One resolved report or processor on the caller's authenticated connection.
pub struct GatewayReport<'a> {
    client: &'a Client,
    root: String,
    paths: Vec<String>,
    external: Option<String>,
    main: Option<String>,
}

// Limit the retained data even if the gateway has a larger operator budget.
async fn rows<const N: usize>(
    client: &Client,
    sql: &'static str,
    params: [&str; N],
) -> Result<Vec<tokio_postgres::Row>> {
    let stream = client.query_raw(sql, params).await?;
    tokio::pin!(stream);
    let mut budget = MAX_BYTES;
    let mut result = Vec::new();
    while let Some(row) = stream.try_next().await? {
        if result.len() >= MAX_ROWS {
            return Err(InspectionError::Limit);
        }
        for i in 0..row.len() {
            let field = row.try_get::<_, Option<&str>>(i)?;
            budget = budget
                .checked_sub(field.map_or(0, str::len))
                .ok_or(InspectionError::Limit)?;
        }
        result.push(row);
    }
    Ok(result)
}

pub(crate) async fn scalar<const N: usize>(
    client: &Client,
    sql: &'static str,
    params: [&str; N],
) -> Result<Option<String>> {
    let rows = rows(client, sql, params).await?;
    match rows.as_slice() {
        [row] => Ok(row.try_get(0)?),
        [] => Ok(None),
        _ => Err(InspectionError::Ambiguous),
    }
}

fn root_name(target: &str) -> Result<String> {
    let (kind, name) = target
        .split_once('.')
        .ok_or(InspectionError::InvalidTarget)?;
    let kind = match kind.to_lowercase().as_str() {
        "отчет" | "отчёт" => "Отчет",
        "обработка" => "Обработка",
        _ => return Err(InspectionError::InvalidTarget),
    };
    if name.is_empty() || !name.chars().all(|c| c == '_' || c.is_alphanumeric()) {
        return Err(InspectionError::InvalidTarget);
    }
    Ok(format!("{kind}.{name}"))
}

async fn reference_type(client: &Client, link: &str) -> Result<String> {
    scalar(client, "SELECT onec_ref_type($1)", [link])
        .await?
        .ok_or(InspectionError::InvalidTarget)
}

enum Target {
    Configuration(String),
    Registered(String),
}

async fn resolve_target(client: &Client, target: &str) -> Result<Target> {
    if target.len() > 4096 || target.contains('\0') {
        return Err(InspectionError::InvalidTarget);
    }
    if !target.starts_with("e1cib/data/") {
        return root_name(target).map(Target::Configuration);
    }
    let kind = reference_type(client, target).await?;
    if kind == REGISTERED {
        return Ok(Target::Registered(target.to_owned()));
    }
    if kind != VARIANT {
        return Err(InspectionError::InvalidTarget);
    }
    let link = scalar(
        client,
        "SELECT onec_get_attribute_text($1, 'Отчет')",
        [target],
    )
    .await?
    .ok_or(InspectionError::NotFound)?;
    match reference_type(client, &link).await?.as_str() {
        REGISTERED => Ok(Target::Registered(link)),
        IDENTIFIER => {
            let owner = scalar(
                client,
                "SELECT onec_get_attribute_text($1, 'ПолноеИмя')",
                [&link],
            )
            .await?
            .ok_or(InspectionError::NotFound)?;
            root_name(&owner).map(Target::Configuration)
        }
        _ => Err(InspectionError::Unsupported),
    }
}

fn belongs(root: &str, path: &str) -> bool {
    path.to_lowercase()
        .strip_prefix(&root.to_lowercase())
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('.'))
}

impl<'a> GatewayReport<'a> {
    /// Resolve a variant or registered e1cib link, or a built-in report or processor.
    /// No source bytes are retained between calls.
    ///
    /// # Errors
    /// Returns an error when the target is invalid, hidden or inaccessible.
    pub async fn resolve(client: &'a Client, target: &str) -> Result<Self> {
        let (root, external, main, found) = match resolve_target(client, target).await? {
            Target::Registered(link) => {
                let found = rows(
                    client,
                    "SELECT * FROM onec_find_external($1)",
                    [link.as_str()],
                )
                .await?;
                let first = found.first().ok_or(InspectionError::NotFound)?;
                let root = first.try_get::<_, String>(0)?;
                let Some(("ВнешнийОтчет" | "ВнешняяОбработка", name)) = root.split_once('.')
                else {
                    return Err(InspectionError::InvalidTarget);
                };
                if name.is_empty() || name.contains('.') {
                    return Err(InspectionError::InvalidTarget);
                }
                (root, Some(link), None, found)
            }
            Target::Configuration(root) => {
                let found = rows(
                    client,
                    "SELECT * FROM onec_find_metadata($1)",
                    [root.as_str()],
                )
                .await?;
                let main = if root.starts_with("Отчет.") {
                    // Some configuration profiles expose BSL and named templates
                    // without exposing the main-schema property.
                    match scalar(
                        client,
                        "SELECT onec_get_metadata_ref($1, 'ОсновнаяСхемаКомпоновкиДанных')",
                        [root.as_str()],
                    )
                    .await
                    {
                        Ok(main) => main,
                        Err(InspectionError::Unsupported) => None,
                        Err(error) => return Err(error),
                    }
                } else {
                    None
                };
                (root, None, main, found)
            }
        };
        let mut paths = Vec::new();
        for row in found {
            let path = row.try_get::<_, String>(0)?;
            if belongs(&root, &path) {
                paths.push(path)
            }
        }
        if paths.is_empty() {
            return Err(InspectionError::NotFound);
        }
        if main.as_ref().is_some_and(|path| !belongs(&root, path)) {
            return Err(InspectionError::InvalidTarget);
        }
        Ok(Self {
            client,
            root,
            paths,
            external,
            main,
        })
    }

    /// The logical name of the selected object.
    pub fn root(&self) -> &str {
        &self.root
    }

    /// All declared paths within this object, including non-text resources.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    /// The assigned main template of a configuration report, when known.
    pub fn main_schema(&self) -> Option<&str> {
        self.main.as_deref()
    }

    /// Resolve a discovered full path or a path relative to the selected root.
    ///
    /// # Errors
    /// Rejects missing or ambiguous resources.
    pub fn resource(&self, path: &str) -> Result<&str> {
        let path = if belongs(&self.root, path) {
            path.to_lowercase()
        } else {
            format!("{}.{}", self.root, path).to_lowercase()
        };
        let mut matches = self
            .paths
            .iter()
            .filter(|candidate| candidate.to_lowercase() == path);
        let selected = matches.next().ok_or(InspectionError::NotFound)?;
        if matches.next().is_some() {
            return Err(InspectionError::Ambiguous);
        }
        Ok(selected)
    }

    /// Open a declared module, XML form or template without executing it.
    ///
    /// # Errors
    /// Fails for a missing, denied, unsupported or oversized source.
    pub async fn source(&self, path: &str) -> Result<String> {
        let path = self.resource(path)?;
        match &self.external {
            Some(link) => {
                scalar(
                    self.client,
                    "SELECT onec_show_external($1, $2)",
                    [link.as_str(), path],
                )
                .await?
            }
            None => scalar(self.client, "SELECT onec_show_metadata($1)", [path]).await?,
        }
        .ok_or(InspectionError::NotFound)
    }

    /// Extract ordered queries from an explicit template or the configured main
    /// schema. Registered files can also use the conventional template name.
    ///
    /// # Errors
    /// Fails when no template can be selected or it is not a readable DCS.
    pub async fn datasets(&self, path: Option<&str>) -> Result<(&str, Vec<Dataset>)> {
        let path = match path.or(self.main.as_deref()) {
            Some(path) => self.resource(path)?,
            None if self.external.is_some() => self.resource(MAIN).map_err(|e| match e {
                InspectionError::NotFound => InspectionError::SelectTemplate,
                other => other,
            })?,
            None => return Err(InspectionError::SelectTemplate),
        };
        if !path
            .to_lowercase()
            .starts_with(&format!("{}.макеты.", self.root.to_lowercase()))
        {
            return Err(InspectionError::InvalidTarget);
        }
        let found = match &self.external {
            Some(link) => {
                rows(
                    self.client,
                    "SELECT * FROM onec_dcs_queries(onec_show_external($1, $2))",
                    [link.as_str(), path],
                )
                .await?
            }
            None => {
                rows(
                    self.client,
                    "SELECT * FROM onec_dcs_queries(onec_show_metadata($1))",
                    [path],
                )
                .await?
            }
        };
        let mut datasets = Vec::with_capacity(found.len());
        for row in found {
            datasets.push(Dataset {
                name: row.try_get(0)?,
                query: row.try_get(1)?,
            });
        }
        Ok((path, datasets))
    }
}
