## ADDED Requirements
### Requirement: Configure MCP from TOML
The MCP application SHALL accept --config PATH, preserve environment-only startup and prefer explicit SDBL_MCP_* overrides to file fields and defaults. It SHALL reject malformed files, unknown fields and inline secrets without printing their contents. Offline --check-config SHALL validate settings and read credentials without opening sockets.
#### Scenario: Configured deployment
- **WHEN** a TOML file defines gateway settings and systemd supplies credential paths and an HTTP listener
- **THEN** the process uses the selected settings, existing TLS restrictions and bearer authentication
#### Scenario: Invalid configuration
- **WHEN** a requested file is missing or contains an inline password
- **THEN** the process fails before listening without echoing any secret
### Requirement: Run independent MCP instances under systemd
The project SHALL ship open-sdbl-mcp.service and open-sdbl-mcp@.service using dedicated service credentials, a required TOML and optional matching environment file for each service. MCP SHALL handle SIGTERM for graceful shutdown.
#### Scenario: Named instances
- **WHEN** operators run sales and finance
- **THEN** each service loads its own TOML and optional env file independent of the other service and identically named pgwire instances
