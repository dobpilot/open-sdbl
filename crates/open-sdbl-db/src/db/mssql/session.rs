//! Opening and driving a SQL Server session: TLS, transactions,
//! queries and recovery after a failure.

use futures_util::StreamExt as _;
use open_sdbl::metadata::{
    MetadataSnapshot, MsSqlMetadataQueries, ResolutionReport, StorageLayout,
};
use open_sdbl::query::{MsSqlBackend, MsSqlDialectLevel};
use tiberius::{AuthMethod, Client as MsSqlClient, Config as MsSqlConfig, EncryptionLevel};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};
use zeroize::Zeroizing;

use super::transport::Transport;
use crate::cells::{Cell, QueryRows, RowFlow};
use crate::connection::{MsSqlConnection, MsSqlTransportSecurity};
use crate::credentials::Credentials;
use crate::error::DbError;
use crate::limits::Limits;
use crate::net::socks5::{connect_socks5, socks5_password};
#[cfg(test)]
use crate::pipeline::MetadataSource;
use crate::pipeline::{
    AcquiredConfiguration, ConfigSelector, acquire_configuration, acquire_metadata,
    acquire_selected_configuration,
};
use crate::progress::MetadataProgress;
use crate::rows::{ReadEnd, drive_rows};
use crate::session::query_timeout;

/// The statement that reads the transaction depth of an MSSQL session.
const MSSQL_TRANSACTION_COUNT: &str = "SELECT CONVERT(int, @@TRANCOUNT)";

pub(super) type MsSqlTransport = Compat<Transport>;
use super::cells::{mssql_row, should_disconnect_after_mssql_error};
use super::metadata::{
    MsSqlMetadataSource, apply_mssql_cleanup, exactly_one_mssql_row, mssql_rows,
    required_mssql_i32, required_mssql_string,
};

#[derive(Clone)]
pub(super) struct MsSqlSecrets {
    pub(super) password: Zeroizing<String>,
    pub(super) socks5_password: Option<Zeroizing<String>>,
}

/// One open Microsoft SQL Server session.
pub struct MsSqlSession {
    pub(super) client: Option<MsSqlClient<MsSqlTransport>>,
    pub(super) connection: MsSqlConnection,
    pub(super) transport_security: MsSqlTransportSecurity,
    pub(super) database: String,
    pub(super) backend: MsSqlBackend,
    /// `SERVERPROPERTY('ProductVersion')` of the connected server.
    pub(super) product_version: String,
    pub(super) poisoned: bool,
    pub(super) secrets: MsSqlSecrets,
    /// The storage layout the last metadata read detected.
    pub(super) layout: Option<StorageLayout>,
    pub(super) limits: Limits,
    explicit_transaction: bool,
    pub(super) transaction_operation_pending: bool,
}

impl MsSqlSession {
    /// Opens a session against the described base under `limits`.
    pub async fn connect(
        connection: &MsSqlConnection,
        credentials: &Credentials,
        limits: Limits,
    ) -> Result<Self, DbError> {
        Self::connect_with_transport(connection, credentials, limits, MsSqlTransportSecurity::Tls)
            .await
    }

    pub(crate) async fn connect_with_transport(
        connection: &MsSqlConnection,
        credentials: &Credentials,
        limits: Limits,
        transport_security: MsSqlTransportSecurity,
    ) -> Result<Self, DbError> {
        let secrets = MsSqlSecrets {
            password: credentials.mssql.required("MSSQL_PASSWORD")?,
            socks5_password: socks5_password(
                connection.options.socks5_proxy.as_ref(),
                &credentials.socks5,
            )?,
        };
        Self::connect_with_secrets(connection, secrets, limits, transport_security).await
    }

    fn ensure_transaction_usable(&mut self) -> Result<(), DbError> {
        if self.transaction_operation_pending {
            self.poison_and_drop();
        }
        self.ensure_usable()
    }

    fn reject_explicit_acquisition(&mut self) -> Result<(), DbError> {
        self.ensure_transaction_usable()?;
        if self.explicit_transaction {
            return Err(DbError::Database(
                "metadata acquisition during an explicit transaction is unsupported".into(),
            ));
        }
        Ok(())
    }

    /// Начинает невложенную транзакцию на этом соединении с прежними ограничениями чтения.
    /// Для запрета записи на SQL Server необходим пользователь только для чтения.
    ///
    /// # Errors
    /// Возвращает ошибку состояния, сервера или тайм-аута.
    pub async fn begin_read_only_transaction(&mut self) -> Result<(), DbError> {
        self.ensure_transaction_usable()?;
        if self.explicit_transaction {
            return Err(DbError::Database(
                "an explicit transaction is already active".into(),
            ));
        }
        self.transaction_operation_pending = true;
        let result = self.execute_batch("BEGIN TRANSACTION").await;
        self.transaction_operation_pending = false;
        if let Err(error) = result {
            return Err(self.rollback_after_error(error).await);
        }
        self.explicit_transaction = true;
        self.transaction_active().await.map(|_| ())
    }

    /// Проверяет глубину явной транзакции на сервере.
    ///
    /// # Errors
    /// Возвращает ошибку закрытого соединения или неизвестного состояния сервера.
    pub async fn transaction_active(&mut self) -> Result<bool, DbError> {
        self.ensure_transaction_usable()?;
        if !self.explicit_transaction {
            return Ok(false);
        }
        self.transaction_operation_pending = true;
        let result = self.transaction_count().await;
        self.transaction_operation_pending = false;
        match result {
            Ok(1) => Ok(true),
            Ok(_) => Err(self
                .rollback_after_error(DbError::Database(
                    "explicit MSSQL transaction changed on the server".into(),
                ))
                .await),
            Err(error) => Err(self.rollback_after_error(error).await),
        }
    }

    /// Завершает явную транзакцию на этом соединении.
    ///
    /// # Errors
    /// Возвращает ошибку при отсутствии транзакции, отказе сервера или тайм-ауте.
    pub async fn commit_transaction(&mut self) -> Result<(), DbError> {
        if !self.transaction_active().await? {
            return Err(DbError::Database(
                "no explicit transaction is active".into(),
            ));
        }
        self.transaction_operation_pending = true;
        let result = self.execute_batch("COMMIT TRANSACTION").await;
        self.transaction_operation_pending = false;
        match result {
            Ok(()) => {
                self.explicit_transaction = false;
                Ok(())
            }
            Err(error) => Err(self.rollback_after_error(error).await),
        }
    }

    /// Откатывает явную транзакцию на этом соединении.
    ///
    /// # Errors
    /// Возвращает ошибку при отсутствии транзакции или неудаче очистки соединения.
    pub async fn rollback_transaction(&mut self) -> Result<(), DbError> {
        self.ensure_transaction_usable()?;
        if !self.explicit_transaction {
            return Err(DbError::Database(
                "no explicit transaction is active".into(),
            ));
        }
        self.transaction_operation_pending = true;
        let result = self.execute_batch("ROLLBACK TRANSACTION").await;
        self.transaction_operation_pending = false;
        self.explicit_transaction = false;
        if result.is_err() {
            self.poison_and_drop();
        }
        result
    }

    /// The limits this session applies to everything it does.
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    pub(super) async fn connect_with_secrets(
        connection: &MsSqlConnection,
        secrets: MsSqlSecrets,
        limits: Limits,
        transport_security: MsSqlTransportSecurity,
    ) -> Result<Self, DbError> {
        let options = &connection.options;
        let mut configuration = MsSqlConfig::new();
        configuration.host(&options.host);
        configuration.port(options.port);
        configuration.database(&options.database);
        configuration.authentication(AuthMethod::sql_server(
            &options.user,
            secrets.password.as_str(),
        ));
        configuration.application_name("open-sdbl");
        configuration.readonly(true);
        let plaintext = transport_security == MsSqlTransportSecurity::Plaintext;
        if plaintext {
            configuration.encryption(EncryptionLevel::NotSupported);
        } else if connection.trust_server_certificate {
            configuration.trust_cert();
        } else if let Some(path) = &connection.trust_ca_file {
            configuration.trust_cert_ca(path);
        }

        let stream = if let Some(proxy) = &options.socks5_proxy {
            connect_socks5(
                proxy,
                secrets.socks5_password.as_deref().map(String::as_str),
                &options.host,
                options.port,
                limits.connection_timeout,
            )
            .await?
        } else {
            timeout(
                limits.connection_timeout,
                TcpStream::connect((options.host.as_str(), options.port)),
            )
            .await
            .map_err(|_| {
                DbError::Database(format!(
                    "MSSQL TCP connection timed out after {} seconds",
                    limits.connection_timeout.as_secs()
                ))
            })?
            .map_err(|error| {
                DbError::Io("cannot connect to MSSQL TCP endpoint".to_owned(), error)
            })?
        };
        stream.set_nodelay(true).map_err(|error| {
            DbError::Io("cannot configure MSSQL TCP connection".to_owned(), error)
        })?;
        let client = timeout(
            limits.connection_timeout,
            MsSqlClient::connect(
                configuration,
                Transport::new(stream, plaintext).compat_write(),
            ),
        )
        .await
        .map_err(|_| {
            DbError::Database(format!(
                "MSSQL startup timed out after {} seconds",
                limits.connection_timeout.as_secs()
            ))
        })?
        .map_err(DbError::mssql_connection)?;
        let mut session = Self {
            client: Some(client),
            connection: connection.clone(),
            transport_security,
            database: options.database.clone(),
            backend: MsSqlBackend::default(),
            product_version: String::new(),
            poisoned: false,
            secrets,
            layout: None,
            limits,
            explicit_transaction: false,
            transaction_operation_pending: false,
        };
        session
            .execute_batch(
                &format!(
                    "SET QUOTED_IDENTIFIER ON; SET TRANSACTION ISOLATION LEVEL READ COMMITTED; SET LOCK_TIMEOUT {};",
                    limits.query_timeout.as_millis()
                ),
            )
            .await?;
        session.verify_database().await?;
        session.product_version = session.read_product_version().await?;
        let dialect_level = match connection.dialect_level {
            Some(level) => level,
            None => MsSqlDialectLevel::from_product_version(&session.product_version).ok_or_else(
                || {
                    DbError::Data(format!(
                        "unsupported SQL Server product version {:?}; pass --mssql-dialect explicitly",
                        session.product_version
                    ))
                },
            )?,
        };
        let year_offset = session.read_year_offset().await?;
        session.backend = MsSqlBackend::new(year_offset)
            .map_err(|error| DbError::Data(error.to_string()))?
            .with_dialect_level(dialect_level);
        Ok(session)
    }

    pub(super) fn client_mut(&mut self) -> Result<&mut MsSqlClient<MsSqlTransport>, DbError> {
        self.client.as_mut().ok_or_else(|| {
            DbError::Database("MSSQL connection is closed; reconnect required".to_owned())
        })
    }

    pub(super) async fn execute_batch(&mut self, sql: &str) -> Result<(), DbError> {
        self.ensure_usable()?;
        let limits = self.limits;
        let result = {
            let client = self.client_mut()?;
            query_timeout(limits, "MSSQL batch", async {
                client
                    .simple_query(sql)
                    .await
                    .map_err(DbError::mssql_query)?
                    .into_results()
                    .await
                    .map_err(DbError::mssql_query)?;
                Ok(())
            })
            .await
        };
        if result
            .as_ref()
            .is_err_and(DbError::requires_mssql_disconnect)
        {
            self.poison_and_drop();
        }
        result
    }

    pub(super) async fn verify_database(&mut self) -> Result<(), DbError> {
        let limits = self.limits;
        let rows = mssql_rows(
            self.client_mut()?,
            limits,
            "MSSQL database verification",
            MsSqlMetadataQueries::VERIFY_DATABASE,
        )
        .await?;
        let row = exactly_one_mssql_row(&rows, "database verification")?;
        let actual = required_mssql_string(row, 0, "database name")?;
        let status = required_mssql_string(row, 1, "database status")?;
        if !actual.eq_ignore_ascii_case(&self.database) || !status.eq_ignore_ascii_case("ONLINE") {
            return Err(DbError::Data(format!(
                "unexpected MSSQL database state: database={actual:?}, status={status:?}"
            )));
        }
        Ok(())
    }

    pub(super) async fn read_product_version(&mut self) -> Result<String, DbError> {
        let limits = self.limits;
        let rows = mssql_rows(
            self.client_mut()?,
            limits,
            "MSSQL product version query",
            MsSqlMetadataQueries::PRODUCT_VERSION,
        )
        .await?;
        let row = exactly_one_mssql_row(&rows, "product version")?;
        required_mssql_string(row, 0, "SQL Server product version")
    }

    /// One-line description of the connected server and the dialect level
    /// generated T-SQL targets.
    pub fn server_description(&self) -> String {
        format!(
            "MSSQL dialect: {} (server {})",
            self.backend.dialect_level(),
            self.product_version
        )
    }

    pub(super) async fn read_year_offset(&mut self) -> Result<i32, DbError> {
        let limits = self.limits;
        let rows = mssql_rows(
            self.client_mut()?,
            limits,
            "MSSQL _YearOffset query",
            MsSqlMetadataQueries::YEAR_OFFSET,
        )
        .await?;
        let row = exactly_one_mssql_row(&rows, "_YearOffset")?;
        let offset = row
            .try_get::<i32, _>(0)
            .map_err(DbError::mssql_query)?
            .ok_or_else(|| {
                DbError::Data("MSSQL returned NULL for _YearOffset.Offset".to_owned())
            })?;
        if !matches!(offset, 0 | 2000) {
            return Err(DbError::Data(format!(
                "unsupported MSSQL _YearOffset.Offset value {offset}; expected 0 or 2000"
            )));
        }
        Ok(offset)
    }

    pub(super) fn ensure_usable(&self) -> Result<(), DbError> {
        if self.poisoned || self.client.is_none() {
            Err(DbError::Database(
                "MSSQL session is poisoned and cannot be reused; reconnect required".to_owned(),
            ))
        } else {
            Ok(())
        }
    }

    pub(super) async fn transaction_count(&mut self) -> Result<i32, DbError> {
        let limits = self.limits;
        let rows = mssql_rows(
            self.client_mut()?,
            limits,
            "MSSQL transaction-state verification",
            MSSQL_TRANSACTION_COUNT,
        )
        .await?;
        required_mssql_i32(
            exactly_one_mssql_row(&rows, "transaction-state verification")?,
            0,
            "@@TRANCOUNT",
        )
    }

    pub(super) async fn rollback_after_error(&mut self, original: DbError) -> DbError {
        self.explicit_transaction = false;
        if should_disconnect_after_mssql_error(&original) {
            self.poison_and_drop();
            return original;
        }
        self.transaction_operation_pending = true;
        let rollback = self
            .execute_batch("IF @@TRANCOUNT > 0 ROLLBACK TRANSACTION")
            .await
            .map_err(|error| error.to_string());
        let transaction_count = if rollback.is_ok() {
            self.transaction_count()
                .await
                .map_err(|error| error.to_string())
        } else {
            Ok(0)
        };
        self.transaction_operation_pending = false;
        match apply_mssql_cleanup(&mut self.poisoned, rollback, transaction_count) {
            Ok(()) => original,
            Err(cleanup) => DbError::Database(format!(
                "{original}; MSSQL rollback cleanup failed and the session was poisoned: {cleanup}"
            )),
        }
    }

    pub(super) fn poison_and_drop(&mut self) {
        self.poisoned = true;
        self.explicit_transaction = false;
        self.transaction_operation_pending = false;
        drop(self.client.take());
    }

    /// Reads and resolves the metadata of the base, answering the snapshot
    /// and the report of what the resolver had to recover from.
    pub async fn metadata(
        &mut self,
        progress: &mut dyn MetadataProgress,
    ) -> Result<(MetadataSnapshot, ResolutionReport), DbError> {
        self.reject_explicit_acquisition()?;
        let (snapshot, layout, report) =
            acquire_metadata(&mut MsSqlMetadataSource::new(self), progress).await?;
        self.layout = Some(layout);
        Ok((snapshot, report))
    }

    /// Reads the whole configuration of the base in one read-only
    /// transaction: the metadata [`MsSqlSession::metadata`] answers,
    /// every resource of `Config`, and the resources of each extension.
    pub async fn configuration(
        &mut self,
        progress: &mut dyn MetadataProgress,
    ) -> Result<AcquiredConfiguration, DbError> {
        self.reject_explicit_acquisition()?;
        let acquired = acquire_configuration(&mut MsSqlMetadataSource::new(self), progress).await?;
        self.layout = Some(acquired.layout);
        Ok(acquired)
    }

    /// Reads selected Config resources with metadata and extensions.
    ///
    /// # Errors
    ///
    /// Answers a database, selector, decoding or retention error.
    pub async fn configuration_selected(
        &mut self,
        progress: &mut dyn MetadataProgress,
        selector: &mut dyn ConfigSelector,
    ) -> Result<AcquiredConfiguration, DbError> {
        self.reject_explicit_acquisition()?;
        let acquired =
            acquire_selected_configuration(&mut MsSqlMetadataSource::new(self), progress, selector)
                .await?;
        self.layout = Some(acquired.layout);
        Ok(acquired)
    }

    /// Читает физические индексы без `Config`, `ConfigCAS` и подробных объектов.
    /// Результат хранится у потребителя и переиспользуется при гидратации без SQL.
    /// Повторный явный вызов заново читает индексы; атомарный снимок не обещается.
    ///
    /// # Errors
    /// Возвращает ошибку сеанса, схемы, запроса, декодирования или тайм-аута.
    pub async fn configuration_metadata_inputs(
        &mut self,
    ) -> Result<crate::ConfigurationMetadataInputs, DbError> {
        self.reject_explicit_acquisition()?;
        let known = self.layout;
        let mut source = MsSqlMetadataSource::new(self);
        let acquired = crate::metadata_inputs::acquire_inputs(&mut source, known).await?;
        drop(source);
        self.layout = Some(acquired.layout);
        Ok(acquired)
    }

    /// Читает только уникальные имена `Config`, без `BinaryData`.
    /// Количество и суммарный UTF-8 размер ограничены пределами удержания.
    ///
    /// # Errors
    /// Возвращает ошибку сеанса, запроса, лимита либо тайм-аута.
    pub async fn configuration_resource_names(&mut self) -> Result<Vec<String>, DbError> {
        self.reject_explicit_acquisition()?;
        let known = self.layout;
        let mut source = MsSqlMetadataSource::new(self);
        let (layout, names) = crate::metadata_inputs::acquire_names(&mut source, known).await?;
        drop(source);
        self.layout = Some(layout);
        Ok(names)
    }

    /// Читает физические структуры расширений без `Config` и `ConfigCAS`.
    /// Результат ограничен существующими бюджетами хранения и распаковки.
    ///
    /// # Errors
    /// Возвращает ошибку сеанса, запроса, лимита или декодирования структуры.
    pub async fn configuration_extension_metadata(
        &mut self,
    ) -> Result<Vec<open_sdbl::metadata::ExtensionMetadata>, DbError> {
        self.reject_explicit_acquisition()?;
        let known = self.layout;
        let mut source = MsSqlMetadataSource::new(self);
        let (layout, names) =
            crate::metadata_inputs::acquire_extensions(&mut source, known).await?;
        drop(source);
        self.layout = Some(layout);
        Ok(names)
    }

    /// Приобретает только `root`, описатель конфигурации и каталог расширений.
    /// Вызывает `root_resource_name` и `configure`, но не `retain`.
    /// Не читает `ConfigCAS`, `DBNames`, `SchemaStorage` и каталог таблиц.
    /// Последующие вызовы не образуют атомарного снимка с этим чтением.
    ///
    /// # Errors
    /// Возвращает ошибку сеанса, запроса, селектора, сборки частей или лимита.
    pub async fn configuration_bootstrap(
        &mut self,
        selector: &mut dyn ConfigSelector,
    ) -> Result<crate::ConfigurationBootstrap, DbError> {
        self.reject_explicit_acquisition()?;
        let known = self.layout;
        let limits = self.limits();
        let mut source = MsSqlMetadataSource::new(self);
        let acquired = crate::indexed::bootstrap(&mut source, known, selector, limits).await?;
        drop(source);
        self.layout = Some(acquired.layout);
        Ok(acquired)
    }

    /// Читает только перечисленные ресурсы `Config`, не вызывая селектор.
    /// Повторы устраняются с сохранением порядка; концевые пробелы имён удаляются.
    /// Пустой список не обращается к таблице ресурсов.
    ///
    /// # Errors
    /// Возвращает ошибку сеанса, отсутствующего ресурса, частей, запроса или лимита.
    pub async fn configuration_resources(
        &mut self,
        names: &[&str],
    ) -> Result<Vec<crate::pipeline::ConfigResource>, DbError> {
        self.read_resources(names, false).await
    }

    /// Читает только ресурсы `ConfigCAS` с указанными ключами содержимого.
    /// Логические имена переводятся в ключи существующим `parse_extension_index`.
    ///
    /// # Errors
    /// Возвращает ошибку сеанса, отсутствующего ресурса, частей, запроса или лимита.
    pub async fn extension_resources(
        &mut self,
        keys: &[open_sdbl::metadata::ContentKey],
    ) -> Result<Vec<crate::pipeline::ConfigResource>, DbError> {
        let keys = crate::indexed::keys(keys);
        let names = keys.iter().map(String::as_str).collect::<Vec<_>>();
        self.read_resources(&names, true).await
    }

    async fn read_resources(
        &mut self,
        requested: &[&str],
        extension: bool,
    ) -> Result<Vec<crate::pipeline::ConfigResource>, DbError> {
        self.reject_explicit_acquisition()?;
        let limits = self.limits();
        let names = crate::indexed::names(requested, limits)?;
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let known = self.layout;
        let mut source = MsSqlMetadataSource::new(self);
        let (layout, resources) =
            crate::indexed::resources(&mut source, known, &names, extension, limits).await?;
        drop(source);
        self.layout = Some(layout);
        Ok(resources)
    }

    /// The storage layout of the base, known after a metadata read.
    pub const fn layout(&self) -> Option<StorageLayout> {
        self.layout
    }

    /// Probes the service-table layout without starting a transaction; used
    /// by diagnostics and live tests.
    #[cfg(test)]
    pub(crate) async fn storage_layout(&mut self) -> Result<StorageLayout, DbError> {
        MsSqlMetadataSource::new(self).detect_layout().await
    }

    /// Runs one read-only statement and decodes `column_count` columns.
    pub async fn query(&mut self, sql: &str, column_count: usize) -> Result<QueryRows, DbError> {
        let mut rows = QueryRows::new();
        self.query_each(sql, column_count, |row| {
            rows.push(row);
            Ok(RowFlow::Continue)
        })
        .await?;
        Ok(rows)
    }

    /// Reads one read-only statement row by row.
    ///
    /// Each row is decoded on its own and handed to `on_row` before the
    /// next is read from the server. Answering [`RowFlow::Stop`] ends the
    /// read there: the rows that follow are never fetched or decoded.
    ///
    /// Stopping early **costs the connection**. This crate gives SQL
    /// Server no execution limit — `SET LOCK_TIMEOUT` bounds lock waiting
    /// only — so dropping the statement is the only way to end it on the
    /// server, and a TDS stream abandoned between protocol messages cannot
    /// be reused. The session is therefore poisoned, reports
    /// [`MsSqlSession::is_dead`], and the caller reconnects with
    /// [`MsSqlSession::cancel_and_reconnect`].
    ///
    /// # Errors
    ///
    /// Returns what the server reported, what decoding a row reported, or
    /// what `on_row` returned.
    pub async fn query_each(
        &mut self,
        sql: &str,
        column_count: usize,
        on_row: impl FnMut(Vec<Cell>) -> Result<RowFlow, DbError>,
    ) -> Result<(), DbError> {
        #[cfg(feature = "plan-test-trace")]
        crate::plan_trace::record(crate::plan_trace::Request::Read, sql);
        self.ensure_transaction_usable()?;
        let explicit = self.explicit_transaction;
        if explicit {
            self.transaction_active().await?;
        } else {
            self.execute_batch("BEGIN TRANSACTION").await?;
        }
        self.transaction_operation_pending = true;
        let limits = self.limits;
        let client = self.client_mut()?;
        let result = query_timeout(limits, "MSSQL user query", async {
            let rows = client
                .simple_query(sql)
                .await
                .map_err(DbError::mssql_query)?
                .into_row_stream();
            let decoded =
                rows.map(move |row| mssql_row(&row.map_err(DbError::mssql_query)?, column_count));
            drive_rows(decoded, on_row).await
        })
        .await;
        self.transaction_operation_pending = false;
        match result {
            Ok(ReadEnd::Exhausted) if explicit => self.transaction_active().await.map(|_| ()),
            // The statement ran out: the stream is between messages only
            // if it was abandoned, so a finished read commits as before.
            Ok(ReadEnd::Exhausted) => match self.execute_batch("COMMIT TRANSACTION").await {
                Ok(()) => Ok(()),
                Err(error) => Err(self.rollback_after_error(error).await),
            },
            // The caller stopped: the statement is still producing rows on
            // the server, and the only way to end it is to drop what
            // carries it.
            Ok(ReadEnd::Stopped) => {
                self.poison_and_drop();
                Ok(())
            }
            Err(error) => Err(self.rollback_after_error(error).await),
        }
    }

    /// Execute a generated statistics command outside user transactions and SHOWPLAN.
    pub(crate) async fn maintain_statistics(&mut self, sql: &str) -> Result<(), DbError> {
        #[cfg(feature = "plan-test-trace")]
        crate::plan_trace::record(crate::plan_trace::Request::Maintenance, sql);
        self.ensure_transaction_usable()?;
        if self.explicit_transaction {
            return Err(DbError::Database(
                "statistics collection during an explicit transaction is unsupported".into(),
            ));
        }
        // An interrupted batch must not leave a partially drained TDS response reusable.
        self.transaction_operation_pending = true;
        let result = self.execute_batch(sql).await;
        self.transaction_operation_pending = false;
        result
    }

    pub(crate) async fn estimated_plan(&mut self, sql: &str) -> Result<String, DbError> {
        #[cfg(feature = "plan-test-trace")]
        crate::plan_trace::record(crate::plan_trace::Request::Estimate, sql);
        self.ensure_transaction_usable()?;
        // Own the transport across all three batches. Dropping this future at
        // any await closes the connection and leaves the session unusable.
        let mut client = self.client.take().ok_or(DbError::SessionClosed)?;
        self.poisoned = true;
        let limits = self.limits;
        let toggle = |enabled| {
            if enabled {
                "SET SHOWPLAN_XML ON"
            } else {
                "SET SHOWPLAN_XML OFF"
            }
        };
        let enabled = mssql_rows(&mut client, limits, "enable SHOWPLAN_XML", toggle(true)).await;
        let document = match enabled {
            Ok(_) => mssql_rows(&mut client, limits, "estimated query plan", sql)
                .await
                .and_then(|rows| {
                    let row = exactly_one_mssql_row(&rows, "estimated query plan")?;
                    let text = row
                        .try_get::<&str, _>(0)
                        .ok()
                        .flatten()
                        .or_else(|| {
                            row.try_get::<&tiberius::xml::XmlData, _>(0)
                                .ok()
                                .flatten()
                                .map(AsRef::as_ref)
                        })
                        .ok_or_else(|| DbError::Data("missing Showplan document".into()))?;
                    if text.len() > open_sdbl_plan::physical::MAX_PLAN_BYTES {
                        return Err(DbError::Data("estimated plan exceeds size limit".into()));
                    }
                    Ok(text.to_owned())
                }),
            Err(e) => Err(e),
        };
        if document
            .as_ref()
            .is_err_and(DbError::requires_mssql_disconnect)
        {
            return document;
        }
        mssql_rows(&mut client, limits, "restore SHOWPLAN_XML", toggle(false)).await?;
        self.client = Some(client);
        self.poisoned = false;
        match document {
            Err(DbError::MsSql { source, .. }) if source.code() == Some(262) => Err(DbError::Data(
                "SQL Server denied SHOWPLAN permission for the estimated plan (262)".into(),
            )),
            other => other,
        }
    }

    /// Drops the session and opens a new one, the only way SQL Server
    /// cancellation is safe here.
    pub async fn cancel_and_reconnect(&mut self) -> Result<(), DbError> {
        // Dropping an in-flight Tiberius future can leave the TDS stream between
        // protocol messages. Do not send cleanup commands on that connection.
        self.poison_and_drop();
        let connection = self.connection.clone();
        let replacement = Self::connect_with_secrets(
            &connection,
            self.secrets.clone(),
            self.limits,
            self.transport_security,
        )
        .await?;
        *self = replacement;
        Ok(())
    }

    /// Closes the session.
    pub async fn close(self) -> Result<(), DbError> {
        drop(self.client);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/mssql_session.rs"]
mod tests;
