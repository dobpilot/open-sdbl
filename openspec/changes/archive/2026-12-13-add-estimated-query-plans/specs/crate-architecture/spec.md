## ADDED Requirements

### Requirement: Isolate estimated plan analysis in a reusable crate

The workspace SHALL expose `open-sdbl-plan` as a library for deterministic
analysis of compiler-resolved stages with caller-supplied statistics, catalog
facts and metadata, plus optional refinement from provider plans.
Database I/O SHALL stay in `open-sdbl-db` and terminal
interaction in `open-sdbl-cli`.
Shared formatting functions in `open-sdbl-plan::labels` SHALL remain independent of terminal and wire I/O.

#### Scenario: Offline caller
- **WHEN** a Rust application supplies resolved stage information, metadata
  and captured statistics and index facts to `open-sdbl-plan`
- **THEN** it can inspect the graph and advice without connecting to a
  database, initializing an async runtime or depending on the CLI

#### Scenario: Core-only caller
- **WHEN** an application depends only on `open-sdbl`
- **THEN** its production dependency tree remains empty

### Requirement: Separate explain maintenance from ordinary reads

The database crate SHALL provide a dedicated statistics collection path.
Ordinary catalog reads, query execution and metadata acquisition SHALL
retain their existing transaction safeguards. No plan analysis in the
core or offline library SHALL initiate I/O.

#### Scenario: Provider-specific collection
- **WHEN** explain requires statistics on resolved physical columns
- **THEN** use quoted catalog identifiers and the current connection
  outside explicit transactions and SHOWPLAN. PostgreSQL uses ANALYZE
  and missing multicolumn ndistinct objects. SQL Server uses targeted
  CREATE STATISTICS or UPDATE STATISTICS. Do not create indexes or
  modify application rows.

### Requirement: Observe explain requests in the test harness

The database crate SHALL expose a test-only request observer through a
non-default feature for CLI development builds. A scoped observer SHALL
distinguish estimated plan requests from ordinary reads on the current
task. The observer SHALL NOT write SQL, plans or credentials to disk.

#### Scenario: An isolated observation
- **WHEN** a CLI test captures an explain command on a live session
- **THEN** it can reject an ordinary read of any compiled statement
  and check the ordered list of native requests before reference execution.
  Release binaries built without the feature contain no observer.
