# Spec Delta

## Purpose

Give a trusted report analyst bounded, read-only optimization evidence through Model Context Protocol without exposing result data.

## ADDED Requirements

### Requirement: Authenticate Streamable HTTP calls
The service SHALL expose Streamable HTTP at /mcp with an operator-provided bearer secret, host and origin checks, bounded requests and a fixed gateway identity. Tool callers MUST NOT control credentials, connection settings or maintenance. The service SHALL return structured results and safe diagnostics without raw provider errors.

#### Scenario: Invalid request
- **WHEN** a caller lacks a valid token or sends an untrusted browser origin
- **THEN** the gateway rejects the request before tool execution

#### Scenario: Discovery
- **WHEN** an authenticated AI-Factory client initializes and lists tools
- **THEN** it receives typed tool inputs for metadata, sizes, analysis and validation

### Requirement: Supply metadata and storage evidence
The service SHALL offer bounded object search, field details with physical mappings, ordered indexes, the current database footprint and on-demand table sizes, approximate rows and statistics dates. It SHALL preserve unavailable values as unknown.

#### Scenario: Discover a source
- **WHEN** the client searches for a report source and requests its description
- **THEN** the result identifies logical attributes, column types, reference targets when available and the ordered columns of each known index

#### Scenario: Compare storage
- **WHEN** the client requests several relations
- **THEN** the result separates table, index and total bytes, estimates and timestamp provenance and withholds global measurements for unresolved or separated storage

### Requirement: Explain SDBL without running it
The service SHALL compile SDBL with typed inputs, report columns, stages, filter estimates, evidence basis and index findings, and allow optional estimated provider plans. It SHALL use only existing statistics. Raw SQL, plan documents, parameter values and row samples SHALL stay out of responses.

#### Scenario: Report filtered by month and cost centre
- **WHEN** a caller supplies a parameterized report and requests a plan
- **THEN** stages identify their inputs and estimated cardinalities, including unknown estimates where evidence is missing, without executing the report or maintaining statistics

#### Scenario: Invalid report
- **WHEN** a name cannot be resolved
- **THEN** a structured compilation diagnostic identifies the input and position

### Requirement: Validate an optimization
The service SHALL compile both queries with the same inputs and compare ordered output labels and types. Execution SHALL require explicit server and caller opt-in, compatible supported flat projections and bounded reads. It SHALL report only the comparison outcome and counts, preserve duplicates, and distinguish observed equality from a universal guarantee.

#### Scenario: Static check
- **WHEN** the two shapes match and execution has not been requested
- **THEN** the result records the matching shape, estimated plans and untested row equality

#### Scenario: Execution disabled
- **WHEN** the caller requests a data comparison without operator permission
- **THEN** the request fails before report execution

#### Scenario: Different multiplicities
- **WHEN** both sides finish within limits and one repeats a row more often
- **THEN** comparison reports a mismatch without row data

#### Scenario: Incomplete read
- **WHEN** a limit, unsupported projection or provider failure prevents full comparison
- **THEN** the service cannot report equal rows and the request retains no database transaction

### Requirement: Support Swagger import
The application SHALL supply an OpenAPI schema for authenticated JSON HTTP actions sharing tool implementations and bounds with MCP. The schema SHALL contain no credentials.

#### Scenario: Operator connects an API agent
- **WHEN** an operator imports the schema from a file or GET /openapi.json and configures a bearer token
- **THEN** the agent can invoke the advertised POST operations with the same input fields as MCP and unauthorized calls fail

#### Scenario: Fetch the schema through an API prefix
- **WHEN** a client sends GET to /api/openapi.json, /api/swagger.json, /openapi.json or /swagger.json from an allowed host without an Origin header
- **THEN** the service SHALL return the same credential-free OpenAPI 3.1 JSON document without a bearer token or a gateway connection
- **AND** these discovery routes SHALL leave authentication on all tool operations unchanged
