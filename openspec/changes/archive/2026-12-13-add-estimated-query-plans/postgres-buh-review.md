# postgres-buh statement review

[Metrics and paired deltas](postgres-buh-quality.json) · [Evaluation](quality-results.md)

The tables rank positive Q-error. Ties are retained to ten places.
Statement 0 is the main query. Larger ordinals identify section reads.
Diagnoses locate errors in the observed plan or the estimate basis.
They do not establish the optimizer’s internal reasoning.

## Logical estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 449 | 0 | 2116 | 2168 | 1.0245746692 | Observed value frequency |
| 509 | 0 | 47 | 48 | 1.0212765957 | Uniform distinct-count selectivity |
| 590 | 0 | 715 | 726 | 1.0153846154 | Base table cardinality |
| 558 | 0 | 2769.00009441 | 2769 | 1.0000000341 | Fractional statistics, relative error below 0.0001% |
| 568 | 0 | 2.0000000149 | 2 | 1.0000000075 | Fractional statistics, relative error below 0.0001% |
| 636 | 0 | 29 | 29 | 1 | Exact match |
| 634 | 0 | 1 | 1 | 1 | Exact match |
| 624 | 0 | 7 | 7 | 1 | Exact match |
| 622 | 0 | 1 | 1 | 1 | Exact match |
| 616 | 0 | 1 | 1 | 1 | Exact match |

## Native and attached estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 352 | 0 | 3 | 1 | 3 | Union includes estimated rows on two empty branches |
| 390 | 0 | 5399 | 13088 | 2.4241526209 | Balance grouping and nonzero sum selection |
| 509 | 0 | 47 | 48 | 1.0212765957 | Distinct-count selectivity |
| 590 | 0 | 715 | 726 | 1.0153846154 | Table cardinality |
| 449 | 0 | 2194 | 2168 | 1.0119926199 | Value frequency |
| 636 | 0 | 29 | 29 | 1 | Exact match |
| 634 | 0 | 1 | 1 | 1 | Exact match |
| 624 | 0 | 7 | 7 | 1 | Exact match |
| 622 | 0 | 1 | 1 | 1 | Exact match |
| 616 | 0 | 1 | 1 | 1 | Exact match |
