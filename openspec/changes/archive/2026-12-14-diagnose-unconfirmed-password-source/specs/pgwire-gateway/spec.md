## ADDED Requirements

### Requirement: Explain unconfirmed UserData in ordinary authentication diagnostics
When server authentication diagnostics are enabled and UserData verification reports SOURCE_PROFILE_UNCONFIRMED, the gateway SHALL append a fixed decoding reason to that code. It SHALL preserve the uniform client error and SHALL omit all credential material from this diagnostic.

#### Scenario: Unsupported optional block
- **WHEN** a login encounters an unsupported optional block with ordinary diagnostics enabled
- **THEN** the server identifies the unsupported block and the client receives only the usual 28P01

#### Scenario: Three-string SHA-1 user
- **WHEN** an enabled user has the measured three-string unsalted ID 0 record
- **THEN** a matching primary password permits startup and other passwords receive 28P01
