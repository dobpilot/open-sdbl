## MODIFIED Requirements

### Requirement: Authenticate the client as an information-base user
The startup `user` SHALL name the information-base user. The gateway
SHALL permit login only for a primary `MATCH` against that user's
`StoredPasswordValue` read from the `v8users` record and enabled standard
authentication, using the `access-rights` contract with secondary mode
`NONE`. Synthetic sources SHALL NOT authenticate production clients.
Supported algorithms SHALL be legacy SHA-1 (two fields or normalized ID 0 with empty salt) and four-field IDs 1–3.

#### Scenario: Correct password over TLS
- **WHEN** `Петрова (бухгалтер)` has standard authentication enabled and a
  supported `StoredPasswordValue` in her `v8users` record, and connects
  over TLS with a password matching H1
- **THEN** the gateway sends `AuthenticationOk`, the startup
  `ParameterStatus` messages, `BackendKeyData` and `ReadyForQuery`

#### Scenario: Extended supported password profiles
- **WHEN** a user with standard authentication enabled and a supported
  record supplies a password matching H1 under unsalted ID 0 or ID 1, 2, or 3
- **THEN** each profile permits the same successful startup as legacy SHA-1

#### Scenario: Wrong password is refused
- **WHEN** that user connects with any other password
- **THEN** the gateway refuses with `28P01`

#### Scenario: User without a stored password fails closed
- **WHEN** a user whose record carries no stored password at the measured
  position connects with any password
- **THEN** the gateway refuses with `28P01`

### Requirement: Hide verification failures behind one authentication error
Unknown users, disabled standard authentication, and all non-`MATCH`
verification outcomes SHALL receive identical SQLSTATE `28P01` and
message. This SHALL include mismatches, absent passwords, unknown
sources, unsupported profiles, malformed records, and input failures.
The gateway SHALL NOT send internal verification reasons, stored values,
or hashes to the client, and SHALL NOT send `AuthenticationOk` on failure.

#### Scenario: Wrong password and unknown user look the same
- **WHEN** one client sends a wrong password for an existing user and
  another a password for a user that does not exist
- **THEN** both receive `28P01` with the same message

#### Scenario: Unsupported profile and unknown source fail closed
- **WHEN** one user's value has four-field algorithm ID 0 with nonempty salt or an unknown ID
  and another user's
  `StoredPasswordValue` source mapping is unconfirmed
- **THEN** both connections receive the same `28P01` message as a wrong
  password, without `AuthenticationOk` or internal verification details

#### Scenario: Uppercase digest grants no authentication
- **WHEN** a candidate matches H2 but not H1 of any confirmed supported value
- **THEN** the gateway refuses with `28P01`

#### Scenario: Absent password is not an empty-password login
- **WHEN** a client sends an empty password but the user's confirmed
  state is explicitly `password_is_set = false` or the stored value is empty
- **THEN** the gateway refuses with `28P01`

#### Scenario: Synthetic source cannot authenticate a production client
- **WHEN** the verifier reports `MATCH` for a value marked
  `synthetic-public-stored-value-legacy` or
  `synthetic-public-stored-value-8.3.27` in a production gateway
- **THEN** the gateway refuses with `28P01`
