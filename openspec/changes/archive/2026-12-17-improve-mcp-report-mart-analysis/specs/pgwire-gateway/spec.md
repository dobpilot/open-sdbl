## ADDED Requirements

### Requirement: Analyze one final report with temporary dependencies
Structured EXPLAIN and query validation SHALL accept an authorized, compilable sequence of temporary placements followed by one final result-producing SELECT, including a grouped union. They SHALL preserve statement dependencies, distinguish intermediate roots from the report root, and derive output columns and cardinality from the final result. Existing single SELECT and text EXPLAIN behavior SHALL remain compatible.

#### Scenario: Four placements and one result
- **WHEN** a caller explains a bound batch with four placements and a final grouped union
- **THEN** the response identifies the four producers, their consumers and the final result root with its own output columns and estimates
- **AND** unavailable native estimates remain unknown without losing logical evidence or executing the report

#### Scenario: Ambiguous output
- **WHEN** a batch produces multiple independent result sets or ends with placement alone
- **THEN** structured analysis rejects it with single_report_required before provider planning

#### Scenario: Missing bindings
- **WHEN** a required parameter in a placement has no value in the applicable binding scope
- **THEN** a safe compilation diagnostic identifies the input and position before provider planning

### Requirement: Isolate and authorize the whole report
Structured batch analysis SHALL check all statements under the current identity and existing resource limits. It SHALL leave session temporary definitions untouched on success, error or cancellation. It SHALL preserve restricted evidence, hide generated SQL and parameter values and require existing comparison permissions and bounds for any row execution.

#### Scenario: Hidden input in an early statement
- **WHEN** an intermediate source is denied or row restricted
- **THEN** the gateway rejects denied access and withholds scoped estimates and physical details for restricted reports even if the final SELECT uses only temporary names

#### Scenario: Compare two versions
- **WHEN** the original and candidate each create identically named temporary results
- **THEN** validation isolates their definitions and compares only final schemas and estimates by default
- **AND** row comparison requires explicit opt-in and operator permission, rejects unsupported or restricted cases and never returns business rows
