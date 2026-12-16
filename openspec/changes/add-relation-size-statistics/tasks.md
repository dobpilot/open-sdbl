# Tasks

## 1. Shared measurements and storage identity

- [x] 1.1 Add documented measurement, physical key and issue types in `open-sdbl-db`. Unit-test zero, independent unknowns, invalid or overflowing counts, checked totals and timezone provenance.
- [x] 1.2 Implement a common target resolver using existing live, section and separator metadata. Verify owner and VT identity, one exact extension, competing branches, missing storage and ambiguous descriptors against fixtures.
- [x] 1.3 Add the shared integer size formatter. Compare results with PostgreSQL 13 fixtures for bytes through TB, signed boundaries, half-unit rounding and the 10239 to 10240 transition.

## 2. Read-only database operation

- [x] 2.1 Implement and document the asynchronous session API, bounded batches, streaming decode and error reporting. Verify zero requests for empty input and two batches for 1,000 unique targets plus duplicates, including a failure of the second batch.
- [x] 2.2 Implement the PostgreSQL query and compare measured bytes, estimates and both analyze timestamps with native results on indexed, empty, TOAST and partitioned fixtures. Check schema collisions and NULL statistics.
- [x] 2.3 Implement the SQL Server rowstore query. Verify heap, clustered, nonclustered, LOB and overflow allocations, repeated partitions, latest statistics date, unsupported storage and missing permissions against catalog reference results.
- [x] 2.4 Exercise both providers with the existing session limits. Assert recorded SQL contains only catalog reads, cancellation respects session health and no application scans or statistics maintenance occur. Document the expected provider differences in API rustdoc.

## 3. Gateway acquisition and authorization

- [x] 3.1 Carry storage and scope evidence in the prebuilt candidates. Verify stable OIDs, separate section bindings, unknown virtual sources and unchanged inventory in `catalog::tests`.
- [x] 3.2 Acquire the optional measurements during state creation and publish an immutable OID index. Test successful replacement, in-flight snapshot retention, timeout, denied access, required refresh failure and `from_parts` without measurements. Document the acquisition lifecycle on `GatewayState`.
- [x] 3.3 Extend personalization and filtering with independent measurement authorization. Test concurrent users, restricted and denied objects, denied sections, separation under both access modes and unknown scope. Verify filtered reltuples and inaccessible guessed OIDs.
- [x] 3.4 Measure acquisition against the 10,000-relation fixture. Verify bounded batch counts, shared measurement storage, unchanged query budgets and an empty backend journal for repeated catalog queries.

## 4. Virtual catalog and psql compatibility

- [x] 4.1 Register and evaluate size, formatting and statistics-time functions and populate reltuples. Verify qualified and unqualified calls, regclass casts, explicit main, NULL propagation, arity and fork errors, filters and ordering in evaluator tests.
- [x] 4.2 Cover simple and extended protocols in `src/tests/catalog.rs`. Assert Describe OIDs, bound OIDs, binary bigint output above 4 GiB, text values, NULLs, repeated portal fetches and zero provider requests.
- [x] 4.3 Extend the catalog corpus recorder and capture `\dt+` and schema-pattern SQL from psql 13 and 18. Update fixture documentation and verify `psql_corpus` plus the loopback `psql_catalog_introspection` test with measured, missing and hidden tables.
- [x] 4.4 Document gateway SQL examples, SIGHUP freshness, access rules, provider differences and replacement of zero stubs in README.md. Replay the examples against the gateway fixture and check table and total sizes differ on an indexed table.

## 5. Console

- [x] 5.1 Add exact `\dt+` dispatch with access and session context. Test two fresh invocations, zero measurement calls for `\dt`, manual restrictions, `\as`, separation, provider refusal and preserved temporary definitions.
- [x] 5.2 Share table row construction and append the five verbose columns. Compare captured output for both providers with the original plain listing, including ordering, count, measured zero, missing data, escaped warnings and dates.
- [x] 5.3 Add help, completion and console examples in README.md. Verify the completion and help tests and replay the documented command with redirected input.

## 6. Integration checks

- [x] 6.1 Compare the console and gateway for the same stable eligible fixture on each provider. Verify both agree after refresh and only the console sees intervening growth before refresh. Run `openspec validate --all --strict`.
- [x] 6.2 Check the production dependency tree with `cargo tree --workspace --edges normal` and run `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- [x] 6.3 Run `cargo test --workspace` and `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`. Record any unavailable external provider or client checks separately.
