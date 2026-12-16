use open_sdbl::metadata::InfoBaseUser;
use open_sdbl_db::{
    ConfigResource, ConnectionOptions, Credentials, DatabaseConnection, DatabaseSession, Limits,
    MsSqlTransportSecurity, NoProgress, PostgresConnection, PostgresSslMode,
};

use super::*;
use crate::engine::DbEngine;
use crate::inspection::Index;

struct LiveEngine {
    db: DbEngine,
    fixture: Arc<Shared<FakeEngine>>,
}

impl Engine for LiveEngine {
    type Session = DatabaseSession;

    async fn open(&self) -> Result<Self::Session, DbError> {
        self.db.open().await
    }

    async fn metadata_resource(&self, name: &str, limit: usize) -> Result<ConfigResource, DbError> {
        self.db.metadata_resource(name, limit).await
    }

    fn password_evidence(&self, user: &InfoBaseUser) -> PasswordEvidence {
        self.fixture.engine.password_evidence(user)
    }

    async fn derive_session(
        &self,
        _session: &mut Self::Session,
        _state: &GatewayState,
        _user: &InfoBaseUser,
        operator: &SessionParameters,
    ) -> DerivedSession {
        DerivedSession {
            parameters: operator.clone(),
            unread: Vec::new(),
        }
    }
}

#[tokio::test]
#[ignore = "requires the measured external and configuration variants in PostgreSQL UNF"]
async fn report_variants_live_unf() {
    const TEMPLATE: &str = "Макеты.ОсновнаяСхемаКомпоновкиДанных";
    let env = |name| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
    let db = DbEngine {
        connection: DatabaseConnection::Postgres(PostgresConnection {
            options: ConnectionOptions {
                host: env("OPEN_SDBL_SERVE_PG_HOST"),
                port: 5432,
                database: env("OPEN_SDBL_SERVE_PG_DATABASE"),
                user: env("OPEN_SDBL_SERVE_PG_USER"),
                socks5_proxy: None,
            },
            sslmode: PostgresSslMode::Disable,
            trust_ca_file: None,
        }),
        credentials: Credentials::new(Some(env("PGPASSWORD")), None, None),
        limits: Limits::default(),
        mssql_transport: MsSqlTransportSecurity::Tls,
    };
    let mut database = db.open().await.unwrap();
    let index = Index::acquire(&mut database, &mut NoProgress)
        .await
        .unwrap();
    database.close().await.unwrap();
    let access = variant_access(|_| {});
    let state = GatewayState::from_parts(snapshot().clone(), access, DatabaseDialect::Postgres)
        .with_inspection(index);

    // The duplex listener uses synthetic fixture authentication and roles.
    // Authorized row projections and Config reads use the real read-only session.
    let fixture = Harness::new(Options::default()).shared;
    let shared = Arc::new(Shared {
        startup_time: fixture.startup_time,
        database_name: fixture.database_name.clone(),
        engine: LiveEngine {
            db,
            fixture: fixture.clone(),
        },
        state: Arc::new(StateHandle::new(state)),
        tls: None,
        session_parameters: operator(),
        allow_insecure_loopback: true,
        allow_insecure_network: false,
        verbose_errors: false,
        allow_compare: false,
        unrestricted_access: false,
        debug_authentication: false,
        debug_authentication_secrets: false,
        limits: fixture.limits,
        portal_buffer_rows: fixture.portal_buffer_rows,
        registry: Arc::default(),
        events: Arc::new(crate::NoEvents),
    });
    let (stream, server) = tokio::io::duplex(1 << 16);
    let (stop, stopped) = watch::channel(false);
    let server = tokio::spawn(crate::connection::run(
        shared,
        server,
        Some("127.0.0.1:40000".parse().unwrap()),
        stopped,
    ));
    let (client, connection) = config().connect_raw(stream, NoTls).await.unwrap();
    tokio::spawn(connection);
    let sql = VARIANT_SQL.replace("$2", &format!("'{TEMPLATE}'"));
    let stmt = client.prepare(&sql).await.unwrap();
    let ext = client.query_one(&stmt, &[&EXTERNAL_VARIANT]).await.unwrap();
    assert_eq!(ext.get::<_, &str>("name"), "НаборДанных1");
    assert!(
        ext.get::<_, &str>("query")
            .contains("РегистрНакопления.Продажи.Обороты(, , Авто, )")
    );
    let read_queries = |rows: Vec<tokio_postgres::Row>| {
        rows.iter()
            .map(|r| {
                (
                    r.get::<_, Option<String>>("name"),
                    r.get::<_, String>("query"),
                )
            })
            .collect::<Vec<_>>()
    };
    let native = client.query(&stmt, &[&CONFIG_VARIANT]).await.unwrap();
    let expected = client
        .query(
            "SELECT * FROM onec_dcs_queries(
                onec_show_metadata(onec_get_metadata_ref(
                    onec_get_attribute_text($1, 'Отчет.ПолноеИмя'),
                    'ОсновнаяСхемаКомпоновкиДанных'
                ))
            )",
            &[&CONFIG_VARIANT],
        )
        .await
        .unwrap();
    assert!(!native.is_empty());
    assert_eq!(read_queries(native), read_queries(expected));
    let _ = stop.send(true);
    server.await.unwrap();
}
