## ADDED Requirements

### Requirement: Inspect generated SQL for a single estimated batch
The local console SHALL support `\explain --db-plan --sql` for one batch, printing escaped generated SQL for every planned statement even when native estimates are unavailable. SQL display SHALL be opt-in. The console SHALL include PostgreSQL physical details and group expressions in native plans.

#### Scenario: Opt-in statement text
- **WHEN** the user explains a generated read with --db-plan --sql
- **THEN** the console prints its SQL and estimated plan without running the read
