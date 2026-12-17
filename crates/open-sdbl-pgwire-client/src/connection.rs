use crate::{GatewayReport, InspectionError, reports::scalar, request::*};
use rustls::{
    RootCertStore,
    pki_types::{CertificateDer, pem::PemObject},
};
use serde_json::Value;
use std::{net::IpAddr, path::PathBuf};
use tokio_postgres::{Client, Config, config::SslMode};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, InspectionError>;

/// One gateway login. Plaintext is limited to explicit numeric loopback addresses.
pub struct GatewayConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub database: String,
    pub password: Zeroizing<String>,
    pub ca_file: Option<PathBuf>,
    pub insecure_loopback: bool,
}

/// An authenticated connection with no arbitrary SQL entry point.
pub struct GatewayClient {
    client: Client,
    driver: tokio::task::JoinHandle<()>,
}

impl Drop for GatewayClient {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

impl GatewayConfig {
    pub async fn connect(&self) -> Result<GatewayClient> {
        let mut cfg = Config::new();
        cfg.host(&self.host)
            .port(self.port)
            .user(&self.user)
            .dbname(&self.database)
            .password(self.password.as_bytes());
        if self.insecure_loopback {
            if !self.host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) {
                return Err(InspectionError::Unavailable);
            }
            let (client, connection) = cfg
                .ssl_mode(SslMode::Disable)
                .connect(tokio_postgres::NoTls)
                .await?;
            return Ok(GatewayClient {
                client,
                driver: tokio::spawn(async move {
                    let _ = connection.await;
                }),
            });
        }
        let file = self.ca_file.clone();
        let tls = tokio::task::spawn_blocking(move || {
            let mut roots = RootCertStore::empty();
            if let Some(path) = file {
                for cert in CertificateDer::pem_file_iter(path).ok()? {
                    roots.add(cert.ok()?).ok()?;
                }
            } else {
                roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            }
            if roots.is_empty() {
                return None;
            }
            let config = rustls::ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth();
            Some(tokio_postgres_rustls::MakeRustlsConnect::new(config))
        })
        .await
        .ok()
        .flatten()
        .ok_or(InspectionError::Unavailable)?;
        let (client, connection) = cfg.ssl_mode(SslMode::Require).connect(tls).await?;
        Ok(GatewayClient {
            client,
            driver: tokio::spawn(async move {
                let _ = connection.await;
            }),
        })
    }
}

fn encode(input: impl serde::Serialize) -> Result<String> {
    serde_json::to_string(&input).map_err(|_| InspectionError::Unsupported)
}

impl GatewayClient {
    pub async fn gateway_report(&self, target: &str) -> Result<GatewayReport<'_>> {
        GatewayReport::resolve(&self.client, target).await
    }
    async fn call<const N: usize>(&self, sql: &'static str, params: [&str; N]) -> Result<Value> {
        let data = scalar(&self.client, sql, params)
            .await?
            .ok_or(InspectionError::Unavailable)?;
        if data.len() > 512 * 1024 {
            return Err(InspectionError::Limit);
        }
        serde_json::from_str(&data).map_err(|_| InspectionError::Unavailable)
    }
    pub async fn database_overview(&self, _: Overview) -> Result<Value> {
        self.call("SELECT onec_database_overview()", []).await
    }
    pub async fn list_objects(&self, args: Search) -> Result<Value> {
        self.call("SELECT onec_list_objects($1)", [&encode(args)?])
            .await
    }
    pub async fn list_enum_values(&self, args: EnumValues) -> Result<Value> {
        self.call("SELECT onec_list_enum_values($1)", [&encode(args)?])
            .await
    }
    pub async fn describe_object(&self, args: Describe) -> Result<Value> {
        self.call("SELECT onec_describe_object($1)", [&encode(args)?])
            .await
    }
    pub async fn relation_statistics(&self, args: Relations) -> Result<Value> {
        self.call("SELECT onec_relation_statistics($1)", [&encode(args)?])
            .await
    }
    pub async fn explain_query(&self, args: Explain) -> Result<Value> {
        self.call("SELECT onec_explain_query($1)", [&encode(args)?])
            .await
    }
    pub async fn validate_optimization(&self, args: Validate) -> Result<Value> {
        let options = CompareOptions {
            parameters: args.parameters,
            ordered: args.ordered,
            compare_rows: args.compare_rows,
        };
        self.call(
            "SELECT onec_compare_queries($1,$2,$3)",
            [&args.original, &args.candidate, &encode(options)?],
        )
        .await
    }
}
