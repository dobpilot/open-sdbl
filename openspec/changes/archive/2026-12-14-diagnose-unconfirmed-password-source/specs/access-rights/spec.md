## ADDED Requirements

### Requirement: Explain unavailable user password records
UserData SHALL expose a fixed diagnostic code for unavailable stored values, distinguishing absent or empty slots, legacy layout, extended header, bindings, optional block and suffix failures. Codes SHALL contain no record values. Verification SHALL retain its existing precedence and outcomes.

#### Scenario: Empty slots
- **WHEN** both password slots are empty
- **THEN** the diagnostic identifies empty slots and verification still reports an unconfirmed source

#### Scenario: Known layout
- **WHEN** the stored value was extracted
- **THEN** no decoding failure code is available

### Requirement: Decode the three-string SHA-1 user record
After validated separator bindings the decoder SHALL accept three optional strings followed by the six-field suffix only for literal algorithm 0 and empty salt. It SHALL preserve separation bindings and use the original primary and secondary slots. Optional strings SHALL never authenticate.

#### Scenario: Forty-field SHA-1 record
- **WHEN** a record has no separator bindings, three optional strings and the valid unsalted ID 0 suffix
- **THEN** the decoder reports known empty bindings and verifies the primary SHA-1 digest

#### Scenario: Unsupported three-string layout
- **WHEN** a three-string record has another algorithm, nonempty salt, invalid flags or inconsistent field types or counts
- **THEN** verification fails closed and bindings remain unknown
