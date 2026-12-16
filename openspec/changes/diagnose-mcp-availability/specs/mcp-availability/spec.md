## Purpose

Help operators and report agents locate an outage without exposing credentials,
provider diagnostics, user identities or business data.

## ADDED Requirements

### Requirement: Classify operational failures
Both transports SHALL preserve safe pgwire diagnostics. A database connection
failure reported by pgwire (08006) maps to database_unavailable, a failed
pgwire login to authentication_failed, connection admission refusal (53300)
to connection_pool_exhausted, and a query deadline to query_timeout. An
unreachable gateway SHALL yield gateway_unavailable. No automatic retries
or direct provider fallback are allowed.

#### Scenario: Database offline
- **WHEN** the gateway rejects startup with 08006 and verbose detail
- **THEN** a tool reports database_unavailable without the detail, user or connection string

#### Scenario: Status codes
- **WHEN** the dependency fails, a deadline expires, or a request has a domain error
- **THEN** the HTTP action returns 503, 504 or 422 respectively with a JSON error code and native MCP reports a structured tool error

#### Scenario: Distinct authorization layers
- **WHEN** a caller lacks a valid bearer or the gateway refuses access to a report
- **THEN** the HTTP bearer failure stays 401 and the report permission failure stays report_access_denied

### Requirement: Monitor process and dependency readiness separately
The server SHALL expose GET /health and GET /ready with existing host and
origin checks. Health SHALL require no token or database connection. Readiness
SHALL require a valid bearer and a fresh authenticated pgwire session with a
bounded catalog check. Probes SHALL be excluded from tool discovery and return
no business data. Readiness SHALL allow at most one probe at a time and fail
within five seconds without waiting for free tool slots.

#### Scenario: Probe during outage
- **WHEN** pgwire is offline
- **THEN** health returns 200 with status ok and authenticated readiness returns 503 with status not_ready and a safe cause

#### Scenario: Recovery
- **WHEN** a fresh pgwire login and catalog check succeed after an outage
- **THEN** readiness returns 200 with status ready without restarting MCP

#### Scenario: Public probe boundaries
- **WHEN** readiness is requested without a valid token or either probe receives an invalid Host or Origin
- **THEN** the server rejects the request before opening a gateway connection
