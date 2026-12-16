# Relation statistics verification

## PostgreSQL

Use a disposable local PostgreSQL 13 database named `postgres`. Set
`OPEN_SDBL_SIZE_TEST_PORT` to its port on 127.0.0.1 and supply `PGPASSWORD`
for the fixture login. The setup runs separately from the read-only tests.

```sql
CREATE TABLE public._reference53(id int PRIMARY KEY, v text);
INSERT INTO public._reference53
SELECT n, (SELECT string_agg(md5((n+j)::text),'') FROM generate_series(1,500) j)
FROM generate_series(1,80) n;
ANALYZE public._reference53;
CREATE SCHEMA other;
CREATE TABLE other._reference53(id int);
CREATE TABLE public._reference54(id int);
CREATE TABLE public._reference55(id int) PARTITION BY RANGE(id);
CREATE TABLE public._reference56 PARTITION OF public._reference55 DEFAULT;
INSERT INTO public._reference55 VALUES (42);
```

```sh
cargo test -p open-sdbl-db --lib postgres_size_reference -- --ignored --nocapture
cargo test -p open-sdbl-cli --bin open-sdbl verbose_tables_live -- --ignored --nocapture
cargo test -p open-sdbl-pgwire --lib psql_catalog_introspection -- --ignored
```

The first two tests ran with PostgreSQL 13.23. The console test also ran with
`OPEN_SDBL_SIZE_TEST_USER` set to a local role denied execution of
`pg_catalog.pg_table_size(regclass)` and `OPEN_SDBL_SIZE_TEST_DENIED=1`.
The redirected script retained both listings and issued one warning.
The gateway client test ran with psql 13.23 and 18.6, selected via
`OPEN_SDBL_PSQL`.

A separate local check read the same physical table through the database
session and attached the result to the gateway fixture. An existing client
queried the same OID before and after replacing the state. This exercised
publication directly, without sending an OS signal to a production daemon.

| Observation | Console Size | Gateway Size | Gateway Indexes |
| --- | --- | --- | --- |
| Stable table | 2696 kB | 2696 kB | 16 kB |
| After inserting another 160 rows | 5312 kB | 2696 kB | 16 kB |
| After state replacement | 5312 kB | 5312 kB | 16 kB |

One local debug run measured 10,000 empty PostgreSQL tables in 1.73 s.
The batching test checks 20 reads for this inventory. The release fixture
`catalog_build_10000_relations` measured 140 ms for building the catalog and
attaching synthetic observations. These timings describe separate operations
and are environment dependent.

## SQL Server

SQL Server 2019 (15.0.2000.5) on the demo 1C base returned matching table bytes,
index bytes, base row estimates and latest visible statistics times for all 369
eligible owner tables. The live reference test resolves the inventory from the
base and compares the provider with `sys.dm_db_partition_stats` and an independent
`TOP (1) ... ORDER BY STATS_DATE(...) DESC` query. The DMV is needed only for
verification. Use a stable 1C test base, the existing `OPEN_SDBL_MSSQL_TEST_*`
settings and `MSSQL_PASSWORD` to repeat this check.

```sh
cargo test -p open-sdbl-db --lib mssql_size_reference -- --ignored --nocapture
```

The console listed 1,531 objects with the ordinary 1,000-row display limit.
The gateway acquired 379 targets including section storage. A pgwire test client
using fixture authentication read the real catalog through two acquisitions
on the same connection. For the bank directory, both generations matched the
console on all five cells. The main fork function returned NULL.

| Size | Indexes | Total | Est. rows | Stats updated (server local) |
| --- | --- | --- | --- | --- |
| 1600 kB | 3448 kB | 5048 kB | 4840 | 2026-09-01T21:18:14 |

The growth check used only connection-local temporary tables in `tempdb`.
All three measurements agreed with the independent DMV results.

| Storage | Rows | Table bytes | Secondary bytes | LOB pages | Overflow pages |
| --- | --- | --- | --- | --- | --- |
| Heap | 1 | 65536 | 0 | 4 | 2 |
| Clustered with secondary index | 1 | 65536 | 16384 | 4 | 2 |
| After adding eight rows | 9 | 360448 | 16384 | 23 | 10 |

The two indexed observations are replayed by both interfaces using
`tests/support/relation_statistics.rs`. The console displays 352 kB on its next
read. The gateway retains 64 kB until state replacement, then displays 352 kB.
The live demo tables remained unchanged. A temporary columnstore returned
unknown sizes. Synthetic catalog rows on both SQL Server and PostgreSQL covered
multiple base partitions, missing allocations and different statistics dates.

The guest context in `tempdb` received SQL Server error 916 for the demo catalog.
The session successfully read measurements again after reverting the context.
The scripted TDS peer separately exercised error 229 with verified rollback,
cancellation and timeout. No database grants were changed.
