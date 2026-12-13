# Metadata reference constants

[Run 26](value-results.json) compares both console modes with
[run 25](flag-results.md) on the same 2,108 provider and query pairs.
The unit is one measured statement root. A batch can include a separate
section read. Estimates with no measured execution are excluded.

| Deployment | Measured | Logical known before → after | Known nonempty before → after |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 328 → 328 | 164 → 164 of 182 |
| PostgreSQL buh | 571 | 372 → 373 | 170 → 170 of 171 |
| PostgreSQL unf | 604 | 397 → 407 | 219 → 223 of 239 |
| SQL Server demo | 30 | 25 → 25 | 22 → 22 of 25 |

Logical coverage rose from 1,122 to 1,133 of 1,606 measured roots and
from 575 to 579 of 617 nonempty roots (93.84%). No previous numeric
logical prediction changed or disappeared. All 1,606 attached estimates
agreed with independent plan readers. SQL Server demo reproduced its
previous ledger byte for byte, so this run establishes no live gain there.

Ten of the eleven new predictions matched execution. The logical estimate
correctly predicted empty results on buh 433 and unf 233, 237, 240, 249
and 250. Both modes correctly predicted one row on unf 236, 238, 239 and
241. On unf 252 both predicted one row but execution returned zero. The
final statement combines a specific enumeration type with a negative
predefined flag. A joint distinct count does not establish whether that
particular pair occurs. The zero result is excluded from positive Q-error.
Across 579 positive pairs, logical Q-error was lower in 29 cases, equal
in 540 and higher in 10.

The plain command requested eight CREATE STATISTICS and eight ANALYZE
operations across PostgreSQL demo, buh and unf. The following flagged
calls required no further maintenance. Each mode reported one warning
on buh and 16 on unf for joint statistics above eight columns.

## Unlimited controls on PostgreSQL UNF

The pinned queries below use TOP 1. Four return one row, so an exact
prediction at the root says very little about filter selectivity. The
separate live control removes the limit from each pinned statement and
preserves the remaining clauses and bindings. It compares both console
modes against an independent execution of the unlimited query.

| Corpus line | Logical | Optimizer | Actual |
| --- | ---: | ---: | ---: |
| 233 | 0 | 1 | 0 |
| 236 | 56638.99938785999 | 56639 | 56639 |
| 237 | 0 | 1 | 0 |
| 238 | 115.00000001561779 | 115 | 116 |
| 239 | 6 | 6 | 6 |
| 240 | 0 | 1 | 0 |
| 241 | 20.00000106 | 20 | 20 |

The logical prediction matched six of seven results after rounding.
Both estimators missed one row for the nonempty series reference on
line 238. All three empty results received a logical estimate of zero.
The fixture test checks the empty cases and a maximum absolute error of
one row on these specific inputs. The controls are outside the paired
corpus scores.

## Scope and reproduction

The compiler resolves empty references and enumeration members to fixed
identifiers in physical 1C byte order. The analyzer uses the same bytes
to query column distributions. Offline tests cover both dialects, both
operand orders, Russian and English spellings, composite fields and
predefined catalog elements that need a separate lookup.

Follow the [matrix instructions](root-results.md#reproduction) on authorized
copies. Reference reads execute compiled queries and either console mode
can persist statistics. Use the PostgreSQL UNF connection environment
for the control and both complete sets of ledgers for the paired report.

```sh
PLAN_ENGINE=postgres PLAN_CORPUS=unf cargo test --release --offline --locked -p open-sdbl-cli --bin open-sdbl unf_metadata_values -- --ignored --nocapture
PLAN_RUN=26 PLAN_BASELINE=25 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```
