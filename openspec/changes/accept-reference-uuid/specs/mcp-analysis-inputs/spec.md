## ADDED Requirements

### Requirement: Accept canonical 1C reference UUIDs
The three analysis tools and typed gateway SHALL accept a reference object name with exactly one of canonical hyphenated `uuid` or 32 physical RRRef hex digits in `hex`. Discovery SHALL describe both formats with constraints and examples. The service SHALL preserve existing reference visibility and standalone UUID semantics.

#### Scenario: Equivalent input across tools
- **WHEN** explain_query, validate_optimization or analyze_partitioning receives UUID 00112233-4455-6677-8899-aabbccddeeff
- **THEN** the gateway receives physical hex 8899aabbccddeeff6677445500112233 for that reference
- **AND** same-target lists and partition key samples can combine both encodings

#### Scenario: Ambiguous binding
- **WHEN** a caller supplies both fields or omits both
- **THEN** input validation rejects the request before planning

### Requirement: Diagnose invalid reference formats
Malformed reference strings SHALL fail before planning with invalid_parameter, reason invalid_reference_format, guidance and the parameter name when it is a bounded identifier. Responses SHALL omit reference values and object names.

#### Scenario: Wrong field
- **WHEN** an HTTP client puts a hyphenated UUID in hex or a compact string in uuid
- **THEN** the client receives HTTP 422 with the format diagnostic, including for list entries and key samples
- **AND** native MCP returns the same structured diagnostic
