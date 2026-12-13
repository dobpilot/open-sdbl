# Explain with automatic statistics collection

[Run 16 report](statistics-results.json) compared with [run 15](root-results.md).
All 2,108 provider and batch pairs retained their corpus identities,
deployment context, compile outcomes, statement identities, SQL hashes,
execution errors and actual counts. Of these, 1,672 batches compiled with
SQL. The harness measured 1,606 statement roots including nested sections.
The denominator below counts measured roots. A separate connection executed
the generated reads for the reference measurement.

| Deployment | Measured | Logical known before → after | Known on nonempty results before → after | Newly exact | Attached Q95 before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 87 → 265 | 45 → 114 of 182 | 177 | 41 → 4 |
| PostgreSQL buh | 571 | 222 → 362 | 141 → 167 of 171 | 138 | 5 → 1 |
| PostgreSQL unf | 604 | 251 → 379 | 178 → 213 of 239 | 126 | 10 → 2.015 |
| SQL Server demo | 30 | 20 → 21 | 17 → 18 of 25 | 1 | 1.0213 → 1.0213 |

Logical coverage rose from 580 to 1,027. Of 447 new estimates, 442 matched
exactly. Coverage on nonempty results rose from 381 to 512 of 617. No
estimate disappeared. Two previously known logical estimates changed,
both improving on unf. The remaining 579 unknowns prevent extrapolating
accuracy on covered cases to the whole workload.

Attached values matched the independent estimated-plan reader for all
1,606 measured roots. Q-error is the larger of estimate/actual and
actual/estimate on strictly positive pairs. Of 617 positive pairs,
137 improved, 479 tied and one worsened. PostgreSQL demo line 43 returned
two rows and its optimizer estimate changed from two to four. On empty
results the optimizer still predicted positive output 749 times.
The SQL Server sample is small. Only 526 of 2,044 fixture identities
matched that deployment and 300 batches failed with UnknownObject.

## Persistent effects

The corpus harness ran plain explain first and immediately followed with
the flagged form. Both modes produced identical logical estimates.
Counts include maintenance messages for the corpus only. A maintenance
message counts one action and a warning counts one diagnostic.

| Deployment | Plain actions | Flagged actions | Plain warnings | Flagged warnings |
| --- | ---: | ---: | ---: | ---: |
| PostgreSQL demo | 236 | 0 | 0 | 0 |
| PostgreSQL buh | 395 | 0 | 8 | 1 |
| PostgreSQL unf | 356 | 0 | 19 | 16 |
| SQL Server demo | 12 | 0 | 0 | 0 |

PostgreSQL issued 843 ANALYZE requests and 144 CREATE STATISTICS requests.
SQL Server issued 11 CREATE STATISTICS requests and one UPDATE STATISTICS.
All 44 warnings concerned PostgreSQL joint keys wider than eight columns.
The second command issued no further maintenance across all 1,672 compiled
batches. Separate demo controls reversed the order and verified reuse.
The empty PostgreSQL control register had no distribution after ANALYZE.

For the unf line 218 control, retaining one, two and four dimensions yielded
186, 1,824 and 1,887 groups. Logical estimates matched all three after
collection. Previously the last two estimates were both 3,747. The attached
estimate remained 200 in each case. The recorder and record controls
estimated and returned 620 and 660 rows respectively.

## Replay limits

Use the [reproduction instructions](root-results.md#reproduction) on
isolated copies where persistent statistics changes are permitted. Set
PLAN_RUN=16 and PLAN_BASELINE=15 for the report when these ledgers are
available. The ignored demo_collect_statistics and unf_movement_groups
controls also persist statistics. Controls and earlier queries can populate
statistics before later measurements. These were mutable deployments
without frozen snapshots. The observed change includes estimator changes,
new catalog objects and refreshed distributions. A warm replay cannot
reconstruct the initial maintenance counts.
