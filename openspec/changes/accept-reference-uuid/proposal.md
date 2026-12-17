# Proposal

## Why

Analysts have canonical 1C UUIDs. Passing one in the physical RRRef field fails with a generic parameter error and stripping the hyphens silently selects different bytes.

## What Changes

- Accept an explicit `uuid` alternative to `hex` on typed references in all three analysis tools.
- Normalize before forwarding to pgwire and identify malformed reference bindings without returning values.
- Publish examples and constraints through MCP discovery, OpenAPI and the operator guide.

## Capabilities

### New Capabilities

### Modified Capabilities

- `mcp-analysis-inputs` gains canonical reference input and safe diagnostics.

## Impact

The shared client, MCP and pgwire share one reference contract. Existing clients can keep sending physical bytes. No change to query execution or visibility.
