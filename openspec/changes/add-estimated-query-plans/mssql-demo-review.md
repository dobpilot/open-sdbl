# mssql-demo statement review

[Metrics and paired deltas](mssql-demo-quality.json) · [Evaluation](quality-results.md)

The tables rank positive Q-error. Ties are retained to ten places.
Statement 0 is the main query. Larger ordinals identify section reads.
Diagnoses locate errors in the observed plan or the estimate basis.
They do not establish the optimizer’s internal reasoning.

## Logical estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 382 | 0 | 1 | 1 | 1 | Exact match |
| 375 | 0 | 14 | 14 | 1 | Exact match |
| 341 | 0 | 31 | 31 | 1 | Exact match |
| 330 | 0 | 110 | 110 | 1 | Exact match |
| 328 | 0 | 3 | 3 | 1 | Exact match |
| 252 | 0 | 1494 | 1494 | 1 | Exact match |
| 236 | 0 | 47 | 47 | 1 | Exact match |
| 220 | 0 | 5 | 5 | 1 | Exact match |
| 209 | 0 | 1 | 1 | 1 | Exact match |
| 208 | 0 | 20 | 20 | 1 | Exact match |

## Native and attached estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 236 | 0 | 48 | 47 | 1.0212765957 | Concatenation adds one estimated row on an empty seek |
| 171 | 0 | 52752 | 51653 | 1.0212765957 | Join propagates 48 vs 47 rows from a concatenation |
| 252 | 0 | 1495 | 1494 | 1.000669344 | Concatenation adds one estimated row on an empty index scan |
| 2 | 0 | 1495 | 1494 | 1.000669344 | Concatenation adds one estimated row on an empty clustered scan |
| 382 | 0 | 1 | 1 | 1 | Exact match |
| 375 | 0 | 14 | 14 | 1 | Exact match |
| 341 | 0 | 31 | 31 | 1 | Exact match |
| 330 | 0 | 110 | 110 | 1 | Exact match |
| 328 | 0 | 3 | 3 | 1 | Exact match |
| 249 | 0 | 65 | 65 | 1 | Exact match |
