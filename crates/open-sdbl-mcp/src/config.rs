//! One startup configuration for interactive use and systemd services.
use open_sdbl_pgwire_client::GatewayConfig;
use serde::Deserialize;
use std::{
    env, fs,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    str::FromStr,
};

/// Only paths to secrets are accepted in a TOML file.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    #[serde(alias = "bind")]
    listen: Option<SocketAddr>,
    allowed_host: Option<String>,
    database: Option<String>,
    token_file: Option<PathBuf>,
    pgwire_host: Option<String>,
    pgwire_port: Option<u16>,
    pgwire_user: Option<String>,
    pgwire_password_file: Option<PathBuf>,
    pgwire_ca_file: Option<PathBuf>,
    pgwire_insecure_loopback: Option<bool>,
}

pub struct Config {
    pub gateway: GatewayConfig,
    pub bind: SocketAddr,
    pub token: String,
    pub hosts: Vec<String>,
}

fn setting<T: FromStr>(name: &'static str, file: Option<T>) -> Result<Option<T>, &'static str> {
    match env::var(name) {
        Ok(value) => value.parse().map(Some).map_err(|_| name),
        Err(env::VarError::NotPresent) => Ok(file),
        Err(env::VarError::NotUnicode(_)) => Err(name),
    }
}

fn required(name: &'static str, file: Option<String>) -> Result<String, &'static str> {
    setting(name, file)?
        .filter(|s| !s.trim().is_empty())
        .ok_or(name)
}

fn secret(
    name: &'static str,
    file_name: &'static str,
    file: Option<PathBuf>,
) -> Result<String, &'static str> {
    // A service can override the TOML path with either form of environment credential.
    let path = match env::var_os(file_name) {
        Some(path) => PathBuf::from(path),
        None if env::var_os(name).is_some() => return required(name, None),
        None => file.ok_or(file_name)?,
    };
    fs::read_to_string(path)
        .map_err(|_| file_name)
        .map(|s| s.trim_end_matches(['\r', '\n']).to_owned())
}

impl Settings {
    fn read(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("cannot read MCP configuration ({})", e.kind()))?;
        // Never render toml::de::Error directly. Its source excerpt could include a secret.
        let mut settings: Self = toml::from_str(&text).map_err(|e| {
            let line = e.span().map(|s| {
                text.as_bytes()[..s.start]
                    .iter()
                    .filter(|&&b| b == b'\n')
                    .count()
                    + 1
            });
            match line {
                Some(n) => {
                    format!("invalid MCP configuration at line {n} (check field names and types)")
                }
                None => "invalid MCP configuration".to_owned(),
            }
        })?;
        let base = path.parent().unwrap_or(Path::new("."));
        for file in [
            &mut settings.token_file,
            &mut settings.pgwire_password_file,
            &mut settings.pgwire_ca_file,
        ]
        .into_iter()
        .flatten()
        {
            *file = base.join(&*file);
        }
        Ok(settings)
    }

    pub(super) fn gateway(self, database: String) -> Result<GatewayConfig, &'static str> {
        let host = required("SDBL_MCP_PGWIRE_HOST", self.pgwire_host)?;
        let insecure_loopback =
            match setting::<String>("SDBL_MCP_PGWIRE_INSECURE_LOOPBACK", None)?.as_deref() {
                Some("1" | "true") => true,
                Some("0" | "false") => false,
                None => self.pgwire_insecure_loopback.unwrap_or(false),
                _ => return Err("SDBL_MCP_PGWIRE_INSECURE_LOOPBACK"),
            };
        if insecure_loopback && !host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) {
            return Err("plaintext pgwire requires a numeric loopback address");
        }
        let port = setting("SDBL_MCP_PGWIRE_PORT", self.pgwire_port)?.unwrap_or(5433);
        if port == 0 {
            return Err("SDBL_MCP_PGWIRE_PORT");
        }
        let user = required("SDBL_MCP_PGWIRE_USER", self.pgwire_user)?;
        let ca_file = env::var_os("SDBL_MCP_PGWIRE_CA_FILE")
            .map(PathBuf::from)
            .or(self.pgwire_ca_file);
        if let Some(path) = &ca_file {
            fs::File::open(path)
                .and_then(|f| f.metadata())
                .ok()
                .filter(|m| m.is_file() && m.len() > 0)
                .ok_or("SDBL_MCP_PGWIRE_CA_FILE")?;
        }
        let password = secret(
            "SDBL_MCP_PGWIRE_PASSWORD",
            "SDBL_MCP_PGWIRE_PASSWORD_FILE",
            self.pgwire_password_file,
        )?;
        if password.is_empty() {
            return Err("empty pgwire password");
        }
        Ok(GatewayConfig {
            host,
            port,
            database,
            user,
            password: password.into(),
            insecure_loopback,
            ca_file,
        })
    }
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, String> {
        let mut settings = path.map(Settings::read).transpose()?.unwrap_or_default();
        let token = secret(
            "SDBL_MCP_TOKEN",
            "SDBL_MCP_TOKEN_FILE",
            settings.token_file.take(),
        )?;
        if !(32..=512).contains(&token.len()) || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("invalid bearer secret".into());
        }
        let bind = setting("SDBL_MCP_BIND", settings.listen)?
            .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 8080)));
        let mut hosts = vec!["localhost".to_owned(), "127.0.0.1".into(), "[::1]".into()];
        if let Some(host) = setting("SDBL_MCP_ALLOWED_HOST", settings.allowed_host.take())? {
            if host.is_empty()
                || !host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
            {
                return Err("SDBL_MCP_ALLOWED_HOST".into());
            }
            hosts.push(host);
        }
        let database = required("SDBL_MCP_DATABASE", settings.database.take())?;
        Ok(Self {
            gateway: settings.gateway(database)?,
            bind,
            hosts,
            token,
        })
    }
}
