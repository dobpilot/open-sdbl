# Outer joins on compound references

[Run 20](reference-results.json) compares both console modes with
[run 19](predicate-results.md) on the same four deployments. Every
statement with a measured result retained the same SQL fingerprint and
actual row count. The comparison uses statement roots, including nested
sections, rather than counting a batch as a single prediction.

| Deployment | Measured | Logical known before → after | Known nonempty before → after |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 275 → 295 | 120 → 140 of 182 |
| PostgreSQL buh | 571 | 369 → 369 | 167 → 167 of 171 |
| PostgreSQL unf | 604 | 393 → 393 | 215 → 215 of 239 |
| SQL Server demo | 30 | 21 → 21 | 18 → 18 of 25 |

All 20 additional predictions were on nonempty results and agreed with
execution. PostgreSQL demo lines 119, 143, 147–155, 225, 232 and 356–362
include several variants of the same lookup. Count these as corpus
observations, not independent samples of new query families. In 18 cases
the root inherited the lookup estimate. Two more gained an estimate for a
subsequent filter. Line 96 still has unknown preserved input size, so
the assumption alone does not produce a row count.

Coverage rose from 1,058 to 1,078 of 1,606 measured roots. Of the 528
remaining unknowns, 77 had nonempty results. No previous numeric estimate
changed or disappeared. Attached estimates matched the independent native
reader on all 1,606 measured roots and stayed unchanged from run 19.
Neither mode issued statistics maintenance. Each reported 17 warnings
for PostgreSQL joint keys wider than eight columns.

## Why line 147 changed

The base catalog returned three rows. Both left joins compare a stored
identifier to a fixed reference and constrain a table number. The unique
indexes on the lookup tables also require a value discriminator that the
SQL does not constrain. Neither index proves a single match. In the
observed PostgreSQL statistics the two identifier columns have no NULLs
and estimated distinct counts of 12 and 29, equal to their respective
base populations. The new statistical rule predicts three rows after
both joins. The provider also estimated three, and execution returned
three. Sampled statistics can miss duplicate identifiers.

The offline fixture compiles both operand orders for PostgreSQL and
SQL Server. Synthetic tests cover right joins, missing and nullable
columns, duplicates, partial keys and downstream singleton propagation.
The small SQL Server sample does not establish a live accuracy gain
for this family.

## Replay

Follow the [matrix instructions](root-results.md#reproduction) on authorized
copies. The harness can persist statistics and executes the reference
reads separately. For a single-case check on PostgreSQL demo, set
PLAN_LINE=147 with a separate run number. Omit PLAN_LINE for the matrix.
The local paired report was generated with

```sh
PLAN_RUN=20 PLAN_BASELINE=19 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```
