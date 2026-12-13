//! Independent root counters from executed, compiler-generated reads.
use super::operators::{Execution, ms_root, mssql, pg_root, postgres, read_json};
use futures_util::TryStreamExt;
use open_sdbl_db::{Credentials, DatabaseConnection};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

/// Borrow a single bounded JSON plan from the driver row.
struct PlanJson<'a>(&'a [u8]);

impl<'a> tokio_postgres::types::FromSql<'a> for PlanJson<'a> {
    fn accepts(ty: &tokio_postgres::types::Type) -> bool {
        *ty == tokio_postgres::types::Type::JSON
    }
    fn from_sql(
        _: &tokio_postgres::types::Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if raw.len() > open_sdbl_plan::physical::MAX_PLAN_BYTES {
            return Err("plan_limit".into());
        }
        Ok(Self(raw))
    }
}

type Tds = tiberius::Client<Compat<TcpStream>>;
/// Use a distinct connection so reference execution cannot affect the console.
pub(super) enum Reader {
    Pg(tokio_postgres::Client),
    Ms(Box<Tds>),
    Closed,
}

impl Reader {
    /// Reuse the target and credentials of the checked CLI session.
    pub(super) async fn connect(conn: &DatabaseConnection, creds: &Credentials) -> Self {
        match conn {
            DatabaseConnection::Postgres(c) => {
                let (client, driver) = tokio_postgres::Config::new()
                    .host(&c.host)
                    .port(c.port)
                    .dbname(&c.database)
                    .user(&c.user)
                    .password(creds.postgres.required("PGPASSWORD").unwrap().as_bytes())
                    .connect(tokio_postgres::NoTls)
                    .await
                    .unwrap();
                tokio::spawn(driver);
                client
                    .batch_execute(
                        "SET default_transaction_read_only=on; SET statement_timeout='10s'",
                    )
                    .await
                    .unwrap();
                Self::Pg(client)
            }
            DatabaseConnection::MsSql(c) => {
                let mut config = tiberius::Config::new();
                config.host(&c.options.host);
                config.port(c.options.port);
                config.database(&c.options.database);
                if c.trust_server_certificate {
                    config.trust_cert();
                }
                config.authentication(tiberius::AuthMethod::sql_server(
                    &c.options.user,
                    creds.mssql.required("MSSQL_PASSWORD").unwrap().as_str(),
                ));
                let tcp = TcpStream::connect(config.get_addr()).await.unwrap();
                let mut client = tiberius::Client::connect(config, tcp.compat_write())
                    .await
                    .unwrap();
                // Keep plan and execution modes separate even after a driver change.
                client
                    .simple_query("SET SHOWPLAN_XML OFF")
                    .await
                    .unwrap()
                    .into_results()
                    .await
                    .unwrap();
                client
                    .simple_query("SET QUOTED_IDENTIFIER ON; SET LOCK_TIMEOUT 5000")
                    .await
                    .unwrap()
                    .into_results()
                    .await
                    .unwrap();
                Self::Ms(Box::new(client))
            }
        }
    }
    /// Record the actual engine and permission before sampling any queries.
    pub(super) async fn context(&mut self) -> serde_json::Value {
        match self {
            Self::Closed => panic!("closed reference"),
            Self::Ms(client) => {
                let row = client
                    .simple_query(
                        "SELECT CAST(SERVERPROPERTY('ProductVersion') AS nvarchar(128)),
                            HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'SHOWPLAN'),
                            CAST(compatibility_level AS int),
                            (SELECT COUNT(*) FROM sys.tables),
                            (SELECT COUNT(*) FROM dbo.Config)
                     FROM sys.databases WHERE name=DB_NAME()",
                    )
                    .await
                    .unwrap()
                    .into_row()
                    .await
                    .unwrap()
                    .unwrap();
                serde_json::json!({
                    "version": row.get::<&str,_>(0),
                    "showplan": row.get::<i32,_>(1),
                    "compatibility": row.get::<i32,_>(2),
                    "tables": row.get::<i32,_>(3),
                    "config_rows":row.get::<i32,_>(4)
                })
            }
            Self::Pg(client) => {
                let row=client.query_one(
                    "SELECT current_setting('server_version'),current_setting('transaction_read_only')",
                    &[]
                ).await.unwrap();
                assert_eq!(row.get::<_, &str>(1), "on");
                serde_json::json!({"version":row.get::<_,&str>(0)})
            }
        }
    }

    /// Restrict execution to the private compiled-statement call site.
    pub(super) async fn actual(&mut self, sql: &str) -> Result<Execution, String> {
        self.bounded(Duration::from_secs(15), async |reader| {
            reader.execute(sql).await
        })
        .await
    }

    /// Own the connection until cleanup succeeds. Dropping this future closes it.
    async fn bounded<T>(
        &mut self,
        timeout: Duration,
        run: impl AsyncFnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut reader = std::mem::replace(self, Self::Closed);
        let result = tokio::time::timeout(timeout, run(&mut reader))
            .await
            .map_err(|_| "timeout".to_owned())?;
        // A PostgreSQL statement error is drained by query_one. A partial TDS stream is unsafe.
        if result.is_ok() || matches!(&reader, Self::Pg(client) if !client.is_closed()) {
            *self = reader;
        }
        result
    }

    /// Run one statement, leaving connection recovery to the outer deadline.
    async fn execute(&mut self, sql: &str) -> Result<Execution, String> {
        match self {
            Self::Closed => Err("closed".to_owned()),
            Self::Pg(client) => {
                let row = client
                    .query_one(
                        &format!("EXPLAIN (ANALYZE, VERBOSE, FORMAT JSON, TIMING OFF) {sql}"),
                        &[],
                    )
                    .await
                    .map_err(|e| e.code().map_or("connection", |c| c.code()).to_owned())?;
                // Reject oversized JSON before constructing a recursive value tree.
                let raw: PlanJson = row.try_get(0).map_err(|_| "plan_limit")?;
                let doc: serde_json::Value = read_json(raw.0).map_err(|error| {
                    // Keep the plan and all embedded literals out of diagnostics.
                    eprintln!("PostgreSQL JSON ({} bytes): {error}", raw.0.len());
                    "json"
                })?;
                Ok(Execution {
                    rows: pg_root(&doc, "Actual Rows").ok_or("missing_root")?,
                    nodes: postgres(&doc),
                })
            }
            Self::Ms(client) => ms_actual(client, sql).await,
        }
    }
}

/// Count returned rows independently and drain all result sets before cleanup.
async fn ms_actual(client: &mut Tds, sql: &str) -> Result<Execution, String> {
    let failure = |e: tiberius::error::Error| {
        e.code()
            .map_or_else(|| "tds".to_owned(), |code| code.to_string())
    };
    // Drop the entire connection on any error or cancellation.
    client
        .simple_query("SET STATISTICS XML ON")
        .await
        .map_err(failure)?
        .into_results()
        .await
        .map_err(failure)?;
    let mut stream = client.simple_query(sql).await.map_err(failure)?;
    let mut rows = 0u64;
    let mut actual = None;
    while let Some(item) = stream.try_next().await.map_err(failure)? {
        let tiberius::QueryItem::Row(row) = item else {
            continue;
        };
        // The first result set contains user data, even if it has an XML column.
        if row.result_index() == 0 {
            rows += 1;
            if rows > 1_000_000 {
                return Err("row_limit".into());
            }
            continue;
        }
        if row.result_index() != 1 || actual.is_some() {
            return Err("extra_result".into());
        }
        let xml = row
            .try_get::<&str, _>(0)
            .ok()
            .flatten()
            .or_else(|| {
                row.try_get::<&tiberius::xml::XmlData, _>(0)
                    .ok()
                    .flatten()
                    .map(AsRef::as_ref)
            })
            .ok_or("missing_xml")?;
        if xml.len() > open_sdbl_plan::physical::MAX_PLAN_BYTES {
            return Err("plan_limit".into());
        }
        actual = ms_root(xml, true).map(|rows| Execution {
            rows,
            nodes: mssql(xml),
        });
        if actual.is_none() {
            return Err("missing_root".into());
        }
    }
    drop(stream);
    // Verify that the next SELECT no longer yields an extra XML document.
    client
        .simple_query("SET STATISTICS XML OFF")
        .await
        .map_err(failure)?
        .into_results()
        .await
        .map_err(failure)?;
    let check = client
        .simple_query("SELECT 1")
        .await
        .map_err(failure)?
        .into_results()
        .await
        .map_err(failure)?;
    if check.len() != 1 || check[0].len() != 1 || check[0][0].get::<i32, _>(0) != Some(1) {
        return Err("cleanup".into());
    }
    actual
        .ok_or_else(|| "no_runtime_plan".to_string())
        .and_then(|v| {
            if v.rows == rows as f64 {
                Ok(v)
            } else {
                Err("row_mismatch".into())
            }
        })
}

/// Check provider permissions, root attribution, independent counts and interrupted cleanup.
#[tokio::test]
#[ignore = "executes compiler-generated smoke reads against an explicitly selected demo"]
async fn reference_contract() {
    use super::{capture, corpus, prepare, sessions};
    use open_sdbl::query::PostgresBackend;
    use open_sdbl_db::{DatabaseDialect, NoProgress};
    let engine = std::env::var("PLAN_ENGINE").unwrap();
    assert_eq!(std::env::var("PLAN_CORPUS").unwrap(), "demo");
    let (conn, credentials, mut session, mut reader) = sessions(&engine).await;
    let context = reader.context().await;
    if engine == "mssql" {
        assert_eq!(context["showplan"], 1);
    }
    let (snapshot, _) = session.metadata(&mut NoProgress).await.unwrap();
    // Two deliberately distinct outputs prevent a previous statement's count from passing.
    for (text, expected) in [
        ("ВЫБРАТЬ 1 КАК Число ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ 2", 2_u64),
        ("ВЫБРАТЬ 1 КАК Число ГДЕ 1 = 0", 0),
    ] {
        let entry = corpus::CorpusEntry {
            source: "protocol control".into(),
            text: text.into(),
            parameters: vec![],
            beyond_fixture: false,
        };
        let (query, graph) = match session.dialect() {
            DatabaseDialect::Postgres => prepare(PostgresBackend, &snapshot, &entry),
            DatabaseDialect::MsSql { backend } => prepare(backend, &snapshot, &entry),
        }
        .unwrap();
        let query = query.unwrap();
        // Confirm a flagged command does not change the following ordinary explain.
        let flagged = capture(&mut session, &query, &graph, true).await;
        let plain = capture(&mut session, &query, &graph, false).await;
        assert_eq!(flagged.logical, plain.logical);
        assert_eq!(flagged.documents.len(), 1);
        let execution = reader.actual(&query.sql).await.unwrap();
        assert_eq!(execution.rows, expected as f64);
        // TDS counting is part of ms_actual. PostgreSQL returns only a JSON plan there.
        if let Reader::Pg(client) = &reader {
            let rows = client.query(&query.sql, &[]).await.unwrap();
            assert_eq!(rows.len(), expected as usize);
        }
    }
    // Force a deadline with statistics mode open. No user statement is dispatched.
    let result: Result<(), String> = reader
        .bounded(Duration::from_millis(500), async |r| {
            match r {
                Reader::Ms(client) => {
                    client
                        .simple_query("SET STATISTICS XML ON")
                        .await
                        .unwrap()
                        .into_results()
                        .await
                        .unwrap();
                }
                Reader::Pg(client) => client.batch_execute("BEGIN READ ONLY").await.unwrap(),
                Reader::Closed => panic!("unexpected closed session"),
            }
            std::future::pending().await
        })
        .await;
    assert_eq!(result.as_ref().map_err(String::as_str), Err("timeout"));
    assert!(matches!(reader, Reader::Closed));
    // Reconnect independently and verify the original session still reads ordinary rows.
    let mut fresh = Reader::connect(&conn, &credentials).await;
    assert_eq!(fresh.context().await, context);
    assert_eq!(session.query("SELECT 1", 1).await.unwrap().len(), 1);
    session.close().await.unwrap();
}
