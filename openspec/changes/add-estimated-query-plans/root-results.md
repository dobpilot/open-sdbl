# Root and physical operator evaluation

For the final repeated matrix, see [the release report](quality-results.md).

See [run 16 with automatic statistics collection](statistics-results.md),
[run 19 with bound predicates and deep plans](predicate-results.md),
[run 20 with compound reference lookups](reference-results.md),
[run 21 with nested sections](section-results.md),
[run 23 with extension unions](extension-results.md),
[run 25 with computed catalog flags](flag-results.md),
[run 26 with metadata reference constants](value-results.md),
[run 28 with register slices](slice-results.md)
and [run 30 with broad movement keys](movement-key-results.md).

The [aggregate report](root-results.json) includes the ten largest positive
Q-errors per group, zero cases, mean absolute error, signed bias, engine
versions and failure counts. Corpus lines start at 1. Statement 0 is the main
query. Higher ordinals identify nested sections. No query text or credentials
are included.

## What was measured

The Rust harness uses corpus bindings, temporary definitions, live metadata,
console presentation rules and the production explain display path. It
compiles once, observes both display modes, checks the ordered plan requests,
then executes the same generated reads on a separate connection. It compares
unrounded estimates with executed statement output. It also compares
ordered physical trees and single-execution intermediate counters.
The intermediate attribution check covers direct scans below one matching
limit or aggregate. General predicate equivalence, index advice and end-to-end
terminal parsing remain outside these measurements.

| Engine and corpus | Input batches | Compiled with SQL | Measured roots | Plain known | Attached known | Positive attached pairs | Attached Q50 / Q95 | Positive estimate on empty output |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| PostgreSQL demo | 382 | 373 | 401 | 87 | 401 | 182 | 3 / 41 | 120 |
| PostgreSQL buh | 636 | 592 | 571 | 222 | 571 | 171 | 1 / 5 | 329 |
| PostgreSQL unf | 708 | 652 | 604 | 251 | 604 | 239 | 1 / 10 | 295 |
| SQL Server demo | 382 | 55 | 30 | 20 | 30 | 25 | 1 / 1.0213 | 5 |

PostgreSQL demo includes 29 measured nested statements. PostgreSQL returned
errors for 70 statements across all three datasets, including 40 undefined
column errors (42703). The report separates these from compile diagnostics.
The 1,576 measured PostgreSQL roots include 984 empty results. Of these,
240 were estimated as zero by the optimizer. Positive Q-error excludes all
zero cases and unknowns.

## Findings

- PostgreSQL plain coverage was 560/1,576 (35.5%). Scalar aggregates account
  for 257 of these estimates. On the 364 strictly positive pairs with both
  estimates known, the optimizer improved Q-error three times, tied 351 times and
  worsened it ten times. The narrow sample limits conclusions about accuracy.
  The main observed benefit of the flag was 1,016 additional estimates.
- All 1,606 measured root attachments equalled the independent readings of
  native estimated plans. The largest PostgreSQL misses were unf line 553
  (580 estimated, 1 actual), buh line 473 (490 vs 1) and demo line 263,
  nested statement 1 (1 vs 57). The first two project a bound date from
  information registers. The third reads a tabular section. Root evidence
  alone does not identify the optimizer's cause.
- Before the placement fix, 29 UNF queries with a zero limit compared the
  size of a stored relation with the scalar result of COUNT(*). The graph
  now retains both stages. Known root estimates increased from 203 to 306
  with identical generated SQL hashes and runtime counts on PostgreSQL.
- SQL Server 15.0.2000.5 at compatibility level 150 had SHOWPLAN enabled
  for the supplied administrative login. Only 526 of the 2,044 demo fixture
  table identities matched. Of 56 generated statements, 14 returned 4145,
  one returned 8133 and 11 produced no runtime plan. All 30 measured counts
  matched drained TDS rows. In 23 cases a deferred Compute Scalar omitted
  its counters and the reader followed its unique row-preserving input.
  All 17 positive paired estimates tied. The sample is too small to
  generalize. SQL Server is tested on demo only.
- PostgreSQL 18.6 matched every fixture table identity. Two pre-fix passes
  agreed on status, SQL fingerprints, estimates and counts. The post-fix
  pass retained SQL and actual counts. Two SQL Server root passes yielded
  byte-identical ledgers before adding operator fields. These are observations on available test databases.
  Immutable snapshot IDs and statistics refresh history were unavailable.

## Paired change from run 9 to run 10

SQL hashes, deployment context, compile outcomes, runtime errors and actual
counts matched for every case. No previously known logical estimate changed
or disappeared. All 194 new estimates were zero and agreed with execution.
PostgreSQL gained 42 on demo, 79 on buh and 71 on unf. SQL Server demo
gained two. The change improves empty-result coverage only. Positive
Q-error and physical operator metrics stayed unchanged.

The compiler identifies literal false predicates and strict single-column
PostgreSQL comparisons against literal or explicitly bound SQL NULL.
Unsatisfiable alternatives no longer contribute rows or index candidates.
The corpus supplies NULL for parameters without a recorded value, so this
gain depends on the replay bindings. It cannot predict coverage on a live
workload with other values. An absent binding still produces the compiler's
parameter diagnostic.

## Run 12 and controlled grouping

The report separates nonempty coverage from Q-error. A zero estimate on a
nonempty result counts as known and as a false zero. An unknown stays in
the coverage denominator. The logical breakdown uses the final estimate
basis, so a limit can obscure the selectivity of its input.

Run 12 reproduced the SQL hashes, diagnostics, deployment context and actual
counts from run 10. All earlier numeric root estimates were unchanged.
PostgreSQL gained five estimates, all outside the designated holdout.
These results describe the development corpus. They provide no independent
confirmation of the gain on unseen queries.

| Nonempty outputs | Run 10 known | Run 12 known | Measured |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 44 | 44 | 182 |
| PostgreSQL buh | 119 | 120 | 171 |
| PostgreSQL unf | 140 | 143 | 239 |
| SQL Server demo | 17 | 17 | 25 |

PostgreSQL coverage on nonempty results rose from 303/592 (51.2%) to
307/592 (51.9%). Excluding 209 scalar aggregate outputs leaves 98/383
(25.6%). The small gain does not establish a general accuracy improvement.

| Newly estimated root | Plain | Optimizer | Actual |
| --- | ---: | ---: | ---: |
| buh 558 | 2769.00009441 | 2769 | 2769 |
| buh 627 | 0.96551716 | 1 | 0 |
| unf 635 | 2410.99996461 | 2411 | 2411 |
| unf 651 | 1 | 1 | 1 |
| unf 698 | 100 | 100 | 100 |

The two composite estimates match after rounding. Their small deviations
still count as optimizer wins on unrounded Q-error. On buh 627 the logical
estimate combines a negated boolean with a normalized string equality under
independence. Both modes missed the empty result. On unf 651 a limit of
one prevents scoring the full input against the single emitted scan row.
The two additional logical scan estimates below aggregates were zero for
buh 591 and 4.0000000005 for unf 666, with actual counts of zero and four.

The PostgreSQL UNF control selects a composite reference in two equivalent
ways, using DISTINCT and GROUP BY. Both forms emitted 2,411 rows. Their
logical estimate was 2,410.99996461 and the optimizer estimated 2,411.
The type tag and reference type each had one observed value. The remaining
component supplied the distinct count. All three columns had zero null
fraction. Live metadata listed the identity first, unlike the initial unit
fixture. The regression test now covers both orders. The control queries
do not contribute extra cases to the corpus.

With the PostgreSQL UNF connection configured, run the control with

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl unf_reference_groups -- --ignored --nocapture
```

## Run 13 against run 12

The four deployments reproduced the same SQL fingerprints, diagnostics,
runtime counts, native estimates, attached estimates and physical operator
observations. Every previously known numeric estimate was unchanged.
All 49 new estimates predicted one row and all 49 executions emitted one
row. The source-based split assigns 34 of these to development and 15 to
the designated holdout. The corpus was inspected during development, so
these counts do not constitute a blind validation.

| Nonempty outputs | Run 12 known | Run 13 known | Measured |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 44 | 45 | 182 |
| PostgreSQL buh | 120 | 141 | 171 |
| PostgreSQL unf | 143 | 170 | 239 |
| SQL Server demo | 17 | 17 | 25 |

PostgreSQL nonempty coverage increased from 307/592 (51.9%) to 356/592
(60.1%). The compiler now records an ungrouped sum over a virtual table
in 21 buh and 27 unf results. The sum emits one row even if its input is
empty. These estimates give no evidence about the size of the underlying
movements or totals. Excluding the same 257 scalar aggregates from both
runs leaves 98/335 (29.3%) and 99/335 (29.6%) respectively.

The other gain was demo line 123. A session separator and a join equality
together cover the unique index of the lookup table. The left join keeps
the estimated size of its preserved input. Seven other measured roots with
the same guarantee still lacked an input estimate. In a separate UNF
parent lookup control, the direct read and the left join each emitted 100
rows. Both modes estimated 100 rows for the join. Run this control outside
the corpus with the PostgreSQL UNF connection configured.

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl unf_unique_parent_lookup -- --ignored --nocapture
```

## Run 14 against run 13

PostgreSQL nonempty coverage increased from 356/592 to 359/592 (60.6%).
Excluding the same 257 scalar aggregates leaves 102/335 (30.4%).
The three gains were UNF development cases. None came from the held-out
subset. The other deployments gained no estimates, including SQL Server
demo, whose limited coverage does not validate this method independently.
Previously known numeric estimates, SQL fingerprints, runtime outcomes,
native and attached estimates, and physical operator observations matched
the previous run.

| UNF line | Plain | Optimizer | Actual | Plain Q-error | Optimizer Q-error |
| --- | ---: | ---: | ---: | ---: | ---: |
| 213 | 1 | 2 | 1 | 1 | 2 |
| 218 | 3,747 | 200 | 1,887 | 1.99 | 9.44 |
| 478 | 1 | 16 | 1 | 1 | 16 |

All three used the independent dimension estimate. None exercised a
measured joint distinct count. On line 218 the product of individual
distinct counts exceeded the 3,747 eligible movements, so the estimate
reached the input cap. Many movements repeated the same combination.

A separate control over the same supplier orders isolated the grouping
keys. These three executions do not add cases to the corpus.

| Retained dimensions | Plain | Optimizer | Actual |
| --- | ---: | ---: | ---: |
| Item | 186 | 200 | 186 |
| Item and supplier order | 3,747 | 200 | 1,824 |
| Item, supplier order, organization and characteristic | 3,747 | 200 | 1,887 |

The estimate reaches the cap at two dimensions and cannot distinguish
the additional 63 groups. To replay with the UNF PostgreSQL environment
configured, run

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl unf_movement_groups -- --ignored --nocapture
```

## Run 15 against run 14

PostgreSQL nonempty coverage increased from 359/592 to 364/592 (61.5%).
Excluding scalar aggregates leaves 107/335 (31.9%). No prior numeric
estimates changed. Execution counts, SQL hashes, diagnostics, native
estimates, attachments and physical comparisons stayed unchanged.
The five new observations were all on UNF, including two in the designated
holdout. They do not establish an accuracy gain on SQL Server.

| UNF line | Plain | Optimizer | Actual | Evidence |
| --- | ---: | ---: | ---: | --- |
| 11 | 116 | 104 | 116 | Recorder assumption |
| 73 | 619.99999881 | 200 | 620 | Recorder assumption |
| 383 | 130 | 93 | 130 | Unique movement key |
| 494 | 816 | 200 | 784 | Recorder assumption |
| 523 | 4,423 | 200 | 4,390 | Recorder assumption |

The UNF movement tables had no visible extended statistics. Partial
joint estimates were tested offline only. In particular, the estimate
for line 218 remains capped at 3,747 movements for 1,887 groups.
A separate control on the same cash register projected only the recorder.
Explicit recorder periodicity emitted 620 groups and record periodicity
emitted 660. Logical estimates rounded to 620 and 660 respectively.
The PostgreSQL optimizer estimated 200 in both cases. Replay outside
the corpus with the PostgreSQL UNF connection configured.

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl unf_periodic_movements -- --ignored --nocapture
```

## Direct scan attribution

On PostgreSQL the analyzer attached 110 scan estimates below a limit or
aggregate. The input was a base source in 15 cases, a session separator in
73 and a filter in 22. Of these, 92 were below limits and excluded from
accuracy scoring. The other 18 had runtime counters. Five returned no rows
despite positive optimizer estimates. Of the 13 positive pairs, ten were
within 2x and all within 8x. There were no qualifying SQL Server cases.

A separate UNF control query counted catalog items. The aggregate returned
one row. Its session-filtered input estimate was 478 in both modes. The scan
counter and a separate projection over the same population both yielded 478.
This control is outside the corpus totals. With the UNF PostgreSQL environment
configured, reproduce it with the following command.

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl unf_aggregate_scan -- --ignored --nocapture
```

## Physical operators

The four ledgers reproduced all previous root outcomes. Across 1,606
measured statements, the production decoder agreed with independent
readers on 9,433 nodes including roots. The comparison covers preorder,
branch depth, physical operation, relation, alias, index and estimated
rows. All estimated trees matched the corresponding executed tree on
these structural fields excluding row counts. Repeated identical branches
can still be indistinguishable. These checks do not prove equivalence of
predicates or logical stage mappings.

| Engine and corpus | Nodes including roots | Scored non-roots | Possible early stops | Positive pairs | Q50 | Q95 | Positive estimate on empty output |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| PostgreSQL demo | 1,293 | 535 | 21 | 262 | 2 | 47 | 253 |
| PostgreSQL buh | 4,351 | 2,066 | 360 | 131 | 1 | 591 | 1,526 |
| PostgreSQL unf | 3,714 | 1,923 | 375 | 365 | 1.2 | 20 | 1,225 |
| SQL Server demo | 75 | 40 | 0 | 35 | 1 | 1.0213 | 5 |

Of 7,827 non-roots, 5,320 had a single execution with comparable counters.
The primary summary includes 4,564. The remaining 756 are reported separately
under `possible_early_stop`. A TOP keyword anywhere in the batch or a Limit
or Top among observed intermediate operators triggers this conservative
split. Other causes of early termination can still affect the sample.
For example, buh line 496 requested two rows and unf line 236 requested
one. Each scan stopped at the requested count. Dividing full scan estimates
by those counts would give ratios of 85,414 and 56,639.

The largest positive ratios in the main group came from a Sort on demo
line 213 (1 estimated, 3,510 emitted), a Recursive Union on buh line 596
(591 vs 1) and an Aggregate on unf line 474 (6,984 vs 27). These are
physical optimizer estimates. Logical estimates for intermediate stages
are not scored by these ratios.

Of 1,016 unknown PostgreSQL logical roots, 482 carried the generic
insufficient-statistics label, 110 source expansion and 134 a row limit.
These labels describe the last estimation step. Trace missing inputs
upstream before assigning causes or introducing new heuristics.

## Reproduction

This report predates automatic statistics collection. Current live tests
can persist statistics and affect other sessions. Replaying a cold run
requires restoring a separate pre-collection snapshot first.

Run from the workspace root with a release build. This measurement used
rustc 1.97.1 and the working tree based on b7fd2a7. The Cargo.lock SHA-256
was 94ef0d9bb5fc247a4ad751aabfd159204dc6b9ec3c476e7117f300cffe546eab.

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl plan_corpus -- --include-ignored
```

For each of the four rows above set PLAN_ENGINE (postgres or mssql),
PLAN_CORPUS, PLAN_HOST, PLAN_PORT, PLAN_DATABASE, PLAN_USER and a fresh
numeric PLAN_RUN shared across the matrix. Supply secrets via the CLI's
password environment variables or PostgreSQL password file. Use isolated
test databases only. The PostgreSQL test driver uses plaintext transport.
SQL Server used encrypted transport with PLAN_TRUST_CERT=1 for the lab
certificate. Omit that variable to require certificate verification.

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl paired_roots -- --ignored --nocapture
```

After collecting all four ledgers, run the summary with the same PLAN_RUN.
PLAN_MSSQL_RUN optionally selects a separate SQL Server run. The published
report used PLAN_RUN=15 for both providers. Set PLAN_BASELINE=14 to verify
the paired change when the run 14 ledgers are available. Files are local to
`target/plan-quality/`. A limited smoke run with PLAN_LIMIT needs its own
run number and cannot satisfy the full report.

```sh
cargo test --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```
