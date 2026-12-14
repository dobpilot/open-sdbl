## MODIFIED Requirements

### Requirement: Normalize decimal IDs and reject unsupported profiles
Four-field IDs SHALL have leading zeros removed, with an all-zero ID
becoming `0`, without bounded-integer conversion of the original text.
Unsalted ID 0 SHALL use the two-field SHA-1 rules.
ID 0 with nonempty salt SHALL yield `UNSUPPORTED_PROFILE` / `NONCANONICAL_LEGACY_RECORD`;
IDs outside 0–3 SHALL yield `UNSUPPORTED_PROFILE` / `UNKNOWN_ALGORITHM_ID`.
Rejections SHALL precede digest decoding and leave profile unset.
Unknown algorithms SHALL NOT fall back to the record's first two fields.

#### Scenario: Leading zeros do not change a supported ID
- **WHEN** algorithm IDs `0001`, `0002`, `0003`, or an ID containing
  thousands of leading zeros before `3` are supplied within input limits
- **THEN** they select IDs 1, 2, and 3 without integer conversion overflow

#### Scenario: Unsalted four-field legacy record
- **WHEN** ID is `0` or `000` and the fourth field is empty
- **THEN** verification produces the same result as for the two-field value

#### Scenario: Four-field legacy record is noncanonical
- **WHEN** a four-field value has algorithm ID `0` or `000` and nonempty salt
- **THEN** the result is `UNSUPPORTED_PROFILE` /
  `NONCANONICAL_LEGACY_RECORD`, even if H1 would match SHA-1

#### Scenario: Unknown algorithm cannot reuse a valid H1
- **WHEN** algorithm ID is `4` or an arbitrarily long nonzero decimal ID
  within the stored-value limit
- **THEN** the result is `UNSUPPORTED_PROFILE` / `UNKNOWN_ALGORITHM_ID`,
  without integer conversion overflow or digest comparison
