# Design

## Automatic statistics collection

Keep the catalog-only API available to readers. For compiled console
batches, derive column and joint requirements from resolved occurrences,
predicates, grouping keys and retained movement dimensions. Avoid crossing
alias or OR boundaries when combining equalities. Match grouping statistics
by their complete sorted key set before multiplying marginal estimates.

Read the catalog before scheduling work. Skip known empty tables, unknown
columns and complete evidence. For PostgreSQL reuse existing ndistinct
definitions or create missing sets of two to eight columns, then issue
one ANALYZE per affected table. For SQL Server inspect unfiltered keys and
STATS_DATE, reuse a joint key's leading histogram, populate empty objects
or create missing ones. Stable names and quoted catalog identifiers keep
generated maintenance independent of submitted SQL.

Use the current login outside explicit transactions. Each successful
statement can persist independently. Reload after maintenance before
analysis and optional provider planning. Report partial failures and
keep the previous snapshot on reload failure. No scheduled refresh or
statistics removal is implied. A table scan can increase explain latency
and change plans in other sessions.

## Entry point and unit of analysis

At an empty console prompt, enter `\explain` or `\explain --db-plan` on its own line, then enter an
ordinary semicolon-terminated SDBL batch. The mode applies once. Use the same
statement reader for multiline, pasted and piped input. Show a short prompt
when armed interactively. Cancelling or discarding input disarms the mode.
The flag requests a provider plan for this batch only. An unknown argument
prints usage and leaves the console in its ordinary input mode.

Share preparation and compilation with execution, including the snapshot,
backend version/year offset, parameters, user restrictions, separators and
presentation plans. For explain, pass a clone of the current
`TempTablesManager` to batch compilation. Identify the main result and each
projected tabular section by its label. With the flag, request plans for
`CompiledQuery.sql` and each `nested.sql`. A batch that only drops temporary definitions
has no SQL to plan. Deferred presentation lookups depend on result values and
are reported as runtime-only. A plan describes the submitted SQL including
any access checks. A row-dependent access decision still requires execution.

## Logical graph and row estimates

The compiler resolves sources once. Expose statement-local source occurrences,
1C object and field IDs, virtual-table parameters, predicate branches and
stage inputs from that resolution. Link emitted storage relations, aliases
and columns to their originating occurrence as SQL is generated. The current
`FieldUsageRequest` aggregates reads by field and role across a batch. Keep
that API and add stage-level information for explain callers.

Build the graph before consulting any physical plan. Keep source reads,
virtual tables, filters, joins, grouping and projected sections visible in
SDBL terms. Use the same logical nodes and edges in both command forms.
An estimate belongs to the rows emitted at a stage. Track its origin and
preserve zero, fractional and unknown estimates.

Acquire row counts, distinct counts, frequent-value and histogram information
where visible. PostgreSQL sources include `pg_class` and `pg_stats`. On SQL
Server use partition row counts for the heap or clustered storage and the
available statistics for the relevant keys (including histogram and density
information from `DBCC SHOW_STATISTICS`). Read existing statistics within
session limits. [PostgreSQL pg_stats](https://www.postgresql.org/docs/13/view-pg-stats.html) · [SQL Server statistics](https://learn.microsoft.com/en-us/sql/t-sql/database-console-commands/dbcc-show-statistics-transact-sql)

Estimate base reads from relation counts. For simple equality and range
filters use value frequencies or histogram bounds and the bound parameter
value; a uniform estimate using distinct counts is a labeled assumption.
Propagate counts through row-preserving projections and sorts. Use distinct
key counts for supported equijoins and groupings, respecting join type and
input bounds. For conjunctions prefer evidence for the combination; label
any independence assumption. If the required inputs or virtual-table
expansion do not support an estimate, display unknown for that stage.

### Truth tests in filters and joins

For a bound Boolean parameter or supported literal, retain the original
operand label and the SQL truth value after direct negation. PostgreSQL
SQL NULL is a known third value. An absent binding remains a compilation
diagnostic. SQL Server has no standalone NULL predicate, so the analyzer
keeps such expressions opaque there.

Drop a disjunction with a true alternative before enumerating branches.
This keeps any mandatory conjuncts, including session filters. Reject
branches containing false or SQL NULL in predicate position and ignore
true residuals. Apply the same rules to matching pairs before adding
unmatched outer rows. Only infer contradictory Boolean equalities from
canonical literals on a catalog-confirmed Boolean column.

## Ownership and acquisition

- `open-sdbl-db` owns the async acquisition of statistics, index facts and,
  only on request, a bounded plan document. Use the active connection,
  permissions, timeouts and cancellation policy. Keep catalog requests outside
  SQL Server's Showplan mode.
- `open-sdbl-plan` is a library with a deterministic API taking compiler
  stage information, resolved metadata, catalog facts and statistics. A
  separate enrichment step accepts a provider plan. Use `serde_json` for JSON
  and `roxmltree` for namespace-aware XML. Both already occur in the workspace
  lockfile. Bound document size, node count and nesting, including rendering
  depth. The crate can depend on the core's metadata types.
- The CLI calls both libraries and renders the graph. The core library keeps
  its current dependency-free and I/O-free contract.

With `--db-plan`, PostgreSQL uses `EXPLAIN (VERBOSE, FORMAT JSON)` with costs enabled and
execution analysis off. SQL Server uses three separate batches on the same
connection: `SET SHOWPLAN_XML ON`, the compiled SELECT, and
`SET SHOWPLAN_XML OFF`. Consume the response before cleanup. On failure,
timeout or cancellation, restore the session only when the protocol state
permits verified cleanup. Otherwise invalidate it before another command
can run. Use the server's estimates, which already account for available
statistics and optimizer assumptions. [PostgreSQL EXPLAIN](https://www.postgresql.org/docs/13/using-explain.html) · [SQL Server SHOWPLAN_XML](https://learn.microsoft.com/en-us/sql/t-sql/statements/set-showplan-xml-transact-sql)

## Structural cardinality bounds

Record an ungrouped register sum at the point where the renderer has
selected the final dimensions and periodic splits. Emit the expanded
source followed by a scalar aggregate. Keep the underlying storage
cardinality unknown unless separate evidence supports it. A filter
outside the sum can still eliminate its single row.

Track structural multiplicity separately from statistical row estimates.
A constant, scalar aggregate or limit of at most one cannot multiply the
preserved side of a left or right join. For a direct lookup, require every
column of a usable unconditional unique index to be fixed on the input or
bound by direct conjunctive equality to a different occurrence. A session
separator can supply a fixed column. Ignore included columns, filtered
indexes, deferred PostgreSQL uniqueness and comparisons that normalize
the stored key. A proven single match preserves the opposite input count
including unmatched rows. The rule does not establish how many rows match
or how selective a subsequent filter will be.

### Fixed and compound reference lookups

A simple equality joining a compound reference to a fixed reference
compares the identifier with the fixed field and the table number with
a constant. The compiler shares the renderer's operand classification
with stage analysis. The value tag is not compared. A unique index
requiring that additional tag cannot prove preservation from these two
comparisons alone.

When the nullable side is the compound reference, compare the measured
identifier distinct count with the positive base table cardinality.
Require zero observed NULLs and an input that still maps each output row
to a distinct base row. Selection can discard rows without multiplying
them. A match of the two counts suggests one row per identifier and
allows estimating the output of a left or right join from the preserved
side. This estimate carries no structural bound, even if it equals one.
It cannot estimate participation for an inner or full join. Missing or
stale statistics, duplicate identifiers and additional ON clauses limit
the applicability of this rule.

## Grouping over register movements

For unrestricted turnover and balance-and-turnover reads without a time
split, the compiler records the retained dimensions and the equality
values for activity and session separation. Each dimension retains its
physical components together. The catalog reader requests these columns
even when the final projection omits a mandatory filter. The expanded
source remains ineligible for direct table access attribution.

Estimate eligible rows by multiplying the base count by the observed or
uniform equality fractions, assuming independent filters. A measured
joint distinct count over the retained columns takes precedence. Remove
fixed columns and observed constants before looking for a narrower joint
count. Without joint evidence multiply distinct counts across dimensions,
including one group for observed NULLs, and cap by eligible rows. Reject
independent multiplication within a multi-component field when several
components vary. An empty eligible population produces zero groups.

When joint counts cover only subsets, prefer larger measured subsets,
breaking ties by sorted column names. A selected subset must cover each
participating dimension completely. Skip overlapping subsets and multiply
the remaining independent dimensions once. This greedy choice avoids
double counting but cannot recover correlations between subsets.

For unbounded recorder and record splits, retain the recorder columns,
raw period when present and any line number. Under automatic periodicity,
calendar levels derived from the same period do not add independent
factors. A usable unconditional unique index fully covered by retained
non-null columns and fixed equalities gives one group per eligible row.
Otherwise prefer measured joint evidence. The fallback assumes the
recorder determines its type and period and uses the largest marginal
distinct count across the retained recorder components. Multiple periods
per recorder or reused identifiers can violate this assumption. Derived
calendar-only splits still need separate expression statistics.

The cap is an upper bound on the number of groups for an estimated input
size. Without joint statistics, correlated dimensions can drive the
product up to that cap even when most movements repeat existing groups.
This method does not infer a period distribution or the effects of a
virtual condition, access restriction, or running balance.

## Mapping optional provider evidence

Attach physical details via the compiler's statement, occurrence and storage
identities. Attach a provider row estimate to a logical stage only when the
output represents the same rows (including filter placement and aggregation
level). Keep both estimates labeled by origin. If a virtual table reads
movements and totals, keep both scan estimates with their physical operators.
Keep ambiguous or optimizer-rewritten operators under the statement's physical
details. If refinement fails, keep the logical graph and report which
statement lacks provider evidence.

Decode ordered roots and operator inputs, scoped node IDs, native operation,
estimated output rows (`Plan Rows` or `RelOp/@EstimateRows`), relation, alias,
index and predicate roles. Preserve fractional estimates and missing values.
Print a parent above its inputs. Show separate branches for joins, subplans,
bitmap combinations and lookups. Keep unrecognized native operators and their
children. Use schema, relation, range variable and column identity to map
physical names back to metadata. Keep physical names visible when mapping is
ambiguous or several storage columns implement one 1C field.

For PostgreSQL distinguish sequential, index, index-only and bitmap heap/index
access. For index-only access the coverage label describes available values.
Visibility checks can still visit the heap. For SQL Server distinguish table,
clustered and nonclustered seek/scan paths, and decode Key/RID Lookup including
Showplan lookup flags. Attribute a lookup only to its driving access in the
same branch. For supported nonclustered access establish coverage from the
values required and supplied by that access and the absence of a linked base
lookup. Report clustered access as base storage, and ambiguous coverage as
unknown. [PostgreSQL index-only scans](https://www.postgresql.org/docs/13/indexes-index-only-scans.html) · [SQL Server operators](https://learn.microsoft.com/en-us/sql/relational-databases/showplan-logical-and-physical-operators-reference)

### PostgreSQL JSON limits

Physical trees can contain more JSON containers than operators along a
path. Validate the 8 MiB document size and bound nesting to 272 containers
before constructing a recursive JSON value. This allows two containers
per level plus metadata. Quoted and escaped characters do not count.
The operator reader independently enforces at most 128 edges from root
to leaf and 16,384 operators per document. The test reader shares only
the bounded JSON parser, then interprets the native fields and traverses
the tree independently of the production operator decoder.

## Multi-field filters and index recommendations

Group resolved SDBL predicates by relation occurrence and conjunctive branch.
Use compiler storage mappings to identify usable key fields and all
columns needed for potential coverage, including generated restrictions.
Present recommendations with the 1C object and fields and the storage target.
Only when provider evidence is requested, read
PostgreSQL index conditions, filters and rechecks, and SQL Server seek keys
and residual predicates. Preserve the role assigned by the optimizer. Resolve
direct column comparisons using structured column references or a bounded
parser for the supported PostgreSQL expression forms. Retain the native
predicate when extraction is inconclusive. An outer parameter of a join can
supply a value for an inner key. Keep the two relation occurrences distinct.

For simple conjunctive equalities and ranges on one base relation, consider
ordinary ordered B-tree/rowstore keys. Put equality keys first, then the
first usable range. Break otherwise equal choices deterministically by catalog
column order. Explain the tie when relevant. Compare existing keys by usable
leading prefix, including permutations of equality keys and longer indexes.
List matched keys even when the optimizer chose a scan. If no equivalent
usable prefix exists and at least two distinct fields can participate, report
one proposed key, its object, and the supporting conditions. Show candidate
coverage separately from planned coverage. An INCLUDE column supplies a
value but does not extend the search key. SQL Server missing-index hints
can corroborate a suggestion only after the same checks. [PostgreSQL multicolumn indexes](https://www.postgresql.org/docs/13/indexes-multicolumn.html) · [SQL Server missing-index suggestions](https://learn.microsoft.com/en-us/sql/relational-databases/indexes/tune-nonclustered-missing-index-suggestions)

The current `LiveIndex` has only a name, uniqueness and a column list.
During explain, acquire ordered keys, included columns, access method, status,
and filter/expression information for the relevant relations. Check compatible
types, operators and collations for the supported comparisons. Withhold a new
key when visibility is incomplete, a relevant filtered or expression index
has uncertain applicability, or key legality cannot be established for that
provider/version. Show the known predicates and reason for uncertainty.
Recommendations describe this query only. They neither execute DDL nor
predict a measured speedup.

## Example terminal output

Illustrative default output for a query over register movements:

```text
Filter  Склад = &Склад AND Период >= &Начало    ~120 rows (statistics)
└─ РегистрНакопления.Продажи                    ~40 000 rows (statistics)
   candidate index     ix_sales_warehouse (Склад)
   suggested key       (Склад, Период)   equality, then range
```

With `\explain --db-plan`, the same filter can also display
`Index Scan on public._accumrg42 using ix_sales_warehouse`, with
`Склад` as its index condition, `Период` as its residual filter and, for
example, `~105 rows (PostgreSQL)` as the estimated output after both.

## Register slice lookups

The compiler resolves the partition columns and period for both SQL
rendering and graph capture. The slice key includes unprojected dimensions,
composite storage members and data separators. A time bound changes which
rows enter the window. It does not remove ties at the winning period.

A left or right outer join may preserve the opposite population if a
lookup binds the entire partition. A usable unconditional unique index
on a subset of the partition and period establishes the bound when all
its members are non-null on a match. Strict join and session equalities
exclude null dimension keys. The period requires catalog nullability
evidence when it participates in that index.

Without an enforced bound the database adapter can request the joint
distinct count for the ranking key, or a single period distribution for a
dimensionless slice. This request is restricted to fully bound lookup
inputs. The analyzer compares diversity with the original population.
Equality supports an explicitly labeled assumption. An empty slice also
preserves the opposite count. Neither statistical path passes a singleton
guarantee to a subsequent join. A nonempty slice's own size can stay
unknown even when the join has a numeric estimate.

## Metadata reference literals

SQL rendering and graph capture share a pure resolver over the same
metadata snapshot. The resolver distinguishes literal reference bytes
from an object and predefined identifier that require a lookup. Empty
references carry sixteen zero bytes. Enumeration members carry the GUID
in physical 1C order. The graph records the logical VALUE expression as
its label and the normalized binary literal as its comparison value.

Only a single direct fixed reference column can use this evidence.
The analyzer normalizes operand order for equality and strict inequality.
Existing comparison rules select the frequency, exclude nulls from the
complement and request missing evidence on the bound occurrence. A
runtime type discriminator or predefined object lookup remains opaque.

## Computed flags on PostgreSQL

SQL generation and graph capture share the standard catalog field resolver.
A regular field of the requested name takes precedence. The analyzer accepts
a single direct occurrence and a local field path. It normalizes bare tests,
negation and comparisons with Boolean literals in either operand order.
The label retains the logical truth test while the bound value represents
the corresponding storage key. This lets the ordinary statistics collector
request the correct column and the constraint solver reject opposing tests.

The stored Folder flag is true for an item. A predefined row has a nonzero
16-byte identifier. For strict inequality the estimator subtracts equality
mass from the measured non-null fraction. It rejects missing null fractions
and invalid probabilities. A column containing only nulls contributes zero.
SQL Server wraps the predicate in CASE with an ELSE branch, so the PostgreSQL
rule would incorrectly exclude NULL for a negative test on SQL Server.

## Ordinary extension unions

The compiler distinguishes an ordinary physical read from an access
wrapper, slice, virtual table or derived query. When the read expands
into multiple physical tables, `StageSource.extension_branches` lists
each table with the active session equalities it declares. Consumers
constructing a stage by hand supply an empty list for other sources.
The storage and branch lists share the compiler's sorted table order.

The database adapter requests missing separator distributions per branch.
The pure estimator shares the equality calculation with movement reads.
It multiplies marginal frequencies under independence, then sums the
filtered counts. No branch key implies uniqueness across the union.
A missing count or unsupported equality prevents a partial result.
This change leaves SQL rendering and the provider plan decoder unchanged.

## Nested section cardinality

The compiler reuses the finished owner selection for a limited read so
the key subquery retains both ordering and the limit. An unlimited read
can omit ordering inside the derived table. Ties require a deterministic
tie breaker supplied by the query author.

The estimator checks the object and physical sources of the direct
owner and section reads. A filter may preserve the owner population when
its estimated output equals the positive original table count. This
comparison includes the effect of session separation. The label exposes
the assumption because stale statistics and orphan rows can invalidate it.
Partial coverage leaves the section size unknown since owners can have
different numbers of lines.

## Joint statistics for broad movement keys

The compiler supplies the physical grouping columns for a single eligible
movement relation. Only the statistics request may shrink. SQL continues
to group by every projected member. Ordinary predicates and SQL Server
collection keep their own keys.

The pure catalog operation `TableFacts::varying_movement_key` is shared by
acquisition and estimation. It drops a column when the observed population
is all NULL or consists of one non-null value without NULLs. A small float4
rounding tolerance accounts for negative PostgreSQL distinct fractions
converted back to counts. A missing count, a missing null fraction, or
one non-null value together with NULLs keeps the column. A sample can miss
rare values, so the estimate labels the assumption and retains the cap on
active movements in the session.

For a PostgreSQL key above eight columns, first reuse complete joint
evidence. Otherwise request a joint count on the remaining two to eight
columns. The provider may analyze missing marginal statistics and reload
the catalog. One follow-up pass may request newly eligible combinations.
It never retries an attempted key in the same command. An oversized
request can produce a warning before a successful reload.

An automatic calendar projection can distinguish movements with the
same recorder. When joint evidence for the entire physical key exists
but omits this projection, keep the separate recorder and dimension
estimate. Accepting a subset of the same key would bypass the check.
Where only the reduced key is available, expose the assumption about
the recorder and period. Neither rule proves that the recorder uniquely
determines the date. Balance-only reads still require a model of groups
surviving the nonzero sum test.

## Evaluation against execution

[The plan quality protocol](plan-quality.md) defines a separate test-only
reference run and paired evaluation for both providers. Section 6 of the
task list tracks this work. Execution adds no console flag or library I/O.
