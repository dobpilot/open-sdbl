## ADDED Requirements
### Requirement: Structured query analysis
The system SHALL authorize EXPLAIN (FORMAT JSON, DB_PLAN) and query validation, withholding scoped estimates and never returning result rows.
#### Scenario: Structured query analysis
- **WHEN** onec_compare_queries requests execution without operator consent
- **THEN** the gateway refuses to execute either query
