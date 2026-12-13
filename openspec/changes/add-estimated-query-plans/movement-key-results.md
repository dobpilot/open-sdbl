# Broad movement keys in PostgreSQL

[Run 30](movement-key-results.json) compares both console modes with
[run 28](slice-results.md) on the same 2,108 provider and query pairs.
The unit of measurement is one statement with runtime evidence. A batch
may have multiple roots or none. Compilation failures, absent SQL and
missing runtime plans remain visible in the JSON report.

| Deployment | Measured | Logical known before → after | Known nonempty before → after |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 330 → 330 | 166 → 166 of 182 |
| PostgreSQL buh | 571 | 373 → 373 | 170 → 170 of 171 |
| PostgreSQL unf | 604 | 407 → 411 | 223 → 227 of 239 |
| SQL Server demo | 30 | 25 → 25 | 22 → 22 of 25 |

Logical coverage increased from 1,135 to 1,139 of 1,606 measured roots.
On nonempty results it rose from 581 to 585 of 617 (94.81%). Among
585 positive pairs, logical Q-error was lower in 30 cases, equal in 545
and higher in 10. One previous numeric logical estimate improved and
none worsened or disappeared. Six optimizer estimates improved and none
worsened on positive pairs. All 1,606 attached estimates matched the
independent plan readers. This measures decoding fidelity separately
from prediction error.

The ledgers for PostgreSQL demo and buh and SQL Server demo were
byte-identical to run 28. Only 30 SQL Server roots had usable runtime
evidence. The measurements do not establish an improvement on SQL Server.

## Changes on PostgreSQL unf

| Corpus line | Logical before → after | Optimizer before → after | Executed rows |
| --- | ---: | ---: | ---: |
| 48 | unknown → 280 | 171 → 200 | 280 |
| 119 | unknown → 8,657 | 1,577 → 1,731 | 8,657 |
| 383 | 130 → 130 | 93 → 130 | 130 |
| 424 | unknown → 94 | 93 → 94 | 94 |
| 429 | 6 → 6 | 6 → 6 | 6 |
| 464 | 6,245 → 6,231 | 316 → 623 | 6,231 |
| 468 | unknown → 5 | 4 → 5 | 5 |
| 494 | 816 → 816 | 200 → 200 | 784 |
| 523 | 4,423 → 4,423 | 439 → 439 | 4,390 |

The four newly covered roots have nine to eleven physical grouping
columns. The provider requested joint statistics after removing columns
with one observed value. All four estimates matched this execution.
Sampling may miss rare values and changes to the distribution can
invalidate the assumption.

Line 429 is a regression control. During run 29 the first branch of
a UNION ALL produced four rows for two observed combinations of
dimensions and recorder. The second branch produced two. Using a subset
of an existing joint key without the calendar levels predicted 2 + 2.
The guard in run 30 preserves the separate dimension and recorder
estimate for this case. The control checks the total against execution.
This case informed the fix and is not an independent holdout.

The guard also forgoes two incidental improvements from run 29.
That run estimated 781 rows on line 494 and 4,390 on line 523.
The final estimates on both lines match run 28. Direct evidence for
the projected period could distinguish these cases.

## Acquisition and replay

Run 29 requested 11 CREATE STATISTICS and 11 ANALYZE operations on
PostgreSQL unf in plain mode. The flagged mode reused the results.
The databases retained these statistics for run 30. Neither mode requested
additional maintenance in run 30. Each mode emitted six width warnings
(one on buh and five on unf), down from 17 in run 28. The two runs cannot
isolate the effect of catalog changes from the effect of estimator changes
or measure acquisition time on a clean database.

Follow the [matrix instructions](root-results.md#reproduction) on authorized
copies. Reference reads execute compiled queries and either console mode
can persist statistics. Select the PostgreSQL unf connection environment
for the five-line control. Scoring requires both sets of local ledgers.

```sh
PLAN_ENGINE=postgres PLAN_CORPUS=unf cargo test --release --offline --locked -p open-sdbl-cli --bin open-sdbl unf_wide_movements -- --ignored --nocapture
PLAN_RUN=30 PLAN_BASELINE=28 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```
