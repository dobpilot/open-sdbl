## ADDED Requirements

### Requirement: Inspect registered external processors
The gateway SHALL support the measured EPF profile through the existing registered external inspection functions with the same authorization, storage and resource limits as ERF.

#### Scenario: Authorized processor
- **WHEN** the authorized storage value contains a supported EPF
- **THEN** discovery and source reads work for that processing file including its object module
