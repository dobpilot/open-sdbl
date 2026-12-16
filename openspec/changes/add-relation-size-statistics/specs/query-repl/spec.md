# Spec Delta

## ADDED Requirements

### Requirement: Inspect relation sizes in the console
At an empty prompt `\dt+` SHALL use the existing `\dt` rows, ordering, six columns and object count, appending `Size`, `Indexes`, `Total`, `Est. rows` and `Stats updated`. Both providers SHALL use PostgreSQL 13 pretty sizes, whole estimated rows and ISO 8601 times (UTC for PostgreSQL, server local for SQL Server). Each invocation SHALL request current measurements for eligible tables. Plain `\dt` SHALL remain metadata-only.

#### Scenario: An indexed table
- **WHEN** a table has 16384 table bytes, 8192 index bytes and an estimate of 75 rows
- **THEN** its additional columns start with `16 kB`, `8192 bytes`, `24 kB` and `75`

#### Scenario: Repeated inspection
- **WHEN** the operator runs `\dt+` twice after a size change between commands
- **THEN** the second command uses fresh catalog measurements against the same resolved inventory without requiring `\refresh` or clearing temporary tables

#### Scenario: Discover the command
- **WHEN** the operator requests completion for `\dt` or reads `\help`
- **THEN** completion offers `\dt+` and help describes the size columns, estimated rows, statistics time and read-only behavior

### Requirement: Preserve the listing when measurements are unavailable
The console SHALL show `—` for each unknown or withheld value and distinguish measured zero. It SHALL withhold global metrics for ambiguous storage, multiple storage branches, data separation, active row restrictions or unproven full-row access under `\as`. Recoverable acquisition failures SHALL produce one escaped warning and preserve the session and listing.

#### Scenario: Unmeasured and empty tables
- **WHEN** one row lacks live storage and another table has measured zero bytes and no statistics date
- **THEN** the first shows five missing values and the second shows `0 bytes` for Size and `—` for Stats updated

#### Scenario: Restricted console
- **WHEN** `\as` selects a user whose access to a table is denied or row-restricted, or a manual `\restrict` applies
- **THEN** that table retains only its ordinary `\dt` information and all five new values are withheld

#### Scenario: A recoverable provider failure
- **WHEN** a provider refuses a measurement query and the session remains usable
- **THEN** the console reports the limitation once, keeps independently obtained facts and accepts the next command without trying maintenance or elevated credentials
