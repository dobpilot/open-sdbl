# Proposal

## Why

Analysts need the BSL, schema and dataset queries behind a report variant to design a mart and choose monthly extraction boundaries. The existing MCP tools analyze SDBL but cannot resolve a report link.

## What Changes

- Resolve a variant, registered file or configuration report/processor through the authorized pgwire inspection functions.
- Support declared modules, forms and templates in the measured external processor profile as well as ERF.
- Offer bounded resources, text and dataset tools to MCP and OpenAPI clients. Document a mart workflow without executing BSL or loading rows.

## Capabilities

### New Capabilities
- mcp-report-sources

### Modified Capabilities
- pgwire-gateway, onec-metadata, crate-architecture

## Impact

The pgwire identity is shared across all tools under the follow-up change route-mcp-through-pgwire. Existing gateway permission checks apply. No new dependencies in the core.
