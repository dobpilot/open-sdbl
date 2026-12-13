# Boolean predicates and deep PostgreSQL plans

[Run 19](predicate-results.json) follows [run 16](statistics-results.md).
Run 16 populated missing statistics. Subsequent comparisons reuse those
catalogs. The reference harness executes generated reads on a separate
connection after observing both console modes.

All 2,108 provider and batch records matched byte for byte between
runs 18 and 19. Run 19 includes the additional common-conjunct and typed
Boolean checks exercised separately on demo. The deployments were
mutable. This repeatability does not establish immutable snapshots.

Against run 16 the harness verified the same workload, deployment metadata,
SQL fingerprints, failures and executed row counts. Neither mode issued
maintenance in runs 18 or 19. Each mode reported 17 warnings per run about
PostgreSQL joint keys wider than eight columns. For every measured root,
the attached estimate agreed with the independent native reader and the
ordered operator shape agreed with the execution plan.

## Coverage of logical estimates

| Deployment | Measured roots | Known before → after | Known nonempty before → after | Newly exact |
| --- | ---: | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 265 → 275 | 114 → 120 of 182 | 10 |
| PostgreSQL buh | 571 | 362 → 369 | 167 → 167 of 171 | 7 |
| PostgreSQL unf | 604 | 379 → 393 | 213 → 215 of 239 | 13 |
| SQL Server demo | 30 | 21 → 21 | 18 → 18 of 25 | 0 |

Of 1,606 measured roots, logical estimates covered 1,058 (65.9%).
The 31 newly covered results include 23 empty and eight nonempty outputs.
All previously known logical estimates stayed identical. The new estimate
for unf line 464 was 6,245 against 6,231 rows. Its basis assumes the
recorder determines the period. Treat this case separately from the
predicate fix. Statistics created later in the earlier run or in separate
controls can affect the measurements. The 548 remaining unknowns include
97 nonempty results. SQL Server still has a small sample because only 526
of 2,044 fixture identities match the live demo deployment.

The corpus supplies SQL NULL for unknown parameter bindings. To check
other bindings independently, the demo_boolean_guard control applied
an optional deletion flag alongside a mandatory exclusion of deleted
folders. With true, false and SQL NULL, logical estimates and separately
executed counts were 5, 0 and 0 respectively. This control is outside
the corpus totals.

## Provider evidence

On unf line 192, run 17 failed to parse a 1,468,537-byte PostgreSQL
runtime document. The JSON parser exhausted its default nesting budget
before the operator limit. The strict comparison requires identical
execution outcomes, so run 17 is excluded. A single-line replay and the
next full runs decoded the 239-operator plan. The native and attached
estimates were both two rows. Execution emitted zero. The test reader
and production decoder share a bounded JSON parser, with separate
operator traversal and interpretation.

For the 617 nonempty roots, provider Q-error improved in three cases,
stayed equal in 613 and worsened once. On unf line 142 the native
estimate changed from 605 to 698 against 438 actual rows. On unf
line 464 it improved from 200 to 316 against 6,231 rows. The remaining
change on an empty result was buh line 181, from 3,766 to 3,763.
Provider variation cannot be attributed to logical analysis on these
mutable copies. The JSON report records paired log changes separately
for logical, attached and native estimates.

## Replay

Follow the [matrix instructions](root-results.md#reproduction) on authorized
isolated copies. Use a fresh PLAN_RUN per matrix. For the published local
ledgers the report command was

```sh
PLAN_RUN=19 PLAN_BASELINE=16 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```

With the PostgreSQL unf connection settings, add PLAN_LINE=192 to
paired_roots and use a separate run number for diagnosis. This preserves
the original line number and produces an incomplete ledger, which cannot
satisfy the matrix report. For the Boolean control, use PostgreSQL demo
settings and run

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl demo_boolean_guard -- --ignored --nocapture
```
