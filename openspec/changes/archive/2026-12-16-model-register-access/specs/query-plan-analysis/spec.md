## ADDED Requirements
### Requirement: Compare modeled access alternatives
The planner SHALL display a separate cost ranking using PostgreSQL page, cache, correlation and CPU evidence when available. It SHALL distinguish independent scans with hash joins from parameterized index probes with nested loops, account for repeated probes and consider sequential access. It SHALL retain row estimates without claiming a native plan choice when costs are missing.

#### Scenario: Correlated date scan
- **WHEN** a correlated period scan has lower modeled cost than multiple article probes
- **THEN** rank it first among these alternatives even when it matches more rows

### Requirement: Carry register filter and calendar evidence
The planner SHALL estimate equality to a typed metadata reference using only the two compared members, prefer joint diversity for lookup keys and identify assumptions. It SHALL bound direct monthly grouping by a conjunctive date interval and propagate available counts into HAVING without exposing bound values.

#### Scenario: One month with a scenario lookup
- **WHEN** a register is filtered by a single month and a typed reference with sufficient statistics
- **THEN** use a single monthly bucket and estimate surviving article groups and HAVING

#### Scenario: Unproven range
- **WHEN** a date interval appears only inside a disjunction
- **THEN** do not infer a single month from that interval
