# Proposal

## Why

An analyst optimizing a 1C report needs to connect logical fields to indexes, storage, and estimates after filtering, then check a rewrite against the original. AI-Factory needs this evidence over MCP without receiving database credentials or result rows.

## What Changes

- Add an authenticated Streamable HTTP application for a single operator-configured PostgreSQL or SQL Server base.
- Offer the same actions over JSON HTTP with an importable OpenAPI schema and a private operator token.
- Expose searchable metadata, attributes, ordered index keys, database and table sizes, statistics, logical plans, optional native estimates and optimization checks.
- Allow bounded result comparison only with explicit operator and caller opt-in. Never expose a SQL execution tool or run statistics maintenance.

## Capabilities

### New Capabilities
- `sdbl-mcp`: MCP tools for report analysis and validation.

### Modified Capabilities
- `crate-architecture`: allow a separate network application and add database-wide size evidence.

## Impact

New application package and read-only database API. The core library, CLI default, pgwire protocol and existing EXPLAIN behavior stay unchanged.
