# mcp-analysis-inputs Specification

## Purpose

Let clients bind multi-value report filters and reuse the exact same query text across authorized analysis operations.

## Requirements

### Requirement: Bind typed membership lists
MCP, HTTP and the typed gateway contract SHALL accept a parameter value with type `list` and an `items` array of 1 to 100 compatible non-null scalar inputs for membership tests. Each item SHALL follow existing scalar validation and visibility rules. The service SHALL enforce the existing 128 parameter and body limits, and a maximum of 1024 list items across a request.

#### Scenario: Operation selection
- **WHEN** a caller supplies two visible references to the same enumeration for a membership filter
- **THEN** explain_query, analyze_partitioning and validate_optimization preserve both typed values across all plans without interpolating text or returning the values
- **AND** existing scalar bindings and both supported date encodings remain valid

#### Scenario: Invalid list
- **WHEN** a list is empty, nested, exceeds a limit, mixes incompatible types or reference targets, or contains an invalid scalar
- **THEN** the request fails with a safe parameter diagnostic before provider planning
- **AND** a valid list used in a scalar expression fails compilation without report execution

### Requirement: Reuse exact SDBL through a bounded reference
Authenticated `prepare_query` SHALL accept inline query text within the inspection limit and issue an opaque, immutable `query_id` for that text only. Existing query, original and candidate strings SHALL also accept the exact issued reference in inspection, explanation, partition analysis and validation. Clients SHALL supply parameter values and execution choices independently on each use.

#### Scenario: One version across tools
- **WHEN** a client prepares a long Unicode batch, explains it, partitions it and validates a rewrite using the reference
- **THEN** every use resolves identical text, and a later preparation of changed text leaves the first version intact
- **AND** inspection and planning never grant consent for row comparison

#### Scenario: Reference lifecycle
- **WHEN** a reference expires after 15 minutes, is evicted, belongs to another authenticated scope or instance, or predates restart
- **THEN** the service returns the same `query_unavailable` failure as for an unknown reference without disclosing text or owner
- **AND** no query runs and the service never treats an unavailable reference as inline SDBL

#### Scenario: Authorization changes
- **WHEN** a previously authorized source becomes hidden before a plan request
- **THEN** the gateway enforces current access on the resolved text and reveals no cached plan or source evidence

### Requirement: Preserve portable discovery
All new operations and input variants SHALL have matching MCP and OpenAPI contracts, authenticated POST routes, bounded responses and safe diagnostics. Existing top-level argument types, required fields and defaults SHALL remain compatible.

#### Scenario: Import both interfaces
- **WHEN** an importer compares tools/list, the published schema and the checked-in export
- **THEN** names, required arguments, supported value shapes, bounds and reference conventions agree across interfaces
- **AND** existing inline calls succeed without preparing a query
