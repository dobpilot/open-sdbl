# Proposal

## Why

Operators cannot tell which 1C tables consume disk space from the console or the gateway. The virtual catalog returns zero for two size functions and lacks the pair used by psql `\dt+`, so even a large table can appear empty.

## What Changes

- Collect table and index bytes, estimated rows and the latest available statistics update time from PostgreSQL and SQL Server catalogs in bounded read-only batches.
- Add `\dt+` to the local console with the existing `\dt` inventory plus size, index, total, row estimate and statistics time columns. Keep `\dt` unchanged.
- Support standard psql `\dt+` listings and patterns through virtual catalog SQL. Publish measurements with each gateway state and keep catalog queries local. Let SQL clients inspect individual sizes and estimates by virtual relation identity.
- **BREAKING** Replace constant zeros from `pg_relation_size` and `pg_total_relation_size` with measured values or SQL NULL. Reject unsupported signatures. Preserve a measured zero.
- Withhold global measurements for restricted or separated data. Treat collection here as observation of existing database statistics. Keep optimizer maintenance in the existing EXPLAIN paths and leave historical monitoring outside this proposal.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `crate-architecture` — shared typed relation measurements and provider-specific read-only acquisition.
- `pgwire-gateway` — acquisition and lifetime of optional measurements across startup and refresh.
- `pgwire-catalog` — PostgreSQL size functions, psql compatibility, statistics and access filtering.
- `query-repl` — console `\dt+`, help, completion and missing-data behavior.

## Impact

`open-sdbl-db` gains a documented Rust API shared by `open-sdbl-cli` and `open-sdbl-pgwire`. Gateway acquisition and explicit console listings incur extra catalog work. Gateway values can age until refresh. No new production dependencies, connection options, database objects or changes to SDBL compilation are required.
