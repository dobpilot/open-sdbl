# Explain quality release evidence

Runs 35 and 36 verified the reviewed baseline from runs 31 and 32
on the four existing approved databases. The final script passed
both provider controls, all eight captures and the release gate. Each
deployment produced two byte-identical JSONL ledgers, including all
diagnostics and hashes of the rendered output. The database checks
detected no drift. The [sanitized baseline](../../../../crates/open-sdbl-plan/tests/fixtures/quality/)
contains a row for every provider and input, including failures.
Each linked review gives the ten largest positive errors per reader and
a diagnosis. Its JSON companion includes the build, environment, grouped
metrics, failure inventory and paired deltas.

| Deployment | Cases | SQL batches | Statements | Measured roots | Known logical | Known nonempty | Logical / native Q95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [PostgreSQL demo](postgres-demo-review.md) | 382 | 373 | 402 | 401 | 330 | 166 / 182 | 1 / 2 |
| [PostgreSQL buh](postgres-buh-review.md) | 636 | 592 | 592 | 571 | 373 | 170 / 171 | 1 / 1 |
| [PostgreSQL unf](postgres-unf-review.md) | 708 | 652 | 652 | 604 | 411 | 227 / 239 | 1 / 2.015 |
| [SQL Server demo](mssql-demo-review.md) | 382 | 55 | 56 | 30 | 25 | 22 / 25 | 1 / 1.0213 |
| Total | 2,108 | 1,672 | 1,702 | 1,606 | 1,139 | 585 / 617 | |

## Reading the results

The logical estimate covered 70.92% of measured statements and 94.81%
of nonempty results. On the 585 positive pairs, logical Q-error was
smaller in 30 cases, equal in 545 and larger in 10. The two repeated
runs yielded no changes to any paired Q-error. Q95 is calculated on
positive pairs for each reader. The denominators differ. Scalar
aggregates and simple limits contribute many ties.

Of 989 empty results the logical model predicted zero for 550, predicted
a positive number for four and left 435 unknown. The four misses are
buh 514 (uniformity), buh 627 and unf 680 (independence), and unf 252
(a limit over an overestimated input). The optimizer predicted zero for
240 and a positive number for 749. Neither reader predicted zero for a
nonempty result. The largest positive native error occurred on unf 173
with 200 estimated groups and one emitted row. The largest logical error
was 83 estimated and 88 observed rows on demo 250.

## Inventory and exclusions

The PostgreSQL 18.6 deployments matched all 2,044 demo, 5,503 buh and
5,197 unf fixture table identities. SQL Server 15.0.2000.5 at compatibility
150 shared only 526 of the 2,044 demo identities. The user restricted
SQL Server to this database. The result describes this deployment alone.
No cross-engine score is inferred from the different populations.

* PostgreSQL demo had two unknown objects and seven unsupported cases.
  One generated statement had an undefined function.
* PostgreSQL buh had 34 compiler diagnostics, ten SQL-free batches and
  21 statement errors. PostgreSQL unf had 46 diagnostics, ten SQL-free
  batches and 48 statement errors. The two deployments accounted for
  40 undefined-column errors. The reports enumerate all SQLSTATEs.
* SQL Server demo had 300 unknown objects, 12 unknown fields and 15
  unsupported cases. Of 56 statements, 14 returned 4145, one returned
  8133 and 11 lacked a runtime plan. Those 11 estimated XML envelopes
  contained no RelOp. Their output is unavailable, never counted as zero.
* All 35 fixture-gap records were attempted, yielding 36 provider cases.
  The demo record produced an unknown object on PostgreSQL and an unknown
  field on SQL Server. The 14 buh cases produced nine syntax errors, two
  unsupported features, two unknown objects and one unknown field. The
  20 unf cases produced ten unknown objects, four unknown fields, three
  syntax errors and three unsupported features.

## Command and reader checks

The runner uses the REPL command parser and batch dispatcher with typed
corpus values and presentation plans. It recompiles both forms, compares
temporary tables, topology and statement digests, and checks logical
labels, rows, physical attachments and fallback messages. The test
observer at both driver boundaries rejected ordinary reads of generated
statements. It saw 10,141 catalog reads per mode, zero native requests
in plain mode and 1,702 in flagged mode. The 96 unavailable plans stayed
in the denominator. The 20 SQL-free batches also exercised both commands.
The 416 compilation diagnostics precede display. The CLI and reference
connections are distinct. SQL Server used the authorized administrative
login with SHOWPLAN. Denied permissions are covered separately by the
session and terminal tests.

All 1,606 measured roots matched their independent native estimates.
All ordered trees agreed on operation, schema, table, alias, index,
predicate roles and estimated rows. Comparison to runtime also checks
branch and expression evidence. There were 9,535 physical nodes including
roots. We scored 4,238 single-call intermediate outputs, quarantined
641 for possible early termination and excluded 840 ambiguous identities,
2,156 skipped operators, 49 repeated operators and five missing counters.
The physical totals and logical stage observations are separate. Only 18
of 110 direct scan attachments passed the logical early-stop screen.
Complex joins without a unique logical output remain physical evidence.
The hand-labelled attachment test includes six positives and 18 negatives
across both dialects, with no false positives or false negatives.
It does not establish general recall for arbitrary optimizer rewrites.

The reverse-order control used the first 12 cases per deployment under
run 31001. Independent smoke reads returned two and zero rows. The
reference deadline test interrupted a read-only transaction or an open
STATISTICS XML session, discarded the transport and verified reconnection.
Both complete runs used warm statistics with no maintenance. Each mode
reported one width warning on buh and five on unf. For cold acquisition
see [the collection controls](statistics-results.md).

## Reproduction and limits

Follow the [runner setup](plan-quality.md#release-checks-and-reproducibility).
Use fresh run numbers on each replay. To regenerate the final pair
on a workspace without local ledgers, set PLAN_RUN=35 for the first
run and PLAN_RUN=36 for the second using the [four connection settings](root-results.md#reproduction).
The following commands run the offline inventory, one target per invocation,
then the final comparison across all targets.

```sh
cargo test --release --locked -p open-sdbl-cli --bin open-sdbl plan_corpus -- --include-ignored
PLAN_REVERSE=1 PLAN_LIMIT=12 PLAN_RUN=31001 cargo test --release --locked -p open-sdbl-cli --bin open-sdbl paired_roots -- --ignored
PLAN_RUN=35 cargo test --release --locked -p open-sdbl-cli --bin open-sdbl paired_roots -- --ignored
PLAN_RUN=36 cargo test --release --locked -p open-sdbl-cli --bin open-sdbl paired_roots -- --ignored
PLAN_GATE=1 PLAN_RUN=36 PLAN_BASELINE=35 cargo test --locked -p open-sdbl-plan --test quality report -- --ignored --nocapture
```

The operator chose change detection on existing databases. PostgreSQL
uses relation identities, row modification counters, statistics times and
catalog digests. SQL Server uses rowversion, partition and index usage
counters, schema and statistics checksums. These indicators and output
digests cannot prove that no transient write occurred. No database was
cloned or restored. The source-grouped holdout contains 483 provider
cases and 373 measured roots. Earlier exploratory runs already used the
whole corpus, so this split is suitable for future confirmation only.


## Verification record

Run 33 exposed a test-harness error at SQL Server demo line 17. The
terminal checker expected a physical tree for an empty XML envelope.
The minimized regression now requires an explicit fallback for that
statement and preserves the following statement's plan. The interrupted
matrix was excluded. The corrected SQL Server replay and runs 35 and 36
matched the baseline. Both release consoles also passed piped and PTY
checks for cancellation, invalid options and a subsequent ordinary read.

The final release workspace passed 1,603 tests with 55 opt-in tests
ignored by the ordinary command. The debug workspace passed 1,602
before the last regression was added. The updated debug CLI suite
passed all 89 non-ignored tests. Formatting, Clippy and rustdoc with
warnings denied, and strict validation of all eleven OpenSpec items
passed. The scheduled job is opt-in. The local run exercised its script
without changing any remote runner or repository settings.
