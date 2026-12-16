## Why

A database outage surfaced as gateway_unavailable on every report tool. Operators
need to tell which service to check and agents need to stop repeating failed calls.

## What Changes

- Preserve safe distinctions between pgwire connectivity, database reachability,
  pgwire authentication, connection capacity and timeouts on both transports.
- **BREAKING** For HTTP actions use 503 for dependency failures and 504 for timeouts
  in place of the generic 422. Domain errors keep 422.
- Add a public process probe and an authenticated readiness probe.
- Document monitoring and update the schema and agent guidance.

## Capabilities

### New Capabilities
- `mcp-availability` covers operational diagnostics and probe contracts.

## Impact

The pgwire client and MCP service continue to use a fixed gateway identity.
No provider credentials, database rows, raw errors or new tools are exposed.
