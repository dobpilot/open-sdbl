//! Exercise startup with child-only environments. Tests never change process-wide secrets.
use std::{fs, path::Path, process::Command};

const TOKEN: &str = "test-only-bearer-credential-for-config";
const PASSWORD: &str = "example-test-password";

fn binary() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_open-sdbl-mcp"));
    for key in std::env::vars_os().map(|(k, _)| k) {
        if key.to_string_lossy().starts_with("SDBL_MCP_") {
            cmd.env_remove(key);
        }
    }
    cmd
}

fn check(path: &Path) -> Command {
    let mut cmd = binary();
    cmd.arg("--check-config").arg("--config").arg(path);
    cmd
}

fn assert_result(cmd: &mut Command, ok: bool) {
    let out = cmd.output().unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!log.contains(TOKEN) && !log.contains(PASSWORD));
    assert_eq!(out.status.success(), ok, "{log}");
    if ok {
        assert_eq!(log.trim(), "MCP configuration OK");
    }
}

#[test]
fn file_paths_are_relative_and_environment_overrides_are_validated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("instance.toml");
    fs::write(
        &path,
        r#"
        listen="127.0.0.1:8081"
        allowed_host="analytics.example.org"
        database="demo"
        token_file="token"
        pgwire_host="127.0.0.1"
        pgwire_user="Аналитик"
        pgwire_insecure_loopback=true
        pgwire_password_file="password"
    "#,
    )
    .unwrap();
    fs::write(dir.path().join("token"), format!("{TOKEN}\n")).unwrap();
    fs::write(dir.path().join("password"), format!("{PASSWORD}\r\n")).unwrap();
    assert_result(&mut check(&path), true);
    for (name, value) in [
        ("SDBL_MCP_PGWIRE_PORT", "65536"),
        ("SDBL_MCP_PGWIRE_HOST", "example.org"),
        ("SDBL_MCP_BIND", "invalid"),
        ("SDBL_MCP_ALLOWED_HOST", "a/b"),
        ("SDBL_MCP_TOKEN", "short"),
        ("SDBL_MCP_PGWIRE_PASSWORD", ""),
    ] {
        assert_result(check(&path).env(name, value), false);
    }
    assert_result(
        check(&path)
            .env("SDBL_MCP_PGWIRE_HOST", "example.org")
            .env("SDBL_MCP_PGWIRE_INSECURE_LOOPBACK", "0"),
        true,
    );
    assert_result(
        check(&path)
            .env("SDBL_MCP_TOKEN_FILE", dir.path().join("missing"))
            .env("SDBL_MCP_TOKEN", TOKEN),
        false,
    );
}

#[test]
fn environment_only_and_strict_toml() {
    let mut cmd = binary();
    cmd.arg("--check-config")
        .env("SDBL_MCP_TOKEN", TOKEN)
        .env("SDBL_MCP_DATABASE", "demo")
        .env("SDBL_MCP_PGWIRE_HOST", "gateway.example.org")
        .env("SDBL_MCP_PGWIRE_USER", "reader")
        .env("SDBL_MCP_PGWIRE_PASSWORD", PASSWORD);
    assert_result(&mut cmd, true);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.toml");
    cmd.arg("--config").arg(&path);
    assert_result(&mut cmd, false);
    for text in [
        "pgwire_port='5433'",
        "pgwire_port=65536",
        "pgwire_insecure_loopback=1",
        "pgwire_user='example-test-password",
        "typo=42",
        "token='test-only-bearer-credential-for-config'",
        "pgwire_password='example-test-password'",
        "listen='127.0.0.1:80'\nbind='127.0.0.1:81'",
    ] {
        fs::write(&path, text).unwrap();
        assert_result(&mut cmd, false);
    }
    fs::write(
        &path,
        "pgwire_port=5434\ntoken_file='missing'\npgwire_password_file='missing'",
    )
    .unwrap();
    assert_result(&mut cmd, true);
    assert_result(cmd.arg("--config").arg(&path), false);
}

#[test]
fn offline_cli_options() {
    for flag in ["--help", "-h", "--openapi"] {
        assert!(binary().arg(flag).output().unwrap().status.success());
    }
    for args in [
        vec!["--config"],
        vec!["--config", "--check-config"],
        vec!["--openapi", "extra"],
        vec!["--check-config", "--check-config"],
    ] {
        assert_result(binary().args(args), false);
    }
}

#[test]
fn shipped_config_accepts_credential_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let token = dir.path().join("token");
    let password = dir.path().join("password");
    fs::write(&token, TOKEN).unwrap();
    fs::write(&password, PASSWORD).unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/mcp.toml");
    assert_result(
        check(&path)
            .env("SDBL_MCP_TOKEN_FILE", token)
            .env("SDBL_MCP_PGWIRE_PASSWORD_FILE", password),
        true,
    );
}
