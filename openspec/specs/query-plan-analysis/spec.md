# query-plan-analysis Specification

## Purpose
Describe how open-sdbl estimates SDBL stage cardinalities, evaluates indexes and compares logical estimates with optional provider plans without executing the user query.

## Requirements

### Requirement: Build the logical graph and estimate stage output

The analyzer SHALL build a stage graph from the resolved SDBL query in 1C
metadata terms independently of a provider plan. Each stage SHALL report
its estimated output cardinality and estimate source or an unknown value
when the available statistics and stage semantics are insufficient.

#### Scenario: Filter estimate from a statistics snapshot
- **WHEN** a source has 10,000 rows and a bound equality value has a
  recorded frequency of 2 percent
- **THEN** the source shows approximately 10,000 rows and its filter
  approximately 200 rows with a statistics label, even without a provider plan

#### Scenario: Session-separated direct table read
- **WHEN** a direct read applies a session data-separation predicate
- **THEN** the graph shows the estimated base relation size before separation
  and a distinct filter stage for the active separator values. The filter
  uses available column or joint statistics, or shows unknown if the evidence
  is missing. A row-preserving projection inherits the filter output.
  A reported empty base gives zero output and an unknown base stays unknown.

#### Scenario: Duplicate elimination on a single projected field
- **WHEN** DISTINCT projects one resolved field from a direct read
- **THEN** the graph retains that field and estimates groups using the same
  input cap and fixed values as GROUP BY. For a composite reference with
  non-null components and at most one varying component, use that component's
  distinct count. Missing component statistics or multiple varying components
  leave the composite estimate unknown.

#### Scenario: Boolean selection on PostgreSQL
- **WHEN** a filter tests a direct PostgreSQL boolean column or its negation
- **THEN** estimate the equivalent equality to true or false using the same
  column statistics, preserving SQL NULL exclusion and the compiled SQL.

#### Scenario: PostgreSQL equality on a 1C string code
- **WHEN** a query compares a string field with a literal or bound string
  using PostgreSQL trailing-space normalization and C collation
- **THEN** the logical filter estimates output from the input cardinality and
  available column frequencies or distinct counts, including after session
  separation. The estimate preserves case and ignores trailing ASCII spaces.
  This calculation does not establish a search prefix on a plain column index.

#### Scenario: Scalar rollup of a register relation
- **WHEN** the compiler emits an outer resource sum with no grouping columns
  over an expanded register relation
- **THEN** retain the virtual source and record a scalar aggregate above it.
  The aggregate emits one row even on empty input. Retained dimensions,
  periodic splits and omitted rollups do not imply this cardinality.

#### Scenario: Outer join to at most one matching row
- **WHEN** a left or right outer join has a nullable input with at most one
  row by construction, or a direct equality covers its entire usable
  unconditional unique key together with fixed columns
- **THEN** preserve the estimated count of the opposite input regardless of
  match frequency. A statistical estimate of one, partial key coverage and
  conditional indexes do not establish this guarantee. Inner and full joins
  still require separate match evidence.

#### Scenario: Movement groups on retained register dimensions
- **WHEN** an unbounded turnover or balance-and-turnover relation groups
  a single movement table by retained physical dimensions with only
  activity and session equalities
- **THEN** estimate eligible rows from those equalities and cap the number
  of groups by that population. Prefer measured joint distinct counts
  for the varying columns. Label an independent estimate across logical
  dimensions separately. Do not multiply multiple varying components of
  one composite field without joint evidence.

#### Scenario: Periodic movements by recorder or record
- **WHEN** an unbounded movement read retains the recorder explicitly or
  through automatic periodicity
- **THEN** preserve the physical recorder components, raw period if selected,
  and any line number. An unconditional unique key covered by these columns,
  other dimensions and fixed filters yields one group per eligible row
  when the varying key columns are non-null. Otherwise label the assumption
  that the recorder identity determines its type and period. Never count
  derived levels of the same period as independent dimensions.

#### Scenario: Partial joint evidence for movement dimensions
- **WHEN** no full joint count exists but measured joint counts cover
  subsets of complete dimensions
- **THEN** use non-overlapping measured subsets before multiplying remaining
  independent dimensions. Preserve the eligible population cap and reject
  unsupported composite dimensions. Distinguish partial evidence from a
  fully measured domain.

#### Scenario: Unsupported movement grouping
- **WHEN** a period boundary, derived calendar key, row restriction,
  virtual condition or missing input statistic prevents estimating the
  retained dimensions
- **THEN** keep the virtual output unknown. Preserve the existing
  scalar sum rule and do not treat a movement table as a direct read.

#### Scenario: Missing statistics for a virtual table
- **WHEN** a virtual table has a known 1C identity and its output cardinality
  cannot be derived from its storage inputs
- **THEN** its logical stage and fields remain visible with an unknown estimate

#### Scenario: Reject an unsatisfiable filter alternative
- **WHEN** a filter branch requires a strict PostgreSQL field comparison
  with a known SQL NULL or a literal false condition
- **THEN** the branch contributes no rows or index advice, viable alternatives
  remain available and an outer join preserves unmatched rows. This rule
  excludes IS NULL tests and operands with missing statistics.

### Requirement: Attach optional optimizer evidence

Given a provider plan, the analyzer SHALL expose its operator graph with named roots,
input edges, native operator names and optional estimated output rows per
invocation from the provider. The analyzer SHALL preserve missing estimates
as unknown and preserve unknown operators with their inputs. It SHALL retain
the logical graph and show the optimizer's estimate at a logical stage only
when both outputs describe the same rows.

#### Scenario: Several physical operators for one logical stage
- **WHEN** two physical scans feed the aggregation of a virtual table
- **THEN** both scan estimates stay with their physical operators and only
  an unambiguously matched aggregate output can refine the stage estimate

#### Scenario: Join and aggregation
- **WHEN** a provider returns two scans feeding a join below an aggregate
- **THEN** the graph preserves both join inputs and the aggregate root, and
  reports each operator's own estimated output cardinality

#### Scenario: Fractional or unavailable estimate
- **WHEN** a plan contains a fractional estimate, a reported zero and an
  operator with no estimate
- **THEN** the three values remain distinguishable in the graph and display

#### Scenario: Identify a scan below a cardinality boundary
- **WHEN** a single physical scan feeds a matching limit or aggregate and
  implements one unambiguous direct logical input with the same filter scope
- **THEN** attach its estimate to that input, keeping the boundary's own
  output separate. Retain physical evidence alone for ambiguous paths.

### Requirement: Identify objects, access paths and index coverage

With provider evidence, each base access SHALL identify the native access method, physical table,
alias and index as available, and the 1C object and fields when unambiguously
resolved. Coverage SHALL describe the chosen access for that relation
occurrence, including any associated base-row access or unknown status.

#### Scenario: Catalog evidence only
- **WHEN** an index contains the fields required for a supported access and
  the analyzer has no provider plan
- **THEN** it identifies the 1C source and candidate index, labels possible
  coverage and leaves the optimizer's choice unspecified

#### Scenario: PostgreSQL access
- **WHEN** PostgreSQL reports a Seq Scan, Index Scan, Index Only Scan or
  Bitmap Heap Scan with Bitmap Index Scan inputs
- **THEN** the graph identifies the table and relevant indexes, labels Index
  Only Scan as planned index-only access and identifies heap access on the
  other table paths, preserving bitmap inputs and recheck conditions

#### Scenario: SQL Server access
- **WHEN** one nonclustered seek supplies all required values, a second
  seek feeds a Key Lookup or RID Lookup, and a third branch reads clustered
  storage
- **THEN** the first access is marked covering, the second is linked to its
  lookup and marked noncovering, and the third identifies clustered base access

#### Scenario: Incomplete object evidence
- **WHEN** a physical object lacks a unique 1C mapping or coverage cannot
  be established from the access path
- **THEN** the graph keeps the reported physical identity and marks the
  unresolved property as unknown

### Requirement: Highlight multi-field filters and matching indexes

The analyzer SHALL highlight filters on multiple distinct fields of one
logical source occurrence and identify matching existing key prefixes from
the visible catalog. With provider evidence it SHALL identify the chosen
access and label search conditions, residual filters and rechecks.

#### Scenario: Index uses only one of two conditions
- **WHEN** the chosen access searches by warehouse and filters the retrieved
  entries by period
- **THEN** the same access lists both fields, labels their different roles
  and names the chosen index

#### Scenario: Existing composite index is available
- **WHEN** an enabled ordinary index starts with both equality fields of
  a conjunctive filter in reversed predicate order and the plan scans the table
- **THEN** the scan is shown as chosen and that index as a matching candidate

#### Scenario: Disjunction or self-join
- **WHEN** predicates occur in different alternatives of an OR or on
  different aliases of the same physical table
- **THEN** their columns remain associated with their respective branch and
  occurrence and do not form a joint composite-key suggestion

### Requirement: Recommend an ordered composite index

For supported direct conjunctive predicates on at least two distinct keyable
fields, the analyzer SHALL recommend an ordered composite key when the visible
catalog establishes that the useful prefix is missing. The recommendation
SHALL identify the 1C source and fields, target storage table, key order and
predicate-based rationale. This analysis SHALL work without a provider plan.
Recommendations SHALL be informational and SHALL perform no schema changes.

#### Scenario: Equality followed by range
- **WHEN** an ordinary table filters by warehouse equality and a period range
  and only a single-column warehouse index exists
- **THEN** the analyzer recommends the composite key (warehouse, period)
  and explains the equality prefix and subsequent range

#### Scenario: Included column and existing prefix
- **WHEN** a period column is included as payload on a warehouse key
- **THEN** it does not count as a period search key, while a usable existing
  key starting with (warehouse, period) suppresses the duplicate suggestion

#### Scenario: Insufficient evidence
- **WHEN** key suitability, relevant catalog visibility or equivalence to
  an existing index is uncertain
- **THEN** the analyzer preserves the plan and explains why it cannot make a
  concrete index recommendation for that access

### Requirement: Preserve evidence across offline analysis steps

The analyzer SHALL expose structured index findings and derive physical coverage
from the current catalog independently on each analysis. Cardinality estimation
SHALL preserve applicable constant constraints and compare supported numeric
statistics at their recorded decimal precision.

#### Scenario: Idempotent equality and fixed grouping keys
- **WHEN** a direct field has a conjunctive equality to a known value
- **THEN** repeating that equality leaves its estimate unchanged, and grouping on
  that field after the filter yields at most one estimated group

#### Scenario: Exact numeric boundaries
- **WHEN** adjacent recorded numeric values round to the same floating-point number
- **THEN** equality and range filters still distinguish their decimal values

#### Scenario: Parameterized self-join access
- **WHEN** an index predicate compares a local column to another occurrence's column
- **THEN** only the local column is mapped to the access's 1C source and the native
  predicate preserves both references

#### Scenario: Reanalyzing catalog coverage
- **WHEN** a caller analyzes the same decoded plan against two catalogs
- **THEN** each result reflects its own catalog and the original evidence is preserved

#### Scenario: Inspecting a recommendation offline
- **WHEN** a composite key is proposed
- **THEN** a caller can inspect its source, storage table, ordered field and column
  names, and key rationale as data

#### Scenario: Consistent constraints on a direct read
- **WHEN** session separation and user filters constrain the same source
- **THEN** proven incompatible equalities give zero, equivalent equalities count
  once, and index analysis uses the same conjunctive branches as a combined filter

#### Scenario: Joint density bounded by individual evidence
- **WHEN** a uniform joint density exceeds the estimate of an individual equality
- **THEN** the conjunction respects the more selective individual estimate

#### Scenario: Full outer join preserves unmatched inputs
- **WHEN** the join condition yields no matching pairs
- **THEN** a full outer join emits the sum of both inputs, including null-key rows

#### Scenario: Duplicate and unmatched join keys
- **WHEN** two unrestricted inputs join on a direct numeric equality and both
  catalogs provide frequencies for the whole key population
- **THEN** each shared value contributes the product of its row counts, and
  each preserved side also contributes its null rows and rows with unshared
  values. The estimate identifies frequency evidence.

#### Scenario: Equijoin with distinct counts only
- **WHEN** the inputs retain their base populations and the catalog supplies
  distinct counts but incomplete frequency evidence
- **THEN** the uniform estimate assumes the smaller key domain is contained
  in the larger one and accounts for nonmatching keys and nulls on each
  preserved side. A filter or limit invalidates the base population evidence.

#### Scenario: An equijoin key is fixed by a filter
- **WHEN** a filter or session separator fixes a numeric join key and the other
  input is an unrestricted source with a measured frequency for that value
- **THEN** the estimate uses the filtered row count and that frequency, including
  equivalent decimal spellings. A subsequent limit retains the fixed key. A
  complete distribution can establish that the opposite side has no matching
  value. Outer joins preserve the nonparticipating rows of each preserved side.

#### Scenario: An unlisted numeric value has partial frequency evidence
- **WHEN** a numeric equality filter or a fixed join key requests an unlisted
  value and the opposite or filtered column has a partial frequency list
- **THEN** the uniform estimate divides remaining non-null mass by the remaining
  distinct count. Missing or inconsistent evidence yields unknown. A complete
  frequency list yields zero for an absent value.

#### Scenario: Multiple physical accesses for one source
- **WHEN** two operators on one logical source have the same predicate role
- **THEN** the API and console associate each mapping of 1C fields with its own
  operator and native predicate

### Requirement: Evaluate constant truth tests in selection and join conditions

The analyzer SHALL distinguish true, false and SQL NULL predicates. It SHALL
apply SQL negation before deciding whether a term can admit rows.

#### Scenario: Optional predicate controlled by a parameter
- **WHEN** a bound truth test appears beside a field condition in an OR
- **THEN** true admits the input, while false or SQL NULL leaves the
  estimate of the other branch. Negating SQL NULL still yields SQL NULL.

#### Scenario: Disabled outer join condition
- **WHEN** a false or SQL NULL parameter is a required conjunct in a
  left join condition
- **THEN** no pairs match and all left rows survive.

### Requirement: Decode bounded deep PostgreSQL plans

The plan library SHALL provide a bounded JSON reader for PostgreSQL plans.
Provider decoding SHALL support the existing operator depth limit even
when nested Plans arrays require more JSON containers than operators.

#### Scenario: Deep nested loop plan
- **WHEN** an EXPLAIN document contains a chain of 80 operators
- **THEN** retain all 80 operators and their ordered children. Enforce
  document size, JSON nesting, operator depth and count limits separately.
  Reject trailing content and ignore structural characters inside strings.

### Requirement: Detect contradictory stored Boolean equalities

The analyzer SHALL identify Boolean column semantics from the catalog
and reject contradictory true and false constraints on one direct column.

#### Scenario: An optional condition conflicts with a mandatory filter
- **WHEN** a false or NULL guard leaves a positive Boolean test and the
  same field must also be false
- **THEN** estimate zero rows even without frequency data. Preserve the
  mandatory condition when the guard is true. Do not infer this rule from
  text spelling on an untyped column.

### Requirement: Estimate outer lookups by compound reference

The analyzer SHALL distinguish a complete enforced lookup key from a
statistical estimate of one row per non-null reference identifier.

#### Scenario: Chained outer lookups
- **WHEN** the nullable side is a direct compound reference lookup with
  a non-null identifier whose measured distinct count equals the complete
  table population
- **THEN** estimate the preserved input cardinality and label the statistical
  assumption. Do not propagate this assumption as a structural guarantee.

#### Scenario: Incomplete evidence
- **WHEN** identifier statistics are absent, nullable or show duplicates
- **THEN** do not assume one match. A usable unconditional unique index
  covered by the identifier, reference type and fixed columns still proves
  the bound. A value tag outside the equality remains unbound.

### Requirement: Estimate nested tabular sections with complete owner coverage

The analyzer SHALL estimate section output independently from the number
of owner rows. It SHALL distinguish the assumption that all section rows
belong to selected owners from a proven empty input.

#### Scenario: All owners selected
- **WHEN** a nested section reads a direct table and its owner input
  preserves a single matching metadata object with all base rows, or
  the estimated selected population equals the positive base population
- **THEN** use the section table's own row estimate. Label complete owner
  coverage as an assumption, without multiplying by the owner count.

#### Scenario: Incomplete or ambiguous owners
- **WHEN** only a subset of owners is selected, the owner identity is
  ambiguous, or the section cardinality is missing
- **THEN** keep the estimate unknown unless an empty input already
  determines the result. Never use a join row count to infer owner coverage.

### Requirement: Estimate ordinary extension unions

The compiler SHALL identify ordinary base and extension UNION ALL reads
in the stage graph and retain each physical branch's own active session
equalities. Both console modes SHALL sum estimated branch populations
without attributing direct key or uniqueness evidence to the union.

#### Scenario: Different separators on extension tables
- **WHEN** a separator applies to the base but is absent on the extension
- **THEN** only the base receives that filter. Statistics collection targets
  active separator columns on their own tables. The label discloses the
  independence assumption for combined session equalities.

#### Scenario: Incomplete or ambiguous branch evidence
- **WHEN** a nonempty branch lacks required distribution evidence, a table
  count is missing, or a restriction wraps the relation
- **THEN** the extension sum remains unknown. A known empty branch contributes
  zero without requiring column statistics. Virtual and arbitrary derived
  sources do not acquire this rule.

### Requirement: Estimate PostgreSQL computed catalog flags

For direct PostgreSQL reads the analyzer SHALL resolve computed catalog
flags through the compiler's standard field mapping. Both console modes
SHALL preserve the logical field meaning in labels and use the physical
column for statistics. Ordinary named fields take precedence.

#### Scenario: Folder or item
- **WHEN** a query tests ЭтоГруппа or IsFolder directly, negates it, or
  compares it with a Boolean literal using equality or inequality
- **THEN** use the frequency of the opposite stored Folder value, exclude
  SQL NULL and preserve the original compiled SQL.

#### Scenario: Predefined identity
- **WHEN** a query tests Предопределенный or Предопределённый
- **THEN** estimate false by equality to the zero 16-byte identifier and
  true by its complement within the non-null population. Without sufficient
  evidence leave the count unknown. Do not infer this equivalence for
  SQL Server CASE expressions, derived sources or ambiguous bindings.

### Requirement: Estimate direct metadata reference constants

Both explain modes SHALL share SQL generation's resolution of VALUE
constants for a direct, single-column fixed reference. The displayed
predicate SHALL retain its metadata name. Statistics SHALL use the
identifier in physical 1C byte order for equality or strict inequality.

#### Scenario: An empty reference or enumeration member
- **WHEN** a fixed reference is compared in either order with an empty
  reference or resolved enumeration member
- **THEN** use the frequency of the corresponding 16-byte identifier.
  Inequality excludes NULL and the equal population. Keep SQL unchanged
  and request missing column statistics under the existing maintenance rules.

#### Scenario: A lookup or runtime type is required
- **WHEN** a metadata value requires a predefined object lookup or the
  field includes a runtime type discriminator
- **THEN** do not substitute a predefined identifier for a row reference
  or infer the full comparison from one physical member.

### Requirement: Preserve outer join cardinality for unique register slices

The compiler SHALL expose the physical period and partition columns used
by DENSE_RANK for SliceFirst and SliceLast. Both explain modes SHALL
preserve the estimated size of a one-sided outer join's preserved input
when each row can match at most one slice result.

#### Scenario: An enforced unique key rules out ties
- **WHEN** all partition columns are fixed by session equalities or the
  join, and the partition and period cover a usable unconditional unique
  key whose members cannot be null on a match
- **THEN** use the single-match rule even if the slice has a period bound.
  Keep the slice's own cardinality separate from this join estimate.

#### Scenario: Ties or unbound dimensions
- **WHEN** a nullable period can tie, a key requires an extra column,
  a partition dimension is unbound or the index is filtered
- **THEN** do not infer a single matching row merely from the ranking function.

#### Scenario: Statistics suggest distinct partition and period tuples
- **WHEN** a single register slice is the lookup side of an outer join,
  all partition dimensions are bound and the combined distinct count of
  partition and period equals the positive table population
- **THEN** the analyzer may preserve the opposite count with an explicit
  statistical label. This assumption SHALL NOT establish a structural
  singleton. Request missing statistics only for the relevant lookup key.
  A measured empty base gives an empty slice without requiring distributions.

#### Scenario: An existing constraint or empty input suffices
- **WHEN** a usable unique key already excludes ties or table statistics
  report zero rows
- **THEN** skip additional rank-key statistics for that lookup. A join
  preserved by a measured empty slice SHALL identify that evidence without
  claiming uniqueness.

### Requirement: Estimate broad movement groups from varying keys

For eligible movement reads the analyzer SHALL prefer full joint evidence
and may use a joint count on the remaining columns after removing estimated
single-value columns. It SHALL preserve the activity and session cap and
identify any assumption that the recorder determines derived time levels.

#### Scenario: An oversized PostgreSQL movement key
- **WHEN** a movement key exceeds eight physical columns and measured
  single-value columns reduce it to two through eight columns
- **THEN** request missing joint statistics on exactly the remaining key.
  Recheck after ordinary collection if marginal evidence was unavailable.
  Reuse known joint counts without creating duplicate objects.

#### Scenario: Unsupported or mixed domains
- **WHEN** a key still exceeds the limit, contains a column without usable
  marginal evidence, or contains a value together with SQL NULL
- **THEN** retain all such varying or unknown columns. Never truncate a
  composite dimension to fit. Preserve the existing warning for an
  oversized key and keep ordinary predicates and SQL Server collection
  independent of the PostgreSQL width limit.

#### Scenario: An existing key omits a calculated period
- **WHEN** a joint count covers all physical dimensions and recorder columns
  but omits a projected calendar level
- **THEN** preserve the recorder and dimension estimator for this key.
  A subset of the same statistics SHALL NOT bypass the period check.

### Requirement: Preserve PostgreSQL operator details
The physical operator SHALL retain optional nonnegative startup and total costs, plan width, planned worker count, join type, aggregation strategy and ordered group keys for PostgreSQL. Absent evidence SHALL stay absent. Costs SHALL be labelled separately from row counts.

#### Scenario: Aggregate above a join
- **WHEN** a PostgreSQL aggregate with two group keys contains a left hash join with costs
- **THEN** the keys and strategy belong to the aggregate and the join type and costs belong to the join

### Requirement: Explain filter evidence and estimate direct reference code tests
The analyzer SHALL distinguish unsupported comparisons from insufficient evidence for individual filter terms. The console SHALL display this evidence. PostgreSQL equality of a string literal or bound string with a string field through one confirmed direct fixed reference SHALL use source key, target identifier and normalized target value statistics under an explicit uniform join assumption. Missing statistics collection SHALL include these columns, without executing the read.

#### Scenario: Owner code and flag
- **WHEN** a filter combines a resolved owner code comparison with a direct boolean test
- **THEN** estimate both terms independently when all inputs are available and report the affected path when lookup evidence is insufficient

#### Scenario: Unsupported traversal
- **WHEN** a path requires multiple joins
- **THEN** preserve an unsupported diagnostic without guessing its selectivity

### Requirement: Expand unsupported logical filter comparisons
The console and unrestricted pgwire EXPLAIN SHALL preserve field paths, operators, aggregate calls, arithmetic and null fallback functions in unsupported filter comparisons. Display-only predicates SHALL remain unestimated. Diagnostics SHALL replace literals, parameters and metadata values with placeholders and omit raw SQL.

#### Scenario: Two HAVING sums
- **WHEN** a query compares two sums of products with constants under OR
- **THEN** each diagnostic identifies the corresponding fields, function and comparison, retains the unsupported status and hides the constants

#### Scenario: Range and metadata lookup
- **WHEN** WHERE uses BETWEEN and an unestimated comparison to a metadata value
- **THEN** both conditions show their field and operator without exposing bounds or the metadata value

### Requirement: Estimate aggregate zero tests in HAVING
The analyzer SHALL estimate equality and inequality to numeric zero for SUM and AVG over numeric fields, zero fallbacks and products using non-null and zero frequencies and mean group size. The model SHALL label the independence and no-cancellation assumptions, distinguish NULL from zero, and retain unknown estimates for missing inputs. COUNT(*) emptiness tests SHALL respect scalar and grouped semantics. Unrestricted EXPLAIN SHALL show selectivity without exposing operand values.

#### Scenario: Two weighted sums
- **WHEN** two nonzero aggregate tests share a coefficient under OR or AND
- **THEN** use shared factors only once in the per-row intersection and account for overlap across groups

#### Scenario: Unknown number of groups
- **WHEN** column statistics exist but mean group size is unknown
- **THEN** report the per-row nonzero probability separately, label any nonempty-group model lower bound and preserve unknown group cardinality

#### Scenario: Scalar aggregation of empty input
- **WHEN** an empty source feeds a scalar aggregate
- **THEN** comparisons of SUM or AVG with zero do not pass and COUNT(*) equals zero

#### Scenario: Statistics for a derived coefficient
- **WHEN** a single-table subquery projects a direct field used as a factor
- **THEN** request statistics on that field and the other numeric inputs

### Requirement: Explain index search and missing columns by occurrence
Logical advice SHALL show the search role of each matching index key, physical columns absent from keys and payload, and unambiguous logical names. It SHALL distinguish candidates from provider choices and report ranges without a matching visible prefix. It SHALL combine compatible WHERE and inner join terms per occurrence without mixing OR alternatives or crossing outer joins, derived sources or cardinality boundaries.

#### Scenario: Range with unrelated equality
- **WHEN** a direct period BETWEEN constant bounds and an unrelated equality apply to one source
- **THEN** a usable period-leading index matches through its first range and a composite equality then range can still be recommended

#### Scenario: Join and filter on one register
- **WHEN** an inner join constrains an article and the register filters by activity, a fixed reference equal to a metadata lookup, and a period range
- **THEN** consider the combined prefix and individual candidates without assigning selectivity to unresolved values or changing compiled SQL

#### Scenario: Missing resource columns
- **WHEN** an index lacks required resource columns but includes another resource as payload
- **THEN** identify only the absent columns and omit values

### Requirement: Estimate inclusive storage ranges
The planner SHALL estimate direct numeric and date BETWEEN using histogram mass and inclusive frequent values without exposing bounds. It SHALL preserve SQL and request relevant column statistics. A fixed reference equality to an unresolved metadata lookup MAY use labeled uniform non-null density.

#### Scenario: Inclusive date interval
- **WHEN** a period interval falls inside a histogram bucket
- **THEN** interpolate by elapsed time, include frequent values at both endpoints once and exclude nulls

### Requirement: Estimate distinct tuples and derived equijoins
The analyzer SHALL estimate direct multi-column DISTINCT using joint diversity or labeled independent marginals capped by input size. For equijoins to simple subquery projections it SHALL distinguish participating rows from pairs, preserve outer rows and label uniform overlap assumptions. It SHALL NOT reuse base frequencies for transformed populations.

#### Scenario: Several coefficients per article
- **WHEN** article and coefficient are distinct together
- **THEN** do not assume the article alone is unique and cap the key domain by non-null output rows

#### Scenario: Compare prefix matches
- **WHEN** multiple candidates in a branch have comparable estimates
- **THEN** present costed paths first and retain prefix row ordering among uncosted candidates with unknown estimates last

### Requirement: Compare modeled access alternatives
The planner SHALL rank paths per branch using available PostgreSQL page, cache, correlation and CPU statistics. It SHALL show prefix matches, search, coverage, preference, cost ratios where defined and reasons. It SHALL compare independent scans with hash joins, repeated parameterized probes with nested loops and sequential access. Missing costs SHALL preserve row estimates without implying a native choice.

#### Scenario: Correlated date scan
- **WHEN** a correlated period scan has lower modeled cost than multiple article probes
- **THEN** rank it first among these alternatives even when it matches more rows

### Requirement: Carry register filter and calendar evidence
The planner SHALL estimate equality to a typed metadata reference using only the two compared members, prefer joint diversity for lookup keys and identify assumptions. It SHALL bound direct monthly grouping by a conjunctive date interval and propagate available counts into HAVING without exposing bound values.

#### Scenario: One month with a scenario lookup
- **WHEN** a register is filtered by a single month and a typed reference with sufficient statistics
- **THEN** use a single monthly bucket and estimate surviving article groups and HAVING

#### Scenario: Unproven range
- **WHEN** a date interval appears only inside a disjunction
- **THEN** do not infer a single month from that interval

### Requirement: Compare preferred access with PostgreSQL
CLI and unrestricted pgwire native explain SHALL compare uniquely matched PostgreSQL scans to a unique modeled preference per source. They SHALL distinguish access and join outcomes, avoid guessing ambiguous joins, and omit comparison where native evidence is unavailable or scoped.

#### Scenario: Outer lookup above a register join
- **WHEN** a register scan participates in the modeled inner join below a separate left lookup
- **THEN** compare the register index and the identified inner join independently and expose no predicate values
