use super::ByteSize;
use crate::{Cell, DatabaseDialect, DatabaseSession, DbError};

/// Current database footprint. PostgreSQL measures on-disk database storage.
/// SQL Server reports allocated ROWS and LOG files, including free capacity.
/// Other file types, such as FILESTREAM, are outside that accounting basis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatabaseSize {
    /// Database directories across PostgreSQL tablespaces, excluding WAL.
    Postgres(ByteSize),
    /// Allocated SQL Server data and transaction log files.
    MsSql {
        /// Allocated ROWS file bytes.
        data: ByteSize,
        /// Allocated LOG file bytes.
        log: ByteSize,
    },
}

impl DatabaseSize {
    /// Total within the provider's basis, or unknown on overflow.
    pub fn total(self) -> Option<ByteSize> {
        match self {
            Self::Postgres(size) => Some(size),
            Self::MsSql { data, log } => ByteSize::new(data.bytes().checked_add(log.bytes())?),
        }
    }
}

fn bytes(cell: &Cell) -> Result<ByteSize, DbError> {
    cell.render()
        .parse()
        .ok()
        .and_then(ByteSize::new)
        .ok_or_else(|| DbError::Data("unavailable database size".into()))
}

impl DatabaseSession {
    /// Measure only the currently connected database using a fixed catalog query.
    ///
    /// # Errors
    /// Returns a provider error or a diagnostic for missing or invalid file sizes.
    pub async fn database_size(&mut self) -> Result<DatabaseSize, DbError> {
        let (sql, width) = match self.dialect() {
            DatabaseDialect::Postgres => (
                "SELECT pg_catalog.pg_database_size(pg_catalog.current_database())",
                1,
            ),
            DatabaseDialect::MsSql { .. } => (
                "SELECT
              SUM(CASE WHEN type=0 THEN CAST(size AS bigint) END)*8192,
              SUM(CASE WHEN type=1 THEN CAST(size AS bigint) END)*8192
              FROM sys.database_files",
                2,
            ),
        };
        let rows = self.query(sql, width).await?;
        match rows.first().map(Vec::as_slice) {
            Some([size]) => Ok(DatabaseSize::Postgres(bytes(size)?)),
            Some([data, log]) => Ok(DatabaseSize::MsSql {
                data: bytes(data)?,
                log: bytes(log)?,
            }),
            _ => Err(DbError::Data("unexpected database size response".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn size_accounts_for_files_without_inventing_zero() {
        let size = |n| ByteSize::new(n).unwrap();
        assert_eq!(DatabaseSize::Postgres(size(0)).total(), Some(size(0)));
        assert_eq!(
            DatabaseSize::MsSql {
                data: size(8192),
                log: size(16384)
            }
            .total(),
            Some(size(24576))
        );
        assert_eq!(
            DatabaseSize::MsSql {
                data: size(i64::MAX),
                log: size(1)
            }
            .total(),
            None
        );
        for c in [Cell::Null, Cell::Number("-1".into())] {
            assert!(bytes(&c).is_err());
        }
    }
}
