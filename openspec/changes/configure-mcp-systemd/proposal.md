## Why
Operators need the same TOML and named systemd deployment workflow for MCP as for pgwire, including independent credentials.
## What Changes
- Add --config PATH and offline --check-config with existing environment variable support.
- Supply single and template systemd units with optional environment files, deployment examples and graceful termination.
## Capabilities
### Modified Capabilities
- sdbl-mcp
## Impact
Only the MCP binary, examples and documentation change. The gateway and HTTP contract remain unchanged.
