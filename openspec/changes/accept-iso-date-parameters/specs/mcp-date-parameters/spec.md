## ADDED Requirements

### Requirement: Accept local ISO dates in typed inputs
The service SHALL accept a date tagged with type date and either existing
numeric components or a value string in YYYY-MM-DD or YYYY-MM-DDTHH:MM:SS
form in explain_query, validate_optimization and analyze_partitioning.
It SHALL send numeric components to pgwire without time zone conversion.

#### Scenario: An agent sends a calendar day and a timestamp
- **WHEN** date values are 2026-11-01 and 2026-11-02T00:00:00
- **THEN** the gateway receives the two corresponding midnights in November

#### Scenario: Mixed sample representations
- **WHEN** partition key samples contain a component date and an ISO date
- **THEN** both samples have the same date type and retain their clock values

#### Scenario: Reject ambiguous or invalid input
- **WHEN** an ISO date contains an invalid day, year outside 0001 through 9999, invalid clock time, offset, zone, fractional second or extra components
- **THEN** the service rejects the request before contacting the gateway

### Requirement: Advertise both date formats
OpenAPI and native MCP discovery SHALL expose matching strict input alternatives
for local ISO and component dates without changing the partition window contract.

#### Scenario: Import tool schemas
- **WHEN** a client reads the schemas of the three query tools
- **THEN** typed parameters and key samples allow either date representation
- **AND** start_date and end_exclusive remain calendar date strings
