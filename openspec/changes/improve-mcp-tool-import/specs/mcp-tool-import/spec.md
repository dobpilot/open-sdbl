## ADDED Requirements

### Requirement: Publish portable top-level tool arguments
The service SHALL expose the same operations with identical argument
properties and required fields in MCP tools/list and OpenAPI. Each top-level
argument SHALL declare a single type. The service SHALL retain its existing
request defaults, bounds, and nullable response semantics.

#### Scenario: Import tools with optional pagination
- **WHEN** a client reads the input schemas of list_objects, describe_object, report_resources, report_source and report_datasets
- **THEN** limit is an optional integer with minimum 1 and the existing per-tool maximum
- **AND** path, where supported, is an optional string

#### Scenario: Continue using existing clients
- **WHEN** an existing client omits limit or path or sends an explicit null for a supported optional field
- **THEN** the service applies the same default as before for that field
