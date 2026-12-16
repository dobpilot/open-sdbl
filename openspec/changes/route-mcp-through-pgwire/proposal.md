## Why
A second backend identity in MCP bypasses gateway policy and duplicates database configuration.
## What Changes
- **BREAKING** Replace MCP provider credentials with a required pgwire login for all nine tools.
- Add structured gateway metadata, database size, query plans and comparison with explicit consent.
## Capabilities
### New Capabilities
### Modified Capabilities
- `sdbl-mcp`: use only pgwire.
- `pgwire-catalog`: expose authorized analysis data.
- `pgwire-gateway`: plan and validate queries.
- `crate-architecture`: separate the client.
## Impact
Deploy gateway first. This change supersedes the direct backend configuration and execution decisions in add-sdbl-mcp and the optional gateway in add-mcp-report-sources.
