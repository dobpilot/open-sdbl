## Why

AI Factory supplies typed 1C dates as local ISO strings. The current schema
rejects them before a report can be planned, even with valid SDBL.

## What Changes

- Accept local dates and whole-second local date-times alongside numeric parts.
- Publish both representations for all typed inputs in OpenAPI and MCP discovery.
- Keep the numeric representation on the connection to existing gateways.

## Capabilities

### New Capabilities
- `mcp-date-parameters` defines supported local dates and conversion to gateway inputs.

## Impact

Affects shared request decoding, MCP discovery, examples and agent instructions.
No new operation, authorization change or database access is required.
