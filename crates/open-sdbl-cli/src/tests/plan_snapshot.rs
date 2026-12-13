//! Test-only drift checks for existing databases. No application values leave the server.
use super::{digest, reference::Reader};
use serde_json::{Value, json};
use std::process::Command;

/// Pin build inputs separately from database state so a candidate can differ from its baseline.
pub(super) fn build_identity() -> Value {
    let output = |program: &str, args: &[&str]| {
        let result = Command::new(program).args(args).output().unwrap();
        assert!(result.status.success());
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    json!({"revision":output("git",&["rev-parse","HEAD"]),
        "rustc":output("rustc",&["-V"]), "lock":digest(include_bytes!("../../../../Cargo.lock")),
        "binary":digest(std::fs::read(std::env::current_exe().unwrap()).unwrap())})
}

impl Reader {
    /// Compare relation identities, row mutation counters, index and statistics inventories.
    pub(super) async fn snapshot(&mut self) -> Value {
        match self {
            Self::Closed => panic!("closed reference"),
            Self::Pg(client) => {
                // Capture only hashes of identities and counters on the current deployment.
                let row=client.query_one("SELECT
                    md5(concat_ws('|',current_database(),current_user,pg_postmaster_start_time(),d.stats_reset,
                        current_setting('search_path'),current_setting('TimeZone'),current_setting('DateStyle'),
                        current_setting('default_statistics_target'),current_setting('work_mem'))),
                    (SELECT md5(string_agg(concat_ws('/',s.relid,c.relfilenode,s.relname,s.n_tup_ins,s.n_tup_upd,s.n_tup_del),',' ORDER BY s.relid))
                     FROM pg_stat_user_tables s JOIN pg_class c ON c.oid=s.relid WHERE s.schemaname='public'),
                    (SELECT md5(string_agg(indexdef,',' ORDER BY indexname)) FROM pg_indexes WHERE schemaname='public'),
                    (SELECT md5(string_agg(concat_ws('/',relid,last_analyze,last_autoanalyze),',' ORDER BY relid))
                     FROM pg_stat_user_tables WHERE schemaname='public'),
                    (SELECT md5(string_agg(concat_ws('/',attrelid,attnum,attname,atttypid,atttypmod,attnotnull),',' ORDER BY attrelid,attnum))
                     FROM pg_attribute JOIN pg_stat_user_tables ON relid=attrelid WHERE schemaname='public' AND attnum>0)
                    FROM pg_stat_database d WHERE datname=current_database()",&[]).await.unwrap();
                let hash = |i: usize| row.get::<_, &str>(i);
                json!({"session":hash(0),"data":hash(1),"indexes":hash(2),"statistics":hash(3),"schema":hash(4)})
            }
            Self::Ms(client) => {
                // Include changes invisible to @@DBTS on tables without rowversion.
                let row=client.simple_query("SELECT CAST(DB_ID() AS int),CONVERT(nvarchar(30),@@DBTS,1),
                    @@OPTIONS,CONVERT(nvarchar(40),sqlserver_start_time,126),
                    (SELECT CHECKSUM_AGG(BINARY_CHECKSUM(p.object_id,p.partition_id,p.rows,COALESCE(u.user_updates,0)))
                     FROM sys.partitions p JOIN sys.tables t ON p.object_id=t.object_id
                     LEFT JOIN sys.dm_db_index_usage_stats u ON u.database_id=DB_ID() AND u.object_id=p.object_id AND u.index_id=p.index_id),
                    (SELECT CHECKSUM_AGG(BINARY_CHECKSUM(object_id,index_id,index_column_id,column_id,is_included_column,is_descending_key)) FROM sys.index_columns),
                    (SELECT CHECKSUM_AGG(BINARY_CHECKSUM(s.object_id,s.stats_id,STATS_DATE(s.object_id,s.stats_id))) FROM sys.stats s JOIN sys.tables t ON t.object_id=s.object_id),
                    (SELECT CHECKSUM_AGG(BINARY_CHECKSUM(object_id,column_id,name,system_type_id,max_length,is_nullable)) FROM sys.columns)
                    FROM sys.dm_os_sys_info").await.unwrap().into_row().await.unwrap().unwrap();
                let number = |i: usize| row.get::<i32, _>(i).unwrap();
                json!({"session":digest(format!("{}:{}:{}",number(0),number(2),row.get::<&str,_>(3).unwrap())),
                    "data":digest(format!("{}:{}",row.get::<&str,_>(1).unwrap(),number(4))),
                    "indexes":number(5),"statistics":number(6),"schema":number(7)})
            }
        }
    }
}
