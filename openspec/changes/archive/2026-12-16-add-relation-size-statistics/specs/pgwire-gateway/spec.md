# Spec Delta

## MODIFIED Requirements

### Requirement: Never forward client text to the database
The gateway SHALL send to the database only the SELECT statements the
compiler generates and the fixed metadata, rights and relation measurement acquisition
statements, subject to the existing EXPLAIN rules. It SHALL NOT forward client text in any mode.

#### Scenario: SQL text is not passed through
- **WHEN** a client sends `SELECT * FROM _Reference42`
- **THEN** the gateway answers an `ErrorResponse` with the SDBL diagnostic
  and sends nothing to the database

#### Scenario: Catalog SQL never reaches the database
- **WHEN** a client sends any query the virtual catalog evaluates
- **THEN** the database receives no statement for it

#### Scenario: Measurement acquisition is independent of client input
- **WHEN** a gateway acquires relation measurements
- **THEN** it uses only predefined read-only catalog statements with targets from resolved metadata, and no client expression, name, OID or pattern is forwarded

## ADDED Requirements

### Requirement: Publish relation measurements with the gateway state
Gateway startup and metadata refresh SHALL attempt bounded read-only measurement acquisition once per new state. Measurements SHALL be associated with that state's metadata and published together. Client connections and catalog queries SHALL issue no measurement reads. A state built from supplied parts without measurements SHALL remain usable.

#### Scenario: Refresh changes a size
- **WHEN** a measured table grows after startup and a successful SIGHUP refresh publishes new measurements
- **THEN** an operation retaining the previous state keeps the previous size and subsequent statements use the replacement size for the corresponding logical relation

#### Scenario: Optional acquisition fails
- **WHEN** measurement access is refused or times out while the required metadata and rights are acquired successfully
- **THEN** service remains available, unavailable values are unknown, and the new state never substitutes values from an earlier revision

#### Scenario: Offline state
- **WHEN** an embedded caller supplies metadata and rights alone
- **THEN** clients can list relations with unknown measurements and no attempt to open a measurement session

#### Scenario: Required refresh fails
- **WHEN** acquisition of required metadata fails
- **THEN** the gateway keeps serving the previous complete state including its measurements
