# Explain quality evaluation

Measure how closely each command predicts emitted rows and how faithfully
`\explain --db-plan` presents the provider's estimated plan. Separately
measure whether the optimizer chose the same physical operations at runtime.
Keep all three results visible. An accurate rendering can still contain a
poor estimate.

## Freeze the workload

Read `tests/fixtures/{demo,buh,unf}/corpus.jsonl` with the bindings and
session conventions from `tests/support/corpus.rs`. At planning time the
inventory is 382, 636 and 708 entries respectively. PostgreSQL uses all
1,726 entries. SQL Server uses demo only (382 entries). The paired-mode
manifest contains 2,108 provider and query pairs. The shared matrix in
`tests/support/plan_matrix.rs` controls collection, replay and reporting.
Recount at run time. The 35 entries marked `expect: fixture` indicate gaps
in pruned metadata. Attempt them against full matching snapshots and record
any remaining gaps. Never silently drop a case.

Pin a manifest by corpus digest, line, source and digest of text plus typed
bindings. Source alone repeats. Add provider, statement ordinal, root or
nested label and stage identity to each observation. Record Git revision,
Cargo.lock digest, rustc version, engine build, compatibility level, data
and metadata snapshot IDs, statistics refresh, indexes, session settings,
year offset, separators, access profile and cache policy.
For this deployment use the existing approved databases with change checks
as requested by the operator. Reject drift within or across runs.
Record database identity, table mutation counters, schema, statistics and
indexes. These checks cannot provide transactional snapshot isolation.
Report empty or missing datasets.
Compare modes within each provider on the same deployment.

Start with hand-checked cases for selective and skewed filters, empty results,
ranges, correlated predicates, self and outer joins, grouping, LIMIT, virtual
tables, restrictions, temporary definitions and nested sections. Add small
synthetic cases for gaps and report them outside the corpus totals.

## Statistics and replay order

Both explain modes may persist optimizer statistics. Use only clones
approved for that effect. Record maintenance messages and warnings by
mode. Run the ordinary form first in the corpus harness and reverse the
order in a separate control. Separate cold and warm runs, and record any
interleaved controls. Persistent catalog changes can affect subsequent
native estimates without changing the generated SQL or actual rows.

## Collect three observations per statement

1. Run plain and flagged commands through the CLI preparation and rendering
   path. Use a test-only observer to retain unrounded typed estimates, basis,
   graph, physical attachments, raw estimated document and request trace.
   Assert the visible labels, values after rounding and fallback messages
   against captured terminal output. Check identical logical topology,
   unchanged temporary definitions, no execution, zero native requests in
   plain mode and one estimated plan per eligible SQL in flagged mode.
2. On a separate equivalent session replay exactly the generated SQL with
   the same parameter types and values, preparation strategy and context.
   Verify fingerprints before pairing. Only allow compiler-generated reads
   on explicitly configured test databases. Prefer a least-privilege
   login. The approved SQL Server lab login is privileged, so these runs
   cannot establish behavior for restricted accounts.
   Bound time, concurrency, result size and plan bytes. Discard result data.
   On interruption or uncertain cleanup discard the connection. Keep raw
   plans and bindings private and export sanitized fixtures and metrics.
3. For PostgreSQL use
   `EXPLAIN (ANALYZE, VERBOSE, FORMAT JSON, TIMING OFF)`.
   For SQL Server disable SHOWPLAN and send separate batches for
   `SET STATISTICS XML ON`, the query and `SET STATISTICS XML OFF` on one
   connection. Drain all TDS results, distinguish XML plans from user columns,
   and associate each statement with its own counters. Check cleanup with a
   subsequent ordinary SELECT. These reference requests execute SQL and
   belong exclusively to the live test runner.

References: [PostgreSQL EXPLAIN](https://www.postgresql.org/docs/13/using-explain.html)
and [SQL Server STATISTICS XML](https://learn.microsoft.com/en-us/sql/t-sql/statements/set-statistics-xml-transact-sql).

## Establish comparable observations

Implement independent test readers with serde_json and roxmltree. Validate
against manually annotated raw documents before trusting aggregate scores.
Keep acquisition in CLI integration tests and pure matching and metric tests
in separate Rust files under `crates/open-sdbl-plan/tests/`. Share sanitized
fixtures. Avoid calling the decoder under test to establish expected values.

- Use executed statement root output as the primary reference. Cross-check
  with independently counted result rows on the smoke set. Exclude hidden
  access-control rows or wrappers unless equivalent output is demonstrated.
- For intermediate stages match by statement, relation occurrence, alias,
  predicate placement, grouping level and branch semantics. Require a unique
  equivalent output. Record fused filters, reordered joins, early termination,
  ambiguity and missing evidence separately. Never pair by node position
  alone. Keep runtime-only lookups and batches without SQL in the inventory.
- PostgreSQL Actual Rows is a per-loop average. Compare Plan Rows on that
  basis. Retain loops and rounding uncertainty. SQL Server exposes runtime
  counters per thread. Sum emitted rows across threads once and use per-call
  values only when the invocation count is established. Never count workers
  as independent logical invocations. Separate skipped operators from
  executed zeros. Exclude uncertain parallel or repeated comparisons with
  reasons. Compare a logical total only to an equivalent total.
- Compare the flagged tree first with its raw estimated document for lost
  operators, branches, estimates, relation/index, lookup, coverage and
  predicate roles. Then compare with the executed tree and report plan
  changes separately, including recompilation or parameter sensitivity.
  Review stage attachment precision and recall on the hand-labelled set.
  Index choice alone cannot establish the benefit of a proposed index.

## Score and release evidence

Report each engine, corpus, query family, stage kind and estimate origin
separately. Reconcile all manifest entries with outcomes including missing
metadata, compilation errors, unavailable statistics or permissions, timeout,
capture failure and success. Report eligible statements, executed references,
matched stages, known estimates and paired observations as counts with
denominators. Keep all-case coverage beside paired scores.

Count every measured result with at least one emitted row in
`nonempty_measured`. Count a numeric estimate for such a result in
`nonempty_known`, including a false zero. Group these counts by final
logical basis to quantify how many predictions follow from scalar aggregate
semantics alone. A label on a propagated result describes the final evidence
available to the analyzer and may hide a missing upstream statistic.

For positive estimate E and actual A use Q-error = max(E/A, A/E). Report
median, p90, p95, worst cases, shares within 2x and 10x, and signed log2(E/A)
for bias. Preserve fractions. Tabulate both-zero, false-zero, missed-zero
and unknown separately. Report absolute errors including zeros. Never
substitute zero for unknown. Score the logical estimate, the estimate
actually attached by flagged mode and the native estimate separately.
Show fallback explicitly. On identical comparable outputs report wins,
ties, losses and paired changes in log Q-error. Report roots separately
from intermediate stages so large trees cannot dominate the primary result.

When PLAN_BASELINE is supplied, reject differences in corpus identity,
deployment metadata, outcome, statement identity, SQL fingerprint, errors
or actual counts. For each reader independently, pair only positive
estimates on identical positive results. Report log2(Q_after) minus
log2(Q_before), including the arithmetic mean and nearest-rank median.
A negative change is an improvement. Empty pairs have null aggregates.

Use ordinary Cargo tests for offline replay and seeded property tests for
metric symmetry, identity, zero handling and matching invariance under node
renumbering. Run live tests explicitly with ignored integration tests,
one worker per database. Repeat the frozen run to measure variation. Archive
a sanitized JSONL ledger, Markdown summary, exact invocation and ten worst
cases per provider with expected and reported values and a diagnosis.

Fail CI on contract violations, incorrect fixture attribution or lost cases.
Establish numeric tolerances from repeated baseline runs before evaluating
fixes. Freeze them by engine and dataset, gate coverage and tail error
together, and require review for baseline updates. Keep a held-out subset
grouped by source for confirmation after tuning. Missing live credentials
must yield an explicit skipped run and cannot satisfy the live tasks.


## Release checks and reproducibility

Use [the comparison workflow](../../../../.github/workflows/plan-quality.yml)
on a dedicated Linux runner labelled `plan-quality`. The workflow runs on
Sundays at 01:35 UTC or on manual dispatch, only from the default branch
when the repository variable `PLAN_LIVE_ENABLED` is `true`. Configure
the `plan-quality` environment and the runner outside Git. Set
`PG_DEMO`, `PG_BUH`, `PG_UNF`, and `MS_DEMO` prefixes with suffixes
`_HOST`, `_PORT`, `_DATABASE`, `_USER` and `_PASSWORD` in the runner
environment. For PostgreSQL, `PLAN_PGPASS=1` permits a readable password file
instead of the three password variables. The comparison never runs on pull requests. The lab SQL
Server can use `PLAN_TRUST_CERT=1`. PostgreSQL requires a trusted test
network. Supply only authorized test credentials. Missing settings exit
77 before any network operation.

Run the same gate locally with `PLAN_LIVE_ENABLED=true scripts/plan-quality.sh`.
Use a fresh numeric PLAN_RUN or let the script choose it. The driver
runs the preflight, demo protocol controls and two complete passes.
Each full pass starts with plain explain. A separate reverse-order
control uses `PLAN_REVERSE=1 PLAN_LIMIT=12` and a distinct run ID.

The gate checks a completion record per deployment, the SHA-256 digest
of every ledger, the ordered case and statement inventory and drift
indicators. It requires identical repeated observations. Coverage may
increase. Previously measured results, SQL fingerprints, diagnostics,
known estimates and the counts of zero mistakes are guarded separately.
Q95 and maximum positive Q-error may not increase beyond numerical
roundoff (relative 1e-12). The same gates apply to the source-grouped
holdout. Full workspace CI replays all sanitized fixtures without
database credentials.

Generate a candidate in a fresh local directory only after two matching
runs. Use `PLAN_ARCHIVE=1` instead of `PLAN_GATE=1` for the report
command. Inspect the paired report and each changed line in
`target/plan-quality/candidate-$PLAN_RUN/` before proposing updates to
`crates/open-sdbl-plan/tests/fixtures/quality/`. The workflow cannot
update these files. Baseline changes require review with their new
measurements and an explanation of changed SQL, outcomes or thresholds.
