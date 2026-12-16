## ADDED Requirements
### Requirement: Gateway access
The system SHALL require a pgwire identity for every tool and fail closed without a gateway.
#### Scenario: Gateway access
- **WHEN** the gateway is offline
- **THEN** tools return a safe failure without a direct provider fallback
