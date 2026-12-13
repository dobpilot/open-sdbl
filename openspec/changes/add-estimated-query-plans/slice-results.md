# Outer joins to first and last register slices

[Run 28](slice-results.json) compares both console modes with
[run 26](value-results.md) on the same 2,108 provider and query pairs.
A measured root corresponds to one statement, including separately
executed section reads. The two additional estimates come from the same
register and should be treated as related observations.

| Deployment | Measured | Logical known before → after | Known nonempty before → after |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 328 → 330 | 164 → 166 of 182 |
| PostgreSQL buh | 571 | 373 → 373 | 170 → 170 of 171 |
| PostgreSQL unf | 604 | 407 → 407 | 223 → 223 of 239 |
| SQL Server demo | 30 | 25 → 25 | 22 → 22 of 25 |

Logical coverage rose from 1,133 to 1,135 of 1,606 measured roots and
from 579 to 581 of 617 nonempty roots (94.17%). The SQL Server demo
ledger matched run 26 byte for byte. Offline compilation exercises
both dialects. The live SQL Server sample does not establish a gain.

No previous numeric logical prediction changed or disappeared. Across
581 positive pairs, logical Q-error was lower in 29 cases, equal in 542
and higher in 10. All 1,606 attached root estimates agreed with the
independent readers.

## Evidence and controls

| PostgreSQL control | Slice rows | Logical join | Optimizer join | Actual join |
| --- | ---: | ---: | ---: | ---: |
| demo 116, latest without a time bound | 0 | 30 | 30 | 30 |
| demo 199, latest at a date | 0 | 30 | 30 | 30 |
| unf minimum wage register, first | 1 | 28 | 28 | 28 |
| unf minimum wage register, last | 1 | 28 | 28 | 28 |

The two demo plans read an empty register. Their unique index keys
include recorder and line columns, so those indexes alone cannot rule
out equal periods within a partition. Both commands label the estimate
as an empty slice. The two UNF controls separately execute the base,
the slice and a left join with an unconditional match. Any tie would
multiply the 28 base rows. Both joins used the enforced single-match
rule. These controls are outside the paired scores. They do not measure
the standalone bounded slice in UNF line 590.

Offline tests cover a conditional index, an unbound dimension, a nullable
period with no observed nulls, a key with an extra member and repeated
periods. Matching distinct counts can justify a labeled estimate. The
test for a subsequent join checks that only an enforced bound can carry
a singleton guarantee forward.

## Acquisition and replay

Run 27 requested six CREATE STATISTICS and six ANALYZE operations across
PostgreSQL demo, buh and unf. Run 28 added explicit empty-slice labeling
and skipped optional rank statistics where an enforced key was sufficient.
Neither command requested additional maintenance in run 28. Each mode
reported one warning on buh and 16 on unf for joint statistics above
eight columns. The deployments share persisted statistics between runs. This sequence
does not measure cold acquisition cost for the final code.

Follow the [matrix instructions](root-results.md#reproduction) on authorized
copies. Reference reads execute compiled queries and either console mode
can persist statistics. Select the corresponding PostgreSQL connection
environment for each control.

```sh
PLAN_ENGINE=postgres PLAN_CORPUS=demo cargo test --release --offline --locked -p open-sdbl-cli --bin open-sdbl demo_slice_lookup -- --ignored --nocapture
PLAN_ENGINE=postgres PLAN_CORPUS=unf cargo test --release --offline --locked -p open-sdbl-cli --bin open-sdbl unf_slice_lookup -- --ignored --nocapture
PLAN_RUN=28 PLAN_BASELINE=26 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```
