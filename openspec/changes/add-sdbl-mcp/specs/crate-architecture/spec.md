# Spec Delta

## MODIFIED Requirements

### Requirement: Separate the reusable library from CLI applications
The repository SHALL expose `open-sdbl` as a library-only Cargo package,
SHALL expose the database layer as a second library-only Cargo package
`open-sdbl-db`, and SHALL place the `open-sdbl` executable in a separate
`open-sdbl-cli` workspace package. Database I/O SHALL stay in `open-sdbl-db`. CLI policy stays in the CLI package. Application crates MAY own their own transport and process I/O. The core library SHALL remain free of I/O and production dependencies.

#### Scenario: Core-only dependency
- **WHEN** another Rust package depends on `open-sdbl`
- **THEN** it receives query-generation and decoding APIs without a binary
  target, async runtime, PostgreSQL client, or TDS client dependency

#### Scenario: Database-layer dependency
- **WHEN** another Rust package depends on `open-sdbl-db`
- **THEN** it can connect to a base, read its metadata, read the rights of
  roles and derive the restrictions of a user without depending on the CLI
  package and without the CLI writing anything to a terminal

#### Scenario: CLI build
- **WHEN** a user builds package `open-sdbl-cli`
- **THEN** Cargo produces an executable named `open-sdbl` containing the `lex`,
  `metadata postgres`, `metadata mssql`, `console postgres`, and `console
  mssql` commands

#### Scenario: Build the MCP service separately
- **WHEN** an operator builds package `open-sdbl-mcp`
- **THEN** Cargo builds an independent application with the workspace version, leaving the default CLI build unchanged

## ADDED Requirements

### Requirement: Measure the connected database
The database session SHALL return a nonnegative byte count with an explicit provider-specific basis for the current database, independently of relation visibility.

#### Scenario: Different accounting
- **WHEN** an operator requests the database footprint
- **THEN** PostgreSQL reports pg_database_size for the current database and SQL Server reports allocated data and log file bytes separately and in total, without scanning application rows
