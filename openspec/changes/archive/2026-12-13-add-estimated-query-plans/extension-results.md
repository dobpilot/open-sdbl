# Ordinary reads of tables with extensions

[Run 23](extension-results.json) compares both console modes with
[run 21](section-results.md) on the same 2,108 provider and query pairs.
Run 22 was a two-deployment control for nested sections. Each measured
statement root counts once, including separately executed section reads.

| Deployment | Measured | Logical known before → after | Known nonempty before → after |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 309 → 325 | 154 → 161 of 182 |
| PostgreSQL buh | 571 | 369 → 369 | 167 → 167 of 171 |
| PostgreSQL unf | 604 | 393 → 393 | 215 → 215 of 239 |
| SQL Server demo | 30 | 22 → 25 | 19 → 22 of 25 |

Logical coverage rose from 1,093 to 1,112 of 1,606 measured roots and
from 555 to 565 of 617 nonempty roots (91.57%). No existing numeric
logical estimate changed or disappeared. All 1,606 attached estimates
agreed with independent plan readers. This checks decoding accuracy
separately from prediction error.

The compiler identifies an ordinary base and extension UNION ALL. For
each table the estimator applies the session equalities declared there,
then adds the branch counts. Correlated separators can violate the
independence assumption. A wrapping access restriction disables this
rule. No uniqueness claim crosses the union boundary.

## Comparison with execution

All 19 additional measured estimates matched execution. Seven nonempty
PostgreSQL demo roots came from lines 2, 41, 142, 181, 236, 252 and 297.
Nine empty roots came from lines 21, 184, 316, 346, 367, 368 and 371–373.
They include downstream propagation through unions and filters. SQL Server
demo contributed three nonempty cases on lines 2, 236 and 252. Lines 2
and 252 read the same object. SQL Server results with no runtime count
are excluded from the accuracy comparison.

| Deployment and line | Logical | Optimizer before | Optimizer after | Actual |
| --- | ---: | ---: | ---: | ---: |
| PostgreSQL demo 41 | 30 | 2 | 31 | 30 |
| PostgreSQL demo 142, main | 3 | 2 | 4 | 3 |
| PostgreSQL demo 142, section | unknown | 2 | 3 | 0 |
| PostgreSQL demo 181 | 13 | 2 | 14 | 13 |
| PostgreSQL demo 236 | 39 | 2 | 40 | 39 |
| PostgreSQL demo 297 | 5 | 2 | 6 | 5 |
| PostgreSQL demo 320 | unknown | 2 | 9 | 8 |
| SQL Server demo 236 | 47 | 48 | 48 | 47 |

The attached estimates in this table are the optimizer's own predictions.
The six changed positive cases improved in multiplicative error. The
empty section on line 142 worsened in absolute error from two to three
rows. Zero results have no positive Q-error and are tracked separately.
The observations do not establish that automatic maintenance always helps.

## Maintenance replay

On PostgreSQL demo the plain command ran first and requested 24 ANALYZE
operations across 11 batches. The following flagged commands requested
none. Repeating all 382 batches as run 24 on that deployment produced
zero maintenance requests in either mode. All ledger fields except
maintenance counts matched run 23. The two commands share the persisted
catalog, so this is a warm replay.

No other deployment requested maintenance. The eight-column limit
on joint statistics produced one warning per mode on PostgreSQL buh
and 16 per mode on PostgreSQL unf.

## Reproduction

Follow the [matrix instructions](root-results.md#reproduction) on authorized
copies. Reference reads execute compiled queries and both modes can persist
statistics. For the replay use a fresh run number with PostgreSQL demo.
With the paired ledgers available, generate the report using

```sh
PLAN_RUN=23 PLAN_BASELINE=21 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```
