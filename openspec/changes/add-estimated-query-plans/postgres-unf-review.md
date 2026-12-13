# postgres-unf statement review

[Metrics and paired deltas](postgres-unf-quality.json) · [Evaluation](quality-results.md)

The tables rank positive Q-error. Ties are retained to ten places.
Statement 0 is the main query. Larger ordinals identify section reads.
Diagnoses locate errors in the observed plan or the estimate basis.
They do not establish the optimizer’s internal reasoning.

## Logical estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 494 | 0 | 816 | 784 | 1.0408163265 | Recorder and dimension independence |
| 584 | 0 | 47 | 48 | 1.0212765957 | Uniform distinct-count selectivity |
| 523 | 0 | 4423 | 4390 | 1.0075170843 | Recorder and dimension independence |
| 665 | 0 | 1932 | 1933 | 1.0005175983 | Base table cardinality |
| 588 | 0 | 2.00000008 | 2 | 1.00000004 | Fractional statistics, relative error below 0.0001% |
| 548 | 0 | 9.99999984 | 10 | 1.000000016 | Fractional statistics, relative error below 0.0001% |
| 635 | 0 | 2410.99996461 | 2411 | 1.0000000147 | Fractional statistics, relative error below 0.0001% |
| 705 | 0 | 31 | 31 | 1 | Exact match |
| 698 | 0 | 100 | 100 | 1 | Exact match |
| 690 | 0 | 1 | 1 | 1 | Exact match |

## Native and attached estimates

| Line | Statement | Estimate | Actual | Q-error | Diagnosis |
| ---: | ---: | ---: | ---: | ---: | --- |
| 173 | 0 | 200 | 1 | 200 | Group cardinality collapses to one despite 172 input rows |
| 474 | 0 | 698 | 27 | 25.851851852 | Two aggregate levels over 69,836 rows. The first already emits only 27 |
| 464 | 0 | 623 | 6231 | 10.001605136 | Movement grouping undercount propagated through the join |
| 523 | 0 | 439 | 4390 | 10 | Movement grouping undercount propagated through the join |
| 218 | 0 | 200 | 1887 | 9.435 | Second aggregation estimates 200 despite a correct inner group count |
| 119 | 0 | 1731 | 8657 | 5.0011554015 | Inner grouping overestimates, outer grouping underestimates |
| 419 | 0 | 67 | 300 | 4.4776119403 | Outer grouping reduces the estimate from 256 to 67, executed 339 to 300 |
| 436 | 0 | 200 | 826 | 4.13 | Outer grouping estimates 200 after the correct inner estimate |
| 478 | 0 | 4 | 1 | 4 | Four inputs reduce to one group |
| 494 | 0 | 200 | 784 | 3.92 | Final grouping estimates 200 after window output of 784 |
