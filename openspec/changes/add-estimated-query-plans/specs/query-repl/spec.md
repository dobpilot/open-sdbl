## ADDED Requirements

### Requirement: Explain the next SDBL batch

Both providers' consoles SHALL accept `\explain [--db-plan]` at an empty
prompt to plan the next complete SDBL batch once, using the active execution
context. Both forms SHALL show the 1C stage graph without executing the
compiled queries or modifying the console's temporary definitions. Only
`--db-plan` SHALL request the native estimated plan. Help and completion
SHALL expose the command and its optional flag.

#### Scenario: Explain and return to normal input
- **WHEN** the user enters `\explain`, a multiline SDBL query with a bound
  parameter, then a second query
- **THEN** the first yields the logical graph using that parameter, access
  restrictions, catalog and available statistics, issues zero EXPLAIN or
  SHOWPLAN requests, and the second query executes normally

#### Scenario: Explain a batch with temporary tables or nested sections
- **WHEN** the explained batch references or changes temporary definitions
  or produces separate nested-section queries
- **THEN** compilation uses an isolated copy of the active definitions,
  reports each generated statement under its own label or reports that
  there is no SQL to plan, and identifies any runtime-only presentation work

#### Scenario: Provider refinement for one batch
- **WHEN** the user enters `\explain --db-plan` and supplies a query, then
  uses plain `\explain` for another query
- **THEN** only the first graph is enriched from PostgreSQL EXPLAIN JSON or
  SQL Server Showplan XML, using the active connection and session limits

#### Scenario: Provider refinement unavailable
- **WHEN** SQL Server denies SHOWPLAN or the provider cannot supply a usable
  plan for a compiled statement
- **THEN** the console prints the logical graph and identifies the unavailable
  refinement and reason

#### Scenario: Unknown option
- **WHEN** a user enters `\explain --unknown`
- **THEN** the console prints the supported syntax and leaves explain mode off

#### Scenario: Error or interruption
- **WHEN** compilation fails, plan permission is denied, input is discarded
  or an in-flight plan request fails or is cancelled
- **THEN** the one-shot mode is cleared, the console reports the outcome and
  accepts further SQL only on a usable session with normal execution restored

#### Scenario: Piped input and plain terminals
- **WHEN** the command is used with piped input or color is disabled
- **THEN** operator edges, estimates, coverage, multi-field filters and
  suggestions remain distinguishable by text, and provider data is escaped
  according to the existing terminal output rules

### Requirement: Collect missing optimizer statistics automatically

Both `\explain` and `\explain --db-plan` SHALL check referenced
physical tables before estimation and attempt to populate missing
statistics used by the logical estimator, under the connected user's
permissions. The console SHALL explain this persistent catalog effect in
help and report maintenance attempts and failures. The submitted query
SHALL never execute in either mode.

#### Scenario: Missing movement or predicate statistics
- **WHEN** a compiled query requires a missing column distribution or
  supported joint distinct count
- **THEN** collect the missing statistics, reload the catalog and use
  the new facts in the same command before any provider plan request.
  Repeating the command with complete statistics performs no maintenance.

#### Scenario: Collection unavailable
- **WHEN** the server refuses maintenance, the catalog is unavailable,
  or an explicit transaction is active
- **THEN** retain available evidence, report the limitation and keep
  unavailable estimates unknown. Do not retry maintenance for the same
  target within one command or elevate privileges.
