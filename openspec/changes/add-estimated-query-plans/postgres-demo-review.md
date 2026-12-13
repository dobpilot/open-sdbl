# postgres-demo statement review

[Metrics and paired deltas](postgres-demo-quality.json) · [Evaluation](quality-results.md)

The tables rank positive Q-error. Ties are retained to ten places.
Statement 0 is the main query. Larger ordinals identify section reads.
Diagnoses locate errors in the observed plan or the estimate basis.
They do not establish the optimizer’s internal reasoning.

## Logical estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 250 | 0 | 83 | 88 | 1.0602409639 | Uniform join-key assumption |
| 249 | 0 | 40.9999989 | 41 | 1.0000000268 | Fractional statistics, relative error below 0.0001% |
| 314 | 0 | 53.9999999 | 54 | 1.0000000019 | Fractional statistics, relative error below 0.0001% |
| 120 | 0 | 53.9999999 | 54 | 1.0000000019 | Fractional statistics, relative error below 0.0001% |
| 39 | 0 | 53.9999999 | 54 | 1.0000000019 | Fractional statistics, relative error below 0.0001% |
| 382 | 0 | 1 | 1 | 1 | Exact match |
| 379 | 0 | 88 | 88 | 1 | Exact match |
| 375 | 0 | 57 | 57 | 1 | Exact match |
| 374 | 0 | 22 | 22 | 1 | Exact match |
| 370 | 0 | 1 | 1 | 1 | Exact match |

## Native and attached estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 250 | 0 | 1156 | 88 | 13.136363636 | Join fan-out overestimated after a 124 vs 88 input error |
| 112 | 0 | 2 | 20 | 10 | Underestimate already present at the hash join and propagated by the sort |
| 96 | 0 | 2 | 20 | 10 | Join selectivity, inputs of 20 and 19 were estimated correctly |
| 256 | 0 | 7232 | 776 | 9.3195876289 | Join fan-out, both input counts match |
| 262 | 1 | 3 | 17 | 5.6666666667 | 17 section rows for 3 owners |
| 205 | 1 | 7 | 31 | 4.4285714286 | 31 section rows for 7 owners |
| 102 | 1 | 5 | 18 | 3.6 | 18 section rows for 5 owners |
| 313 | 1 | 11 | 27 | 2.4545454545 | 27 section rows for 11 owners |
| 283 | 0 | 63 | 31 | 2.0322580645 | Branch overestimate already visible at the scan before the join |
| 353 | 0 | 21 | 42 | 2 | Join selectivity, both scans emit 42 as estimated |
