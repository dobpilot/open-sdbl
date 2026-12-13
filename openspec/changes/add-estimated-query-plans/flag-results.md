# Computed catalog flags on PostgreSQL

[Run 25](flag-results.json) compares both console modes with
[run 23](extension-results.md) on the same 2,108 provider and query pairs.
Run 24 repeated PostgreSQL demo after extension statistics collection.
A measured root corresponds to one statement, including separately executed
section reads. Missing runtime counts cannot contribute to accuracy scores.

## Logical estimates

A folder test uses the opposite value of the stored item flag. The
predefined flag compares the stored identity with the empty identifier.
The positive test excludes both empty identifiers and SQL NULL. Direct
named fields take precedence over computed flags. The analyzer leaves
SQL Server CASE expressions outside this rule because their ELSE branch
also handles NULL inputs. Both SQL dialects retain their original rendering.

| Deployment | Measured | Logical known before → after | Known nonempty before → after |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 325 → 328 | 161 → 164 of 182 |
| PostgreSQL buh | 571 | 369 → 372 | 167 → 170 of 171 |
| PostgreSQL unf | 604 | 393 → 397 | 215 → 219 of 239 |
| SQL Server demo | 30 | 25 → 25 | 22 → 22 of 25 |

Logical coverage rose from 1,112 to 1,122 of 1,606 measured roots and
from 565 to 575 of 617 nonempty roots (93.19%). No existing numeric
estimate changed or disappeared. All 1,606 attached root estimates agreed
with independent readers. SQL Server demo reproduced the run 23 ledger
byte for byte.

| New PostgreSQL predictions by corpus line | Logical | Optimizer | Actual |
| --- | ---: | ---: | ---: |
| demo 39, 120, 314 | 53.9999999 | 54 | 54 |
| buh 496 | 2 | 2 | 2 |
| buh 509, unf 584 | 47 | 47 | 48 |
| buh 535 | 6 | 6 | 6 |
| unf 548 | 9.999999840000001 | 10 | 10 |
| unf 606, 685 | 1 | 1 | 1 |

Four new predictions matched exactly and four more matched after rounding.
The two remaining cases tested predefined objects. Both estimates missed
one of 48 rows. Limits on buh 496 and unf 685 constrain the observed root
and cannot validate the full input cardinality. Across the 575 positive
pairs, logical Q-error was lower in 29 cases, equal in 536 and higher in
10. The comparison uses unrounded values, including the four tiny differences.

The plain command requested ANALYZE once each on buh 509 and unf 584.
The subsequent flagged calls reused the statistics. Each mode reported
one warning on buh and 16 on unf for joint statistics above eight columns.

## Independent PostgreSQL demo control

The separate control used the same catalog as demo line 39 without its
joins or section reads. Both commands produced identical logical estimates.
The optimizer column comes from the attached PostgreSQL plan. The actual
column comes from an independent execution of the compiled statement.

| Condition | Logical | Optimizer | Actual |
| --- | ---: | ---: | ---: |
| ЭтоГруппа | 6.999999856 | 7 | 7 |
| НЕ ЭтоГруппа | 53.9999999 | 54 | 54 |
| Предопределенный | 0 | 1 | 0 |
| НЕ Предопределенный | 61 | 61 | 61 |
| Предопределенный И НЕ Предопределенный | 0 | 1 | 0 |

The fixture has 61 objects and no predefined objects. Its folder and
item populations add up to 61. The offline tests separately cover nullable
inputs, a partially populated zero identifier, missing statistics and a
contradiction in both operand orders. Control observations do not increase
the measured corpus size.

## Replay

Follow the [matrix instructions](root-results.md#reproduction) on approved
copies. Reference reads execute compiled queries and either console mode
can persist statistics. Use the PostgreSQL demo connection for the control
and both complete sets of ledgers for the paired report.

```sh
PLAN_ENGINE=postgres PLAN_CORPUS=demo cargo test --release --offline --locked -p open-sdbl-cli --bin open-sdbl demo_computed_flags -- --ignored --nocapture
PLAN_RUN=25 PLAN_BASELINE=23 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```
