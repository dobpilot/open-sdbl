## ADDED Requirements

### Requirement: Show value-free operator details in DB_PLAN
For unrestricted PostgreSQL DB_PLAN output the gateway SHALL show available optimizer costs, width, worker count, known join types and strategies, predicate roles and group keys. It SHALL associate scans with uniquely resolved logical stages and show only verified field names for expressions. Unmapped expressions SHALL use placeholders. Raw SQL, literals and provider expressions SHALL remain withheld.

#### Scenario: Filter and grouping with constants
- **WHEN** a native plan groups on an expression and filters a mapped column against a literal
- **THEN** the gateway shows the grouping placeholder, filter role and mapped field without disclosing the literal or raw expression
