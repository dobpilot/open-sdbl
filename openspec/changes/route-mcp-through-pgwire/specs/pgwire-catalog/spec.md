## ADDED Requirements
### Requirement: Analysis catalog
The system SHALL provide visible fields, indexes, dependencies and relation measurements and administrator database size with engine specific accounting.
#### Scenario: Analysis catalog
- **WHEN** a nonadministrator asks for pg_database_size(current_database())
- **THEN** no global byte count is disclosed

#### Scenario: An agent needs current measurements
- **WHEN** an agent requests database or relation sizes through an analysis function
- **THEN** the gateway reads current measurements for authorized storage only and preserves unknowns, while ordinary pg_catalog functions use the published snapshot
