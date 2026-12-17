//! SDBL report analysis over MCP and JSON HTTP.
mod config;
mod inspection;
mod partitioning;
mod queries;
mod sources;
mod transport;

use config::Config;
use open_sdbl_pgwire_client::{GatewayConfig, InspectionError, request::*};
use serde_json::{Value, json};
use std::sync::Arc;

struct App {
    queries: queries::Store,
    gateway: GatewayConfig,
    workers: tokio::sync::Semaphore,
}

// Keep protocol and HTTP routing independent of the wire service vocabulary.
macro_rules! proxy {
    ($($method:ident($input:ty)),*) => {
        impl App {
            $(
                async fn $method(&self, args: $input) -> Answer {
                    let result = self.gateway.connect().await?.$method(args).await?;
                    answer(result)
                }
            )*
        }
    }
}
proxy!(
    database_overview(Overview),
    list_objects(Search),
    list_enum_values(EnumValues),
    describe_object(Describe),
    relation_statistics(Relations)
);

fn answer(value: Value) -> Answer {
    if value.get("error").is_some() {
        Err(Failure(value))
    } else {
        Ok(value)
    }
}

fn validate_parameters(parameters: &[Parameter]) -> Result<(), Failure> {
    if !valid_lists(parameters) {
        return Err(Failure::new("invalid_parameter"));
    }
    for parameter in parameters {
        parameter.value.validate_reference(&parameter.name)?;
    }
    Ok(())
}

impl App {
    fn new(gateway: GatewayConfig) -> Self {
        Self {
            gateway,
            queries: Default::default(),
            workers: tokio::sync::Semaphore::new(4),
        }
    }

    async fn explain_query(&self, mut args: Explain) -> Answer {
        self.queries.resolve(&mut args.query)?;
        validate_parameters(&args.parameters)?;
        answer(self.gateway.connect().await?.explain_query(args).await?)
    }
    async fn validate_optimization(&self, mut args: Validate) -> Answer {
        self.queries.resolve(&mut args.original)?;
        self.queries.resolve(&mut args.candidate)?;
        validate_parameters(&args.parameters)?;
        answer(
            self.gateway
                .connect()
                .await?
                .validate_optimization(args)
                .await?,
        )
    }
}

#[derive(Debug)]
struct Failure(Value);
impl Failure {
    fn new(code: &str) -> Self {
        Self(json!({"error":code}))
    }
}
impl From<InvalidReference<'_>> for Failure {
    fn from(error: InvalidReference<'_>) -> Self {
        Self(json!(error))
    }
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
            InspectionError::DatabaseUnavailable => "database_unavailable",
            InspectionError::AuthenticationFailed => "authentication_failed",
            InspectionError::ConnectionPoolExhausted => "connection_pool_exhausted",
            InspectionError::QueryTimeout => "query_timeout",
            InspectionError::Cancelled => "cancelled",
            _ => "gateway_unavailable",
        })
    }
}

type Answer = Result<Value, Failure>;

const HELP: &str = "open-sdbl-mcp [--config PATH] [--check-config]
open-sdbl-mcp --openapi

  --config PATH   Load MCP TOML settings. SDBL_MCP_* variables override the file.
  --check-config  Check local settings and credentials without opening sockets.
  --openapi       Print the OpenAPI schema and exit.
  -h, --help      Show this help.

Example: open-sdbl-mcp --config /etc/open-sdbl/mcp.toml";

#[tokio::main]
async fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).peekable();
    let mut path = None;
    let mut check = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{HELP}");
                return Ok(());
            }
            Some("--openapi") if path.is_none() && !check && args.peek().is_none() => {
                print!("{}", transport::openapi_json());
                return Ok(());
            }
            Some("--config") if path.is_none() => {
                path = Some(std::path::PathBuf::from(
                    args.next()
                        .filter(|p| !p.is_empty() && !p.as_encoded_bytes().starts_with(b"--"))
                        .ok_or("--config requires a path")?,
                ));
            }
            Some("--check-config") if !check => check = true,
            _ => return Err("invalid arguments (see --help)".into()),
        }
    }
    let Config {
        gateway,
        bind,
        hosts,
        token,
    } = Config::load(path.as_deref())?;
    if check {
        println!("MCP configuration OK");
        return Ok(());
    }
    let app = Arc::new(App::new(gateway));
    let router = transport::router(app, hosts, token);
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|_| "bind failed")?;
    let address = listener
        .local_addr()
        .map_err(|_| "listener address unavailable")?;
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| "cannot register SIGTERM handler")?;
    eprintln!("open-sdbl-mcp listening on {address}");
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            #[cfg(unix)]
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {},
                _ = terminate.recv() => {},
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|_| "HTTP server failed".to_owned())
}

#[cfg(test)]
mod tests;
