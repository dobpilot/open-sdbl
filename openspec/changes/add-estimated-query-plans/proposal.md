# Explain an SDBL query in the console and pgwire gateway

## Why

The console shows generated SQL and result rows. A 1C developer also needs to
see where that SQL reads a large relation, which predicates drive an index
access, and which combination of fields could support a better access path.

## What Changes

- Add a one-shot `\explain [--db-plan]` console command for the next SDBL
  batch. Build the graph from the resolved query, in 1C object and field names.
- Automatically collect missing statistics before either explain mode.
  Both modes may persist catalog changes under the current login. They
  never execute the user's query.
- Estimate stage output from available PostgreSQL or SQL Server statistics.
  Highlight multi-field filters, candidate indexes and potential coverage.
  Suggest an ordered composite key when the predicates and catalog justify it.
- With `--db-plan`, also request the optimizer's estimated physical plan.
  Attach its selected access, index, coverage and cardinality where the
  corresponding logical stage can be identified.
- Put analysis and optional provider-plan decoding in a reusable library.

## Capabilities

- New `query-plan-analysis` capability for estimates, access paths and advice.
- Extend `query-compilation` with resolved stage and storage identities,
  `query-repl` with the command and `crate-architecture` with the
  boundary between analysis, database acquisition and display.

## Impact

Affects the Cargo workspace, database session adapters, console help,
completion and operator documentation. Only the optional SQL Server plan
request requires SHOWPLAN permission. Recommendations are displayed for review.

## Gateway extension

Expose read-only SDBL estimates through pgwire using the shared offline analyzer and the active provider session. Keep automatic statistics maintenance specific to the console.
