use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn lexes_standard_input() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args(["lex", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all("ВЫБРАТЬ &Имя".as_bytes())
        .unwrap();

    let output = child.wait_with_output().unwrap();

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "1:1\tKEYWORD(SELECT)\tВЫБРАТЬ\n1:9\tPARAMETER\t&Имя\n"
    );
}

#[test]
fn returns_a_positional_diagnostic() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args(["lex", "-"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"\"unfinished")
        .unwrap();

    let output = child.wait_with_output().unwrap();

    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("1:1: unterminated string literal")
    );
}

#[test]
fn lexes_a_named_file() {
    let path = std::env::temp_dir().join(format!("open-sdbl-{}.sdbl", std::process::id()));
    std::fs::write(&path, "SELECT Code").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args(["lex", path.to_str().unwrap()])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "1:1\tKEYWORD(SELECT)\tSELECT\n1:8\tIDENTIFIER\tCode\n"
    );
}

#[test]
fn closed_stdout_pipe_is_quiet_success() {
    let path =
        std::env::temp_dir().join(format!("open-sdbl-broken-pipe-{}.sdbl", std::process::id()));
    std::fs::write(&path, "SELECT ".repeat(10_000)).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args(["lex", path.to_str().unwrap()])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let status = child.wait().unwrap();
    std::fs::remove_file(path).unwrap();

    assert!(status.success());
}

#[test]
fn rejects_conflicting_mssql_trust_settings_before_warning() {
    let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args([
            "metadata",
            "mssql",
            "--host",
            "db",
            "--database",
            "test",
            "--user",
            "reader",
            "--trust-server-certificate",
            "--trust-ca-file",
            "company-ca.pem",
        ])
        .output()
        .unwrap();

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("WARN"));
    assert!(stderr.contains("mutually exclusive"));
}

#[test]
fn serve_refuses_a_network_listener_without_tls_before_connecting() {
    let started = std::time::Instant::now();
    let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args([
            "serve",
            "postgres",
            // An address nobody answers on: the command must not try it.
            "--host",
            "192.0.2.1",
            "--database",
            "unf",
            "--user",
            "reader",
            "--listen",
            "0.0.0.0:5433",
        ])
        .env_remove("PGPASSWORD")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("without TLS"), "{stderr}");
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn serve_rejects_the_old_unrestricted_access_flag() {
    let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args([
            "serve",
            "postgres",
            "--host",
            "db",
            "--database",
            "test",
            "--user",
            "reader",
            "--unrestricted-access",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--unrestricted-access"));
}

#[test]
fn serve_argument_errors_are_usage_errors() {
    for arguments in [
        &["serve"][..],
        &["serve", "oracle"],
        &["serve", "postgres", "--host", "db"],
        &[
            "serve",
            "postgres",
            "--host",
            "db",
            "--database",
            "unf",
            "--user",
            "u",
            "--tls-cert",
            "c.pem",
        ],
        &[
            "serve",
            "postgres",
            "--host",
            "db",
            "--database",
            "unf",
            "--user",
            "u",
            "--unknown",
            "x",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
            .args(arguments)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
    }
    let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args(["serve", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--tls-cert") && help.contains("serve <postgres|mssql>"));
}

#[test]
fn connection_commands_accept_gateway_config_and_validate_connection() {
    let path = std::env::temp_dir().join(format!("open-sdbl-config-{}.toml", std::process::id()));
    std::fs::write(
        &path,
        r#"
provider = "mssql"
host = "db"
database = "erp"
user = "reader"
trust_server_certificate = true
trust_ca_file = "ca.pem"
listen = "0.0.0.0:5433"
allow_insecure_network = true
session_params = ["X=1"]
"#,
    )
    .unwrap();
    for command in ["console", "metadata", "repl"] {
        let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
            .arg(command)
            .arg("--config")
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("mutually exclusive"), "{command}: {stderr}");
        let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
            .arg(command)
            .arg("--config")
            .arg(&path)
            .arg("--query-timeout-ms=300000")
            .output()
            .unwrap();
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("cannot be combined")
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn gateway_options_cannot_supply_a_missing_query_timeout_value() {
    let output = Command::new(env!("CARGO_BIN_EXE_open-sdbl"))
        .args([
            "serve",
            "postgres",
            "--host=db",
            "--database=test",
            "--user=reader",
            "--query-timeout-ms",
            "--listen",
            "127.0.0.1:0",
            "300000",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid option-like") && stderr.contains("--query-timeout-ms"),
        "{stderr}"
    );
}

#[tokio::test]
async fn postgres_startup_receives_the_cli_or_toml_query_timeout() {
    use std::time::Duration;
    use tokio::io::AsyncReadExt as _;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let path = std::env::temp_dir().join(format!("open-sdbl-limits-{}.toml", std::process::id()));
    std::fs::write(
        &path,
        format!(
            "provider = 'postgres'\nhost = '127.0.0.1'\nport = {port}\ndatabase = 'test'\n\
             user = 'reader'\ntls_mode = 'disable'\nlisten = '127.0.0.1:0'\n\
             query_timeout_ms = 300_001\n"
        ),
    )
    .unwrap();

    for (command, from_toml, milliseconds) in [
        ("metadata", false, 300_000),
        ("console", false, 300_000),
        ("repl", false, 300_000),
        ("serve", false, 300_000),
        ("serve", true, 300_001),
    ] {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_open-sdbl"));
        cli.arg(command);
        if from_toml {
            cli.arg("--config").arg(&path);
        } else {
            cli.args([
                "postgres",
                "--host=127.0.0.1",
                "--database=test",
                "--user=reader",
                "--tls-mode=disable",
                "--connection-timeout-ms=2000",
                "--query-timeout-ms",
                "300000",
            ]);
            cli.arg(format!("--port={port}"));
        }
        let child = tokio::task::spawn_blocking(move || cli.output().unwrap());
        let packet = tokio::time::timeout(Duration::from_secs(5), async {
            let (mut client, _) = listener.accept().await.unwrap();
            let size = client.read_u32().await.unwrap() as usize;
            assert!((8..=1024).contains(&size));
            let mut packet = vec![0; size - 4];
            client.read_exact(&mut packet).await.unwrap();
            packet
        })
        .await
        .unwrap_or_else(|_| panic!("missing PostgreSQL startup packet for {command}"));
        assert_eq!(&packet[..4], &[0, 3, 0, 0]);
        let expected = format!("options\0-c statement_timeout={milliseconds}\0");
        assert!(
            packet
                .windows(expected.len())
                .any(|field| field == expected.as_bytes()),
            "unexpected PostgreSQL startup packet for {command}: {packet:?}"
        );
        assert!(!child.await.unwrap().status.success());
    }

    std::fs::remove_file(path).unwrap();
}
