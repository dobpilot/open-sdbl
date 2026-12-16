//! What every connection of a gateway shares: the metadata snapshot, the
//! users of the base and the rights of their roles.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

use open_sdbl::metadata::{Guid, MetadataSnapshot};
use open_sdbl_db::{
    AccessStore, Credentials, DatabaseConnection, DatabaseDialect, DatabaseSession, DbError,
    Limits, MetadataProgress, MsSqlTransportSecurity, ensure_rights, ensure_users,
};

/// The metadata, users, rights and complete virtual catalog a gateway serves.
///
/// They are acquired once before the gateway accepts connections and again on
/// an explicit refresh. Relation catalogs are compiled concurrently during
/// acquisition. A connection keeps the state it started a statement with until
/// that statement ends. Optional relation measurements are read once per
/// acquisition under the query timeout and remain fixed until refresh.
/// Missing measurements never prevent a successful metadata refresh.
pub struct GatewayState {
    catalog: Arc<crate::catalog::Catalog>,
    inspection: Option<crate::inspection::Index>,
    snapshot: MetadataSnapshot,
    access: AccessStore,
    dialect: DatabaseDialect,
    unreadable_roles: usize,
}

// A virtual snapshot token, never a transaction ID read from the backing DB.
// Reserve PostgreSQL's special xid values 0..=2, including on wraparound.
fn next_catalog_revision() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(3);
    // `try_update` is unavailable on the project's older supported toolchains.
    #[allow(deprecated)]
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
        Some(value.checked_add(1).unwrap_or(3))
    })
    .expect("the update always supplies a revision")
}

impl GatewayState {
    /// Reads the metadata of the base, its users and the rights of every
    /// role a user holds, through one read-only session that is closed
    /// afterwards.
    ///
    /// # Errors
    ///
    /// Returns what the database or the decoders reported.
    pub async fn acquire(
        connection: &DatabaseConnection,
        credentials: &Credentials,
        limits: Limits,
        progress: &mut dyn MetadataProgress,
    ) -> Result<Self, DbError> {
        Self::acquire_with_transport(
            connection,
            credentials,
            limits,
            progress,
            false,
            MsSqlTransportSecurity::Tls,
        )
        .await
    }

    /// Reads metadata and users without loading role rights for unrestricted access.
    ///
    /// # Errors
    ///
    /// Returns what the database or the decoders reported.
    pub async fn acquire_unrestricted(
        connection: &DatabaseConnection,
        credentials: &Credentials,
        limits: Limits,
        progress: &mut dyn MetadataProgress,
    ) -> Result<Self, DbError> {
        Self::acquire_with_transport(
            connection,
            credentials,
            limits,
            progress,
            true,
            MsSqlTransportSecurity::Tls,
        )
        .await
    }

    /// Acquires gateway state with an explicit SQL Server transport policy.
    pub async fn acquire_with_transport(
        connection: &DatabaseConnection,
        credentials: &Credentials,
        limits: Limits,
        progress: &mut dyn MetadataProgress,
        unrestricted: bool,
        mssql_transport: MsSqlTransportSecurity,
    ) -> Result<Self, DbError> {
        let database = match connection {
            DatabaseConnection::Postgres(connection) => connection.options.database.clone(),
            DatabaseConnection::MsSql(connection) => connection.options.database.clone(),
        };
        let mut session = DatabaseSession::connect_with_transport(
            connection,
            credentials,
            limits,
            mssql_transport,
        )
        .await?;
        let result = Self::read(&mut session, progress, unrestricted).await;
        let closed = session.close().await;
        let (snapshot, access, dialect, unreadable_roles) = result?;
        closed?;
        // An unavailable inspection index must not prevent SDBL service.
        let index_limits = Limits {
            config_retained_byte_limit: limits.config_retained_byte_limit.min(32 * 1024 * 1024),
            ..limits
        };
        progress.phase("inspection");
        let inspection = tokio::time::timeout(limits.query_timeout, async {
            let mut session = DatabaseSession::connect_with_transport(
                connection,
                credentials,
                index_limits,
                mssql_transport,
            )
            .await?;
            let index = crate::inspection::Index::acquire(&mut session, progress).await;
            let closed = session.close().await;
            let index = index?;
            closed?;
            Ok::<_, DbError>(index)
        })
        .await
        .ok()
        .and_then(Result::ok);
        progress.phase("gateway catalog");
        let (snapshot, mut catalog, targets) = tokio::task::spawn_blocking(move || {
            let revision = next_catalog_revision();
            let catalog = crate::catalog::build(&snapshot, dialect, &database, revision);
            let targets = catalog.targets();
            (snapshot, catalog, targets)
        })
        .await
        .map_err(|error| DbError::Data(format!("catalog construction failed: {error}")))?;
        // Keep optional size failures isolated from login and relation statistics.
        catalog.database_size = tokio::time::timeout(limits.query_timeout, async {
            let mut session = DatabaseSession::connect_with_transport(
                connection,
                credentials,
                limits,
                mssql_transport,
            )
            .await
            .ok()?;
            let size = session.database_size().await.ok();
            let _ = session.close().await;
            size
        })
        .await
        .ok()
        .flatten();
        if !targets.is_empty() {
            progress.phase("relation statistics");
            if let Some(report) = optional_statistics(limits.query_timeout, async {
                let mut session = DatabaseSession::connect_with_transport(
                    connection,
                    credentials,
                    limits,
                    mssql_transport,
                )
                .await?;
                let result = session.relation_statistics(&targets).await;
                session.close().await?;
                result
            })
            .await
            {
                catalog = tokio::task::spawn_blocking(move || {
                    catalog.attach_stats(|key| report.get(key).copied());
                    catalog
                })
                .await
                .map_err(|error| DbError::Data(format!("catalog construction failed: {error}")))?;
            }
        }
        Ok(Self {
            catalog: Arc::new(catalog),
            inspection,
            snapshot,
            access,
            dialect,
            unreadable_roles,
        })
    }

    async fn read(
        session: &mut DatabaseSession,
        progress: &mut dyn MetadataProgress,
        unrestricted: bool,
    ) -> Result<(MetadataSnapshot, AccessStore, DatabaseDialect, usize), DbError> {
        let (snapshot, _report) = session.metadata(progress).await?;
        progress.phase("users");
        let mut access = AccessStore::new(&snapshot);
        ensure_users(&mut access, session).await?;
        let unreadable = if unrestricted {
            Vec::new()
        } else {
            let mut roles: Vec<Guid> = Vec::new();
            for user in access.users().unwrap_or_default() {
                for role in &user.data.roles {
                    if !roles.contains(role) {
                        roles.push(role.clone());
                    }
                }
            }
            ensure_rights(&mut access, session, &roles).await?
        };
        Ok((snapshot, access, session.dialect(), unreadable.len()))
    }

    #[cfg(test)]
    pub(crate) fn with_stats(mut self, stats: open_sdbl_db::relation_stats::RelationStats) -> Self {
        use open_sdbl_db::relation_stats::{ByteSize, DatabaseSize};
        let data = ByteSize::new(8192).unwrap();
        Arc::make_mut(&mut self.catalog).database_size = Some(match self.dialect {
            DatabaseDialect::Postgres => DatabaseSize::Postgres(data),
            DatabaseDialect::MsSql { .. } => DatabaseSize::MsSql { data, log: data },
        });
        Arc::make_mut(&mut self.catalog).attach_stats(|_| Some(stats));
        self
    }

    /// A state built from parts the caller already holds, without measurements.
    #[must_use]
    pub fn from_parts(
        snapshot: MetadataSnapshot,
        access: AccessStore,
        dialect: DatabaseDialect,
    ) -> Self {
        let revision = next_catalog_revision();
        let catalog = crate::catalog::build(&snapshot, dialect, "unf", revision);
        Self {
            catalog: Arc::new(catalog),
            inspection: None,
            snapshot,
            access,
            dialect,
            unreadable_roles: 0,
        }
    }

    pub(crate) fn inspection(&self) -> Option<&crate::inspection::Index> {
        self.inspection.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn with_inspection(mut self, index: crate::inspection::Index) -> Self {
        self.inspection = Some(index);
        self
    }

    pub(crate) fn catalog(&self) -> &crate::catalog::Catalog {
        &self.catalog
    }

    #[cfg(test)]
    pub(crate) fn catalog_revision(&self) -> u32 {
        self.catalog.revision
    }

    /// The metadata snapshot.
    #[must_use]
    pub const fn snapshot(&self) -> &MetadataSnapshot {
        &self.snapshot
    }

    /// The users and role rights read.
    #[must_use]
    pub const fn access(&self) -> &AccessStore {
        &self.access
    }

    /// How generated SQL is spelled.
    #[must_use]
    pub const fn dialect(&self) -> DatabaseDialect {
        self.dialect
    }

    /// How many users the base declares.
    #[must_use]
    pub fn user_count(&self) -> usize {
        self.access.users().map_or(0, <[_]>::len)
    }

    /// How many roles held by users carry no rights resource in the base;
    /// their holders fail every restricted statement closed.
    #[must_use]
    pub const fn unreadable_role_count(&self) -> usize {
        self.unreadable_roles
    }
}

/// The current [`GatewayState`], replaced atomically on refresh.
pub struct StateHandle {
    current: RwLock<Arc<GatewayState>>,
}

impl StateHandle {
    /// A handle holding `state`.
    #[must_use]
    pub fn new(state: GatewayState) -> Self {
        Self {
            current: RwLock::new(Arc::new(state)),
        }
    }

    /// The state new statements compile against.
    #[must_use]
    pub fn current(&self) -> Arc<GatewayState> {
        Arc::clone(
            &self
                .current
                .read()
                .unwrap_or_else(|poison| poison.into_inner()),
        )
    }

    /// Replaces the state; statements already running keep the old one.
    pub fn replace(&self, state: GatewayState) {
        *self
            .current
            .write()
            .unwrap_or_else(|poison| poison.into_inner()) = Arc::new(state);
    }
}

async fn optional_statistics(
    timeout: std::time::Duration,
    read: impl Future<Output = Result<open_sdbl_db::relation_stats::RelationStatistics, DbError>>,
) -> Option<open_sdbl_db::relation_stats::RelationStatistics> {
    tokio::time::timeout(timeout, read).await.ok()?.ok()
}

#[cfg(test)]
mod statistics_tests {
    use super::*;
    use crate::tests::support;
    use open_sdbl_db::relation_stats::{ByteSize, RelationStats};
    use std::time::Duration;

    #[tokio::test]
    async fn optional_failures_and_snapshot_lifetime() {
        assert!(
            optional_statistics(Duration::from_millis(1), std::future::pending())
                .await
                .is_none()
        );
        assert!(
            optional_statistics(Duration::from_secs(1), async {
                Err(DbError::Data("denied".into()))
            })
            .await
            .is_none()
        );
        let build = || {
            let s = support::snapshot();
            let access = AccessStore::new(&s);
            GatewayState::from_parts(s, access, DatabaseDialect::Postgres)
        };
        let state = build();
        let oid = state
            .catalog()
            .candidates
            .iter()
            .find(|c| !c.view)
            .unwrap()
            .oid;
        assert!(state.catalog().measurements(oid).is_none());
        let stats = RelationStats {
            table_bytes: ByteSize::new(1024),
            ..Default::default()
        };
        let handle = StateHandle::new(state.with_stats(stats));
        let old = handle.current();
        // A failed required read produces no state for the refresh loop to publish.
        use open_sdbl_db::{ConnectionOptions, NoProgress, PostgresConnection, PostgresSslMode};
        let unavailable = DatabaseConnection::Postgres(PostgresConnection {
            options: ConnectionOptions {
                host: "127.0.0.1".into(),
                port: 0,
                database: "offline".into(),
                user: "offline".into(),
                socks5_proxy: None,
            },
            sslmode: PostgresSslMode::Disable,
            trust_ca_file: None,
        });
        let result = GatewayState::acquire(
            &unavailable,
            &Credentials::new(None, None, None),
            Limits::default(),
            &mut NoProgress,
        )
        .await;
        assert!(result.map(|state| handle.replace(state)).is_err());
        assert!(Arc::ptr_eq(&old, &handle.current()));
        handle.replace(build());
        assert_eq!(old.catalog().measurements(oid), Some(&stats));
        assert!(handle.current().catalog().measurements(oid).is_none());
    }
}
