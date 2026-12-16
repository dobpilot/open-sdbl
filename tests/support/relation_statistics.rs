//! The console and gateway replay the same observations and expected cells.
use open_sdbl_db::relation_stats::{ByteSize, RelationStats, StatisticsTimestamp};
use open_sdbl_db::{DatabaseDialect, DateTimeParts};

#[derive(Clone, Copy)]
pub(crate) struct Observation {
    pub stats: RelationStats,
    pub cells: [&'static str; 5],
}

pub(crate) fn growth(dialect: DatabaseDialect) -> [Observation; 2] {
    let observation = |table, indexes, rows, time, cells| Observation {
        stats: RelationStats {
            table_bytes: ByteSize::new(table),
            index_bytes: ByteSize::new(indexes),
            estimated_rows: Some(rows),
            stats_updated: Some(time),
            ..Default::default()
        },
        cells,
    };
    match dialect {
        DatabaseDialect::Postgres => {
            let time = StatisticsTimestamp::Utc(DateTimeParts::from_unix_days(0, 0));
            let iso = "1970-01-01T00:00:00Z";
            [
                observation(
                    16384,
                    8192,
                    75,
                    time,
                    ["16 kB", "8192 bytes", "24 kB", "75", iso],
                ),
                observation(
                    32768,
                    8192,
                    75,
                    time,
                    ["32 kB", "8192 bytes", "40 kB", "75", iso],
                ),
            ]
        }
        DatabaseDialect::MsSql { .. } => {
            // SQL Server 2019, a local temporary rowstore with LOB and overflow pages.
            let time = StatisticsTimestamp::ServerLocal(DateTimeParts {
                year: 2026,
                month: 12,
                day: 16,
                hour: 12,
                minute: 48,
                second: 7,
            });
            let iso = "2026-12-16T12:48:07";
            [
                observation(65536, 16384, 1, time, ["64 kB", "16 kB", "80 kB", "1", iso]),
                observation(
                    360448,
                    16384,
                    9,
                    time,
                    ["352 kB", "16 kB", "368 kB", "9", iso],
                ),
            ]
        }
    }
}
