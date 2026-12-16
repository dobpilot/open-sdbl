## Context

The gateway authenticates the 1C user and opens a provider session before
startup succeeds. The existing typed client discards startup SQLSTATEs.
Tools and probes must continue using the same fixed account.

## Goals / Non-Goals

Preserve the available evidence and distinguish process health from service
readiness. Do not query business rows, create a pool or diagnose a backend
failure beyond what the gateway reports.

## Decisions

Use the typed client error enum and an allowlist of SQLSTATEs. Keep identical
error identifiers on HTTP and native MCP, retain bearer and Host checks and
expose appropriate HTTP status codes. Keep 42501 distinct from login failure.
Use a fresh session and list_objects with limit one to verify the gateway API
without requesting database sizes. Drop the result, limit probe concurrency and
disable caching. Keep monitoring outside the ten imported actions. Reuse
Axum and Tokio. The core library remains unchanged with no new dependencies.

## Risks / Trade-offs

A dropped startup without a server response cannot establish database failure.
The name connection_pool_exhausted denotes an explicit connection limit.
Capacity of MCP itself is reported separately. Readiness may time out on
slow startup. Advise operators to probe at a reasonable interval and clients
to stop dependent calls on infrastructure failure. HTTP clients expecting
422 for every failure must accept 503 and 504.
