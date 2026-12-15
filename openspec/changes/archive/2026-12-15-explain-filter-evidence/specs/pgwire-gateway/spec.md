## ADDED Requirements
### Requirement: Redacted logical filter evidence
For unrestricted EXPLAIN the gateway SHALL show filter conditions with available field paths and evidence status without literal values, session values or raw SQL in the diagnostic lines. Scoped plans SHALL omit those lines.

#### Scenario: Unrestricted filter
- **WHEN** a client explains a comparison on a reference path
- **THEN** the filter shows its path and estimation status without the compared value
