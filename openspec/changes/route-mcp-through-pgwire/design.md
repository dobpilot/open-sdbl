## Context
The gateway owns authentication, metadata and engine sessions.
## Goals / Non-Goals
Keep HTTP and MCP tools stable. Exclude arbitrary SQL, row delivery and raw provider plans.
## Decisions
Use concrete Rust request types and bound pgwire service functions with bounded JSON responses. Authenticate per call with verified TLS or explicit loopback development mode. Use gateway visibility rules and suppress sensitive statistics. Only administrators see total database bytes. Allow comparison in a dedicated rolled back transaction when both operator and caller opt in.
## Risks / Trade-offs
An extra connection per tool trades latency for isolation. Missing statistics remain unknown. Update gateway before MCP and restore the previous pair for rollback.
