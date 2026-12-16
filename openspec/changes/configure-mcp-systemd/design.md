## Context
MCP connects exclusively through pgwire. The gateway already supports single and template services.
## Goals / Non-Goals
Keep environment-only startup and offline OpenAPI export. Avoid a second environment file parser.
## Decisions
Use a strict Serde TOML structure with flat keys. Environment overrides file values, then defaults apply. Secret file paths in TOML are relative to its directory. Accept secret values only via environment or separate files. Use the existing SDBL_MCP_* names. Let systemd load optional EnvironmentFile directives. Keep MCP instances in /etc/open-sdbl/mcp-instances to avoid collisions with gateway instances of the same name.
## Risks / Trade-offs
Instance names do not isolate credentials between services running as the same user. Document file permissions, unique listeners, restart behavior and how to separate users.
