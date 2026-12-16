## ADDED Requirements
### Requirement: Gateway client boundary
The system SHALL provide a concrete typed client independent of engine adapters.
#### Scenario: Gateway client boundary
- **WHEN** the MCP binary is built
- **THEN** its dependency tree excludes database and plan crates
