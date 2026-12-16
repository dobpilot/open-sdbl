# Design

## Context

The compiler emits typed SELECT statements and a stage graph. The database library already reads statistics and estimated plans. CLI explain can also maintain statistics, which is outside the MCP contract.

## Goals / Non-Goals

Provide one trusted operator context per process and machine-readable evidence for report rewrites. The model performs the rewrite. No per-user 1C authentication, SQL passthrough, persistent model history or optimizer maintenance.

## Decisions

Use a separate unpublished binary with the official rmcp Rust SDK for protocol negotiation, tool routing, schemas and Streamable HTTP. Axum handles routing and authentication, Tokio handles networking and bounded tasks. Serde and serde_json provide typed request decoding and structured responses. Use the SDK schema re-export and constant-time secret comparison via subtle. Keep the SDK compiler floor local to this package.
Expose POST /api/{tool} adapters from the same tool definitions. Publish a credential-free OpenAPI 3.1 document for discovery and support a local token file for operator provisioning.

The follow-up change route-mcp-through-pgwire places compilation, statistics and validation in the gateway. MCP uses a single gateway identity. The gateway owns the published metadata snapshot and provider sessions. Reuse open-sdbl for compilation, open-sdbl-plan for logical estimates and native plan decoding, and open-sdbl-db for connection policy, catalog reads and streaming. Select the backend with the existing enum. Limit simultaneous requests, request size, output size and duration. Authenticate before reading a body. Use a private listener behind a TLS proxy for network deployment.

Both reports share parameter bindings. Compare typed cells in memory under explicit row and byte caps, preserving multiplicity. Reject unsupported projection shapes. End the shared transaction or discard the connection on every exit. SQL Server requires a read-only login. Expose only counts and status.

## Risks / Trade-offs

The service is privileged metadata tooling. Use an isolated read-only reporting account and one process per trust boundary. Estimates can be stale. Read-committed statements can observe concurrent changes. Comparison is evidence for one observation at driver precision, not a proof for all inputs. Reload gateway metadata to refresh the schema.
