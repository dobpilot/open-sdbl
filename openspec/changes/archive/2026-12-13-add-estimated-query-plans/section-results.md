# Nested tabular sections

[Run 21](section-results.json) compares both console modes with
[run 20](reference-results.md) across 2,108 provider and query pairs.
The unit of measurement is a statement root, including separately executed
section reads. Of 1,606 measured roots, 30 were nested.

| Deployment | Measured | Logical known before → after | Known nonempty before → after |
| --- | ---: | ---: | ---: |
| PostgreSQL demo | 401 | 295 → 309 | 140 → 154 of 182 |
| PostgreSQL buh | 571 | 369 → 369 | 167 → 167 of 171 |
| PostgreSQL unf | 604 | 393 → 393 | 215 → 215 of 239 |
| SQL Server demo | 30 | 21 → 22 | 18 → 19 of 25 |

Logical coverage rose from 1,078 to 1,093 roots. Of 513 unknowns, 62
had nonempty results. No previous numeric estimate changed or disappeared.
All 15 additional estimates matched execution at statement 1 on PostgreSQL
demo lines 94, 101, 102, 190, 200, 203, 205, 215, 229, 262, 263, 268, 313
and 354 and SQL Server demo line 127. SQL Server contributed only one
measured section. These observations give limited evidence for that engine.

Both the attached root estimates and the physical operator comparisons
agreed with independent plan readers for all 1,606 roots. This measures
decoding fidelity. The estimates can still differ from execution.
Neither mode performed statistics maintenance in this run. Each reported
one statistics warning on buh and 16 on unf.

## Separate limited-owner regression

A PostgreSQL demo control derived from line 203 selected six owners and
65 lines. Both estimates were 65. Ordering by the unique owner reference
and limiting the selection to one owner originally still returned all 65
lines. The key subquery had lost its limit. After the fix it returned
four lines. The test checks each owner key and counts the matching lines
in the full read independently. The logical count remains unknown for
this subset. PostgreSQL predicted 11 lines.

Offline tests check ordered and unordered owner selections with and
without limits in both SQL dialects. Replaying both demo workloads after
the compiler fix produced byte-identical JSONL files to run 21. Neither
buh nor unf had measured nested roots. The control is outside the paired
scores.

## Replay

Follow the [matrix instructions](root-results.md#reproduction) on authorized
copies. The harness executes reference queries and can persist statistics.
With both runs available, generate the paired report and run the separate
control with the PostgreSQL demo connection environment.

```sh
PLAN_RUN=21 PLAN_BASELINE=20 cargo test --offline --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
PLAN_ENGINE=postgres PLAN_CORPUS=demo cargo test --release --offline --locked -p open-sdbl-cli --bin open-sdbl demo_section_owners -- --ignored --nocapture
```
