## ADDED Requirements

### Requirement: Preserve PostgreSQL operator details
The physical operator SHALL retain optional nonnegative startup and total costs, plan width, planned worker count, join type, aggregation strategy and ordered group keys for PostgreSQL. Absent evidence SHALL stay absent. Costs SHALL be labelled separately from row counts.

#### Scenario: Aggregate above a join
- **WHEN** a PostgreSQL aggregate with two group keys contains a left hash join with costs
- **THEN** the keys and strategy belong to the aggregate and the join type and costs belong to the join
