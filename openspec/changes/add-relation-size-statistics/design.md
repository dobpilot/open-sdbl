# Design

## Context

See [the proposal](proposal.md) for the operator problem. The console builds `\dt` from `MetadataSnapshot::objects` in `repl/describe.rs`. The gateway builds a different inventory, including tabular sections and virtual views, in `catalog/model.rs`. Its synthetic OIDs belong to a gateway state. The SQL evaluator currently returns zero for two size functions and `class_row` initializes reltuples to -1.

The catalog contract requires zero backend calls while handling client catalog SQL. The existing `plan.rs` statistics reader works per referenced table and column, and its collection path may maintain optimizer statistics. Applying that path to an entire inventory would make listing expensive and introduce unintended writes.

## Goals / Non-Goals

**Goals**

- Give the same physical table the same meaning on both surfaces. Retain their separate inventories and refresh policies.
- Keep measured bytes exact, estimates identifiable and missing facts independent. Preserve a safe representation even when access decisions fail.
- Bound acquisition work and share immutable state across authenticated connections.

**Non-goals**

No background poller, time series, whole-database size, physical index inventory, arbitrary SQL passthrough, new optimizer maintenance or change to query planning. No attempt to model every PostgreSQL function overload or implement psql pattern parsing in the local console.

## Decisions

### 1. Share a small typed API in open-sdbl-db

```text
resolved metadata --> verified storage targets --> DatabaseSession
                                                        |
                                       bounded catalog reads by dialect
                                                        |
                                                 RelationStats
                                              /               \
                                  console invocation      gateway state
                                         |                      |
                                    print_table          virtual OID index
                                                                |
                                                     authorized catalog SQL
```

Add a `relation_stats` module beside `plan`. Use an exhaustive match on `DatabaseSession` to select private provider queries. Both drivers and async session limits already exist. A third provider will require a new match arm. A trait object, extra runtime, separate crate or shared mutable cache would add complexity without a second execution model.

Expose a documented async `DatabaseSession::relation_statistics` operation taking a deduplicated set of validated storage targets. Return a report containing facts by physical key and bounded issue categories. Reserve `Result::Err` for failures which prevent continued session use. Keep driver messages out of catalog rows. Use a typed key scoped to the provider schema, a checked nonnegative byte count fitting `i64`, and independent `Option` values for main, table and index bytes, estimated rows and statistics time. Compute total with checked addition. Keep date parts and UTC or local provenance together. Reuse existing cell decoding. A shared pure formatter implements PostgreSQL 13 integer rounding with wide intermediates, including signed limits. Callers choose column labels and missing-value text.

### 2. Resolve identity before measuring

Use one pure resolver for the inventory consumers. Anchor the owner in `ObjectId` and its canonical physical table. For a section use owner identity, the unique nested descriptor and its exact DBNames VT number, following `src/query/core/resolve.rs`. Factor an existing deterministic lookup into a pure core helper if necessary. Consult `live_table` and `extension_live_tables`, including the case of one exact live variant. Require authoritative section storage and a single distinct live binding. Keep a section separate from its owner. Reject collisions, unresolved dependencies, multiple live branches, virtual sources and built-ins. Never derive provider identifiers from a psql pattern, displayed synonym or supplied OID.

Carry the resolved key and scope evidence alongside the candidate's saved access requests during catalog construction. Reuse storage and separator evidence from resolution. If it cannot prove an unseparated target, withhold metrics. Synthetic NULL separator values used in `compile_candidate` to discover columns cannot establish that proof. Summing all tables sharing a name prefix would mix owners, sections, extension branches and service tables.

### 3. Read a bounded set at a time

Deduplicate by resolved physical key and use batches of up to 512 targets. Use predefined schema-qualified queries, with names supplied as bound data or via the existing provider literal escaping helpers applied only to validated names. Stream rows through the session's read-only path. Match returned keys to the requested set, reject ambiguous matches and never partially publish an interrupted batch. Stop after a failed batch, keeping completed batches. Apply the existing limits, cancellation and connection health checks. No unbounded task fan-out or per-table fallback.

| Fact | PostgreSQL 13+ in public | SQL Server 2008 R2+ in dbo |
|---|---|---|
| Main | `pg_relation_size(c.oid)` | Unknown |
| Table | `pg_table_size(c.oid)` including TOAST and auxiliary forks | Used pages of heap or clustered partitions times 8192 |
| Indexes | `pg_indexes_size(c.oid)` | Used pages of secondary indexes times 8192 |
| Estimated rows | Nonnegative `pg_class.reltuples` | Sum `sys.partitions.rows` once for index IDs 0 and 1 |
| Latest statistics time | Later known value from `pg_stat_user_tables.last_analyze` and `last_autoanalyze` in UTC | Maximum visible `STATS_DATE` from `sys.stats` in server local time |

Use PostgreSQL physical OIDs only inside the provider query. Join by namespace and table, left join optional statistics, and follow PostgreSQL's own per-relation partition semantics. Never infer bytes from relpages or issue a second scan for the total. Measurements can change during acquisition.

For SQL Server rowstore use `sys.tables`, `sys.schemas`, `sys.indexes`, `sys.partitions` and `sys.allocation_units`. Attach in-row and overflow units by hobt_id, LOB units by partition_id, excluding dropped units. Aggregate pages, row counts and dates independently before joining by object_id to avoid multiplying rows. Use wide sums, checked conversion and distinguish a confirmed absence of secondary indexes from incomplete visibility. Leave unsupported storage such as columnstore or incomplete allocation mappings unknown. This avoids requiring database-wide DMV permissions. SQL Server clustered storage counts toward table size. No equivalent main fork is claimed.

References for implementation and fixtures include [PostgreSQL size functions](https://www.postgresql.org/docs/13/functions-admin.html), [PostgreSQL table statistics](https://www.postgresql.org/docs/13/monitoring-stats.html), [PostgreSQL 13 rounding](https://github.com/postgres/postgres/blob/REL_13_STABLE/src/backend/utils/adt/dbsize.c), [SQL Server allocation units](https://learn.microsoft.com/en-us/sql/relational-databases/system-catalog-views/sys-allocation-units-transact-sql) and [STATS_DATE](https://learn.microsoft.com/en-us/sql/t-sql/functions/stats-date-transact-sql).

### 4. Publish one immutable gateway generation

In `GatewayState::acquire_with_transport` retain the existing required metadata and rights acquisition. Build candidates off the async worker as today. For eligible keys, acquire optional facts with an isolated read-only session using the same credentials, limits and transport policy as the existing inspection path. Bound the whole optional phase by the query timeout and close or discard the session on every exit. Keep inspection independent. Publish the completed state through the existing replacement mechanism. `from_parts` defaults to unknown facts. No locks across awaits, new TTL or background refresh.

Index the facts by the assigned virtual OID in an immutable `Arc`-backed map. Project reltuples into pg_class during construction and reset it to -1 for excluded rows when filtering. Extend `Visibility` with a separate set of measurable OIDs. In `Connection::catalog` retain the outcome of `decisions`, require all expected owner and section decisions to be unrestricted and preserve existing column checks. Missing evidence fails closed. Apply separation exclusions even to unrestricted personalization. Resolve every scalar call through one authorized lookup, including constants, casts and bind parameters. Never fall back to the complete map on a miss. Share the immutable inventory and keep only authorization state per connection.

Client queries continue to run synchronously in memory. Fetching live sizes inside catalog evaluation would violate the catalog contract even if the whole listing used one SQL statement. Refresh on SIGHUP replaces the measurements with the metadata. A missing measurement in the new generation cannot inherit an old OID's value.

### 5. Adapt the two interfaces

- **Gateway.** Register names, arities and result OIDs in `catalog/sql/func.rs` for the functions in the catalog delta. Use the existing `Value::Reg` resolution, NULL propagation, allocation budgets and wire encoding. Preserve the existing float8 type of reltuples. Use `open_sdbl_stats_updated(oid)` as a small extension because SQL Server statistics updates have different semantics from PostgreSQL analyze events. Keep the existing unsupported `pg_stat_get_live_tuples` diagnostic.
- **psql.** The client sends SQL. Its [verbose listing](https://github.com/postgres/postgres/blob/REL_18_STABLE/src/bin/psql/describe.c) formats `pg_table_size(c.oid)`, joins pg_am and asks for a comment. Keep the client-selected projection intact. Test the actual SQL from both supported client versions.
- **Console.** Dispatch exact `\dt+` in `repl/meta.rs`. Pass the access, restriction and session context from `repl/mod.rs`. Use `RestrictionStore::for_request` and, under `\as`, `user_decisions` before selecting targets. Keep the local operator's normal database visibility when no user is selected, subject to manual restrictions and separation. Share `print_tables` row construction and sort order. Append optional cells and continue using bounded escaping. Deduplicate warnings and follow the existing dead-session handling.

## Risks / Trade-offs

- **Stale sizes** → Document acquisition time semantics and show how to refresh. The statistics date is the provider's last recorded update, independent of when measurements were read.
- **Startup cost on large bases** → Assert bounded batch counts, exercise the existing 10,000-relation fixture, time the optional phase independently and verify no backend work on repeated listings.
- **Misleading absence** → Test zero, missing, overflow, ambiguous mapping and lack of privileges independently. Retain the existing -1 sentinel only for unknown reltuples.
- **Cross-user disclosure** → Test the same OID on concurrent connections with different rights, across state replacement and through expressions in WHERE and ORDER BY.

## Migration Plan

Ship the database reader first, then both adapters and the updated corpus together. Document the former zero stubs, SQL NULL handling, unsupported overloads and refresh behavior. Operators need no schema migration or new grants. Rolling back the binary restores the former behavior and discards the in-memory measurements.
