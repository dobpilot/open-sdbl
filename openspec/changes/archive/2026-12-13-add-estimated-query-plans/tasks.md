## 1. Logical graph and estimates

- [x] 1.1 Expose resolved stages, predicate branches and mappings from 1C
  source occurrences to generated storage accesses in the compiler. Test
  a self-join, a virtual table expansion and a multi-statement batch.
- [x] 1.2 Add the library crate and build a 1C stage graph from compiler
  inputs alone. Estimate source, filter, join and aggregate output with
  provider statistics fixtures. Test missing inputs, projection, bound
  values, correlated predicates and preservation of zero and unknown.
- [x] 1.3 Decode an optional PostgreSQL JSON plan and a
  namespaced SQL Server XML plan into operator graphs. Test joins, subplans,
  branch order, unknown operators, malformed/oversize input, fractional,
  zero and absent estimates with captured fixtures.
- [x] 1.4 Match physical operators to logical stages using compiler mappings.
  Verify identical logical nodes and edges with and without refinement,
  correct estimate attribution and retention of ambiguous physical details.
  Test aliases, ambiguous mappings, self-joins, bitmap combinations,
  PostgreSQL index-only access and SQL Server covering, clustered and
  associated Key/RID Lookup branches.

## 2. Database acquisition

- [x] 2.1 Acquire row counts and relevant column/key statistics on both
  providers. Test bound equality and range filters, absent histograms and
  restricted statistics visibility.
- [x] 2.2 Acquire estimated plans only upon request using the active PostgreSQL and TDS
  connections and existing limits. Test success, missing SHOWPLAN permission,
  failure during ON/SELECT/OFF, timeout and cancellation. Verify a later
  ordinary SELECT returns data on a recovered session or the session is dead.
- [x] 2.3 Acquire scoped index facts for candidate analysis with queries
  compatible with PostgreSQL 13+ and SQL Server 2008 R2+. Test key order,
  INCLUDE columns, filtered/partial, expression, invalid/disabled indexes
  and unavailable catalog evidence.

## 3. Multi-field analysis and recommendations

- [x] 3.1 Group logical predicates and match existing prefixes without a provider
  plan. When refined, label seek/index, residual and recheck fields. Test repeated terms, OR alternatives,
  self-joins, permission/separation fields, quoted identifiers and expressions.
- [x] 3.2 Implement ordered composite-key advice on both providers. Test
  equality plus range, equality permutations, longer equivalent keys,
  INCLUDE-only matches, uncertain eligibility and absence of duplicate
  recommendations. Assert the reasoning printed for each proposed key.

## 4. Console and verification

- [x] 4.1 Add the one-shot command and its optional `--db-plan` flag, help,
  completion and shared compilation
  path. Test restricted and parameterized queries, isolated temporary
  definitions, labeled nested sections, deferred lookups and empty batches.
- [x] 4.2 Render readable plain and color terminal trees. Test piped and
  interactive input, cancellation, errors, escaped identifiers and the next
  ordinary command after success or failure.
- [x] 4.3 Exercise both forms on both providers via the REPL. Trace requests
  to verify plain mode issues zero native-plan requests, including after a
  flagged batch. Test invalid flags, access to statistics without SHOWPLAN,
  and logical output after refinement fails. In flagged mode compare
  physical details to native estimated plans for the same SQL. Assert
  structural invariants without fixing optimizer choices or row counts
  across server versions. Document invocation, SHOWPLAN permission and an
  annotated example for each provider in the README.
- [x] 4.4 Run `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`
  and `openspec validate --all --strict`.

- [x] 4.5 Show table and session-area cardinality separately and verify the UNF reference-presentation query with known and missing statistics.

- [x] 4.6 Estimate normalized PostgreSQL string equality using column statistics and verify the UNF code filter in both console modes.

## Verification

PostgreSQL and SQL Server traces for a plain, refined, then plain batch
recorded one PostgreSQL EXPLAIN and one SQL Server SHOWPLAN_XML ON/OFF pair.
Limited catalog access, denied SHOWPLAN and interactive cancellation preserved
the logical result or cleared the pending command as applicable. A subsequent
ordinary SELECT returned data.

The workspace tests, rustfmt, Clippy, rustdoc and strict validation of this
change passed. Workspace-wide strict OpenSpec validation also passes after the
148 overlong requirements in six canonical specifications were edited.

## 5. Offline analysis review

- [x] Separate catalog facts, stage estimates, typed index findings, provider
  decoding and logical refinement. Render the typed findings in the CLI.
- [x] Cover exact decimal comparisons, repeated predicates, fixed grouping
  keys, alias-qualified physical predicates and repeated catalog evaluation
  in scenario-specific integration test files under `crates/open-sdbl-plan/tests/`.

- [x] Apply path-local conjunctive constraints to estimates and index findings,
  bound joint densities by less restrictive predicates, preserve unmatched
  outer-join rows, and render field mappings with their originating access
  and native predicate. Verify each behavior through regression tests.
- [x] Estimate matching pairs and participating rows independently for base
  equijoins using complete numeric frequencies or uniform distinct counts.
  Preserve base population evidence through sorts and projections only.
- [x] Estimate a fixed numeric join key using its current input cardinality
  and the opposite value frequency, including across separation, projection
  and limits. Merge equivalent decimal spellings for filters and joins.
- [x] Share the residual estimate for an unlisted numeric value between
  equality filters and fixed-key joins. Report unknown when residual mass
  and remaining distinct counts contradict each other.

## 6. Measure both explain modes against executed plans

Follow [the evaluation protocol](plan-quality.md). Keep execution confined
to an opt-in test runner. The console contract remains estimate-only.
The operator selected existing databases with drift checks instead of
new copies. In 6.1 and 6.5 the snapshot is the recorded state of each
approved deployment. Require identical pre/post checks and identical
replay ledgers. The SQL Server demo metadata mismatch is reported
separately. See [the release evidence](quality-results.md).

- [x] 6.1 Freeze the demo, buh and unf manifest, bindings and matching database
  snapshots. Publish the case counts and exclusion reasons per provider.
- [x] 6.2 Instrument the actual REPL path in tests. Capture both modes,
  rendered output and request traces before executing the reference SQL.
  Verify identical inputs and zero execution in both modes.
- [x] 6.3 Capture PostgreSQL ANALYZE JSON and SQL Server STATISTICS XML on
  isolated test databases. Verify timeouts, cleanup, permissions, result
  draining and statement attribution with a small live matrix first.
- [x] 6.4 Implement independent offline readers, matching and scoring in Rust.
  Check hand-labelled fixtures and property tests for repeated execution,
  parallelism, ambiguous mappings, unknowns, fractions and zeros.
- [x] 6.5 Run the full matrix twice on pinned snapshots. Publish separate
  provider reports, paired deltas, coverage, failures and replay commands.
  Review the worst errors and classify each by cause.
- [x] 6.6 Turn confirmed defects into minimized regression tests. Freeze a
  reviewed baseline, wire offline checks into CI and schedule opt-in live
  comparisons. Run the workspace checks in 4.4 again.
- [x] 6.7 Separate the final placement count from the rows stored by the
  placement. Reproduce the zero-row UNF case and check both SQL dialects.
- [x] 6.8 Distinguish explicit SQL NULL from missing evidence, reject
  impossible branches and measure changes on the pinned corpus.
- [x] 6.9 Match a single direct scan below a limit or aggregate to the
  equivalent input stage. Check both positive and ambiguous mappings.
- [x] 6.10 Estimate single-field DISTINCT and composite reference groups,
  validate positive and negated Boolean filters on PostgreSQL and report
  nonempty coverage separately by logical basis. Compare the same composite
  key under DISTINCT and GROUP BY in a separate UNF live control.
- [x] 6.11 Record the renderer's ungrouped register sums and preserve
  dimensions and periodic splits. Verify both dialects and compare runtime
  cardinalities on the existing corpus.
- [x] 6.12 Track structural upper bounds and enforced unique keys for
  left and right joins. Check separators, reversed operands, ambiguous
  predicates, disabled indexes and statistical estimates of one.
- [x] 6.13 Bind retained dimensions and hidden activity and separator
  equalities to a single movement table. Check joint counts, missing
  evidence, empty inputs and both dialects against the compilation path.
- [x] 6.14 Compare one, two and four retained supplier-order dimensions
  against executed PostgreSQL plans and document the error at the input cap.
- [x] 6.15 Combine disjoint joint counts for complete dimensions. Verify
  overlapping candidates and missing marginal statistics offline.
- [x] 6.16 Preserve explicit and automatic recorder and record grouping.
  Distinguish unique movement keys from recorder correlation assumptions
  and keep unsupported calendar-only projections unknown.
- [x] 6.17 Derive missing statistics for both modes, collect on the
  console connection outside explicit transactions and reload before
  estimation. Verify quoted names, missing data and repeated commands.
- [x] 6.18 Compare both modes against executed plans after collection
  and publish [maintenance and warning counts by deployment](statistics-results.md).
- [x] 6.19 Resolve bound truth tests in filter and join conditions,
  verify SQL NULL under negation and compare against run 16.
- [x] 6.20 Decode deep PostgreSQL plans within explicit limits and
  replay unf line 192 through the independent operator readers.
- [x] 6.21 Verify true, false and SQL NULL guards with a mandatory
  Boolean filter. Preserve common conjuncts and reject typed conflicts.
- [x] 6.22 Compare paired positive Q-errors by reader, including wins,
  ties, losses and log changes. Test missing values, zeros and fractions.

- [x] 6.23 Estimate compound reference outer lookups and verify demo line 147,
  reversed operands, chained joins and status of the extra value tag.

- [x] 6.24 Estimate nested section output when owner coverage is complete,
  test partial and ambiguous selections and compare both providers with run 20.

- [x] 6.25 Preserve TOP and its ordering in the nested owner selection.
  Verify both dialects and compare the limited and full sections on demo.

- [x] 6.26 Estimate ordinary extension unions with branch-local session
  filters and compare both providers against run 21.

- [x] 6.27 Estimate PostgreSQL folder and predefined flags and compare
  the four authorized deployments with run 23.

- [x] 6.28 Estimate direct VALUE reference comparisons and check unlimited
  UNF filters independently of the pinned row limits against run 25.

- [x] 6.29 Verify unique register slice lookups on both dialects and compare
  the four authorized deployments with run 26.

- [x] 6.30 Reduce broad PostgreSQL movement keys using single-value evidence
  and verify paired results and maintenance replay against run 28.

### Root evaluation progress

See [the repeated comparison](quality-results.md), [the movement-key change](movement-key-results.md)
and [replay instructions](plan-quality.md#release-checks-and-reproducibility).
The measurement separates matched roots, unambiguous logical inputs,
physical operator pairs and excluded scopes. It does not claim general
logical equivalence of rewritten join subtrees.

- [x] Pin 2,108 provider and query pairs and record compilation outcomes.
- [x] Compare typed logical and attached root estimates with runtime rows
  using independent readers. Verify TDS counts and deferred Compute Scalar.
- [x] Publish the provider-specific coverage, paired scores and failures.
- [x] Compare ordered physical trees, record decoder and runtime differences
  independently and measure single-execution non-root operators by kind.

## 7. Pgwire EXPLAIN

- [x] 7.1 Share pure labels and use the gateway authorization and compilation path.
- [x] 7.2 Return logical and optional native evidence through simple and extended
  protocols without user query execution, catalog changes or temporary side effects.
- [x] 7.3 Exercise parameters, access checks, cancellation, fallback, portal limits
  and ordinary queries after EXPLAIN. Document and validate the gateway change.
