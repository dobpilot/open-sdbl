## ADDED Requirements

### Requirement: Inspect reports through a fixed gateway
The service SHALL expose matching authenticated MCP and OpenAPI actions for report resource discovery, reading text and extracting query datasets. Only the operator-configured gateway identity MAY read source. It MUST NOT fall back to the provider login, expose arbitrary object data or execute BSL or dataset queries.

#### Scenario: Resolve a report variant
- **WHEN** a caller supplies a report variant navigation link
- **THEN** the gateway resolves its report reference and only the selected registered file or metadata report is inspected

#### Scenario: Read a processor
- **WHEN** a caller supplies a supported registered processing link or configuration processor name
- **THEN** the declared object and form modules and templates can be discovered and readable text can be retrieved by selected path

#### Scenario: Missing authorization
- **WHEN** the gateway is unconfigured or access is denied or a row is hidden
- **THEN** no source, arbitrary row attributes or raw backend diagnostics are returned

### Requirement: Provide bounded evidence for designing a data mart
The server SHALL expose Unicode text windows and query dataset names and SDBL in declared order. Source reads SHALL be confined to the resolved root. It SHALL document mapping requested fields and estimating monthly batches.

#### Scenario: Identify a query
- **WHEN** the main configuration schema is assigned or a registered template is selected
- **THEN** the client can retrieve its query datasets and continue reading long queries without splitting Unicode characters

#### Scenario: Select another object's resource
- **WHEN** a client requests a path outside the selected object
- **THEN** the service rejects the request before reading the other source
