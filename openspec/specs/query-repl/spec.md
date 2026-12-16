# query-repl Specification

## Purpose
Define safe compilation and interactive execution of a bounded read-only 1C
query subset against PostgreSQL, together with metadata discovery commands
backed by authoritative resolved 1C metadata.

## Requirements

### Requirement: Compile a bounded read-only 1C query subset
Using only authoritative resolved metadata, `open-sdbl` SHALL compile one or more
`ВЫБРАТЬ`/`SELECT` branches to one PostgreSQL `SELECT`, optionally linked by
`ОБЪЕДИНИТЬ`/`UNION` or `ОБЪЕДИНИТЬ ВСЕ`/`UNION ALL`. Unsupported syntax SHALL
fail before execution. Semicolons separate batch statements; one or more trailing
semicolons terminate the batch. One statement is a valid batch.

#### Scenario: Unjoined SELECT and final ordering
- **WHEN** a branch reads one metadata source
- **THEN** it supports projections or `*`, optional alias with or without
  `КАК`/`AS`, one-hop reference properties, `РАЗЛИЧНЫЕ`/`DISTINCT`, `ПЕРВЫЕ`/`TOP`
  and basic `ГДЕ`/`WHERE` expressions. Final `УПОРЯДОЧИТЬ ПО`/`ORDER BY` accepts
  `ВОЗР`/`ASC` and `УБЫВ`/`DESC` and orders a branch projection alias by its
  expression.

#### Scenario: Joined source scopes
- **WHEN** a branch chains joins in source order
- **THEN** each join introduces one scope and supports named direct fields and
  one-hop properties. The forms are `[ВНУТРЕННЕЕ] СОЕДИНЕНИЕ` / `[INNER] JOIN`,
  `ЛЕВОЕ [ВНЕШНЕЕ] СОЕДИНЕНИЕ` / `LEFT [OUTER] JOIN`, `ПРАВОЕ [ВНЕШНЕЕ]
  СОЕДИНЕНИЕ` / `RIGHT [OUTER] JOIN` and `ПОЛНОЕ [ВНЕШНЕЕ] СОЕДИНЕНИЕ` / `FULL
  [OUTER] JOIN`.

#### Scenario: Join anchors and additional predicates
- **WHEN** a join compares its new source with an earlier one
- **THEN** ON requires a top-level scalar equality between direct fields or
  one-hop reference properties of those sources. Top-level `И`/`AND` may add
  supported scalar predicates over those fields or properties of the new and
  earlier sources; they stay in ON. A full join resolves a condition’s dereference
  join inside the side owning the field.

#### Scenario: Comma-separated source elements
- **WHEN** each comma-separated source has its own optional joins
- **THEN** each element after the first renders as `CROSS JOIN` in written order
  and is filtered like the base source. A join condition sees only its own
  element’s sources; an out-of-scope field yields `UnknownField`. Joined-branch
  wildcard refusals apply.

#### Scenario: Logical catalog query
- **WHEN** a query selects `Код` and a custom attribute from
  `Справочник.<name>`
- **THEN** generated SQL uses the DBNames-resolved table and Config-resolved
  physical columns without inferring a numeric name

#### Scenario: Reference property projection
- **WHEN** a query selects `Организация.Код` from a source with a fixed
  `Организация` reference
- **THEN** generated SQL left-joins the SchemaStorage-declared target through
  its ID and projects the target Code column

#### Scenario: Reused reference join
- **WHEN** the same reference path is used in projection, filtering, or ordering
- **THEN** the generated SQL contains one shared join for that source reference

#### Scenario: Implicit source alias and reference property
- **WHEN** a query selects `t.Регистратор.Номер` from a source followed
  directly by alias `t`
- **THEN** the alias qualifies the source and generated SQL left-joins the
  SchemaStorage-declared recorder target to project its Number column

#### Scenario: Explicit source alias
- **WHEN** a source alias follows `КАК` or `AS`
- **THEN** it has the same qualification and SQL-generation semantics as an
  implicit alias

#### Scenario: Clause after an unaliased source
- **WHEN** `ГДЕ`/`WHERE` or `УПОРЯДОЧИТЬ`/`ORDER` immediately follows the source
- **THEN** the clause keyword is not consumed as an implicit alias

#### Scenario: UNION duplicate elimination
- **WHEN** two compatible branches are connected with `ОБЪЕДИНИТЬ` or `UNION`
- **THEN** each branch is compiled independently and PostgreSQL removes
  duplicate combined rows

#### Scenario: UNION ALL duplicate preservation
- **WHEN** compatible branches are connected with `ОБЪЕДИНИТЬ ВСЕ` or
  `UNION ALL`
- **THEN** generated SQL retains duplicate rows

#### Scenario: Union result shape and ordering
- **WHEN** compatible branches have equal logical and expanded SQL projection
  widths followed by final ordering
- **THEN** result labels come from the first branch and ordering addresses the
  combined output rather than a branch table alias

#### Scenario: Incompatible union branches
- **WHEN** a later branch has a different logical or expanded SQL projection
  width
- **THEN** compilation returns a positional diagnostic and no SQL is produced

#### Scenario: INNER JOIN
- **WHEN** two metadata sources use `СОЕДИНЕНИЕ`/`JOIN` or its explicit
  `ВНУТРЕННЕЕ`/`INNER` form with a supported condition
- **THEN** generated PostgreSQL uses INNER JOIN and returns matching pairs only

#### Scenario: LEFT JOIN with a reference projection
- **WHEN** a query selects `Регистратор.Номер` and a right-source field
  through a supported `LEFT JOIN`
- **THEN** generated PostgreSQL preserves every left row, uses the main LEFT
  JOIN, and independently resolves the recorder reference property

#### Scenario: RIGHT JOIN
- **WHEN** two metadata sources use `ПРАВОЕ [ВНЕШНЕЕ] СОЕДИНЕНИЕ` or
  `RIGHT [OUTER] JOIN`
- **THEN** generated PostgreSQL preserves every right row with NULL values for
  an absent left side

#### Scenario: Chained joins
- **WHEN** a branch joins a document, its tabular section, and a catalog with
  three sources in a row, the last condition referencing the first source
- **THEN** generated SQL emits the joins in source order with their own ON
  conditions, followed by any reference-property joins, and every source is
  addressable by its alias

#### Scenario: Same object under two aliases
- **WHEN** a branch joins `Справочник.Контрагенты` twice under different
  aliases
- **THEN** each alias resolves to its own scope and generated SQL contains two
  joins on that table

#### Scenario: FULL JOIN matched and unmatched rows
- **WHEN** two aliased metadata sources are connected by a supported FULL JOIN
- **THEN** the result contains all matching combinations and every unmatched
  row from both sources with NULL values for the absent side

#### Scenario: FULL JOIN transposition
- **WHEN** a FULL JOIN is compiled
- **THEN** no transposition is generated: the SQL carries a native `FULL
  JOIN` between the two sources, and no UNION ALL with an anti-match
  predicate

#### Scenario: FULL JOIN in a chain
- **WHEN** a branch chains a LEFT JOIN and a FULL JOIN in either order, or
  two FULL JOINs
- **THEN** every join is rendered in source order and the result matches
  the platform row for row

#### Scenario: FULL JOIN under aggregation
- **WHEN** a branch aggregates or groups over a FULL JOIN
- **THEN** the aggregate sees the null-extended rows of both sides, as the
  platform answers

#### Scenario: FULL JOIN condition that dereferences
- **WHEN** a FULL JOIN condition compares `Т.Клиент.Наименование` with a
  field of the joined source
- **THEN** the reference join is placed inside the side that owns it, so it
  cannot land after the full join

#### Scenario: FULL JOIN condition that cannot be planned
- **WHEN** a FULL JOIN condition is not an equality chain
- **THEN** compilation fails, because the server plans a full join only on
  merge- or hash-joinable conditions

#### Scenario: FULL JOIN result operators
- **WHEN** a FULL JOIN uses WHERE, DISTINCT, TOP, or final ordering
- **THEN** filtering preserves null-extended row semantics and result-level
  operations apply to the whole joined result

#### Scenario: Status predicates next to the join key
- **WHEN** ON contains a cross-source equality followed by an IN-list of
  catalog `ЗНАЧЕНИЕ` expressions and an enumeration `ЗНАЧЕНИЕ` comparison
- **THEN** generated SQL retains all three predicates in ON in source order

#### Scenario: Outer join one-sided predicate
- **WHEN** an additional predicate refers only to one source of LEFT, RIGHT, or
  FULL JOIN
- **THEN** it remains in ON and is not moved to WHERE

#### Scenario: FULL JOIN predicate transposition
- **WHEN** FULL JOIN contains additional supported predicates
- **THEN** transposed SQL uses a top-level cross-source equality as its
  anti-match marker and applies the complete ON condition in both branches

#### Scenario: Unsupported join shape
- **WHEN** a query combines FULL JOIN with another join in the same branch,
  references a later source from an earlier join condition, uses wildcard
  joined projection, non-scalar join fields, reference paths deeper than
  one hop in ON, a reference property in a FULL JOIN condition, lacks a
  top-level equality with an earlier source, or nests its only equality
  under OR
- **THEN** compilation returns a positional diagnostic and no SQL is produced

#### Scenario: Repeated query terminator
- **WHEN** a valid query ends in more than one semicolon
- **THEN** all trailing semicolons are consumed as terminators and no
  empty statement is reported

#### Scenario: Bounded syntax failure
- **WHEN** a query contains a mutation, unsupported clause, ambiguous
  reference target, path deeper than one hop, or branch-local ordering
  before another union
- **THEN** compilation returns a positional diagnostic and no SQL is produced

#### Scenario: Comma-separated sources
- **WHEN** a branch reads `ИЗ Справочник.А КАК А, Справочник.Б КАК Б
  ГДЕ А.Поле = Б.Поле`
- **THEN** generated SQL is `FROM … AS "А" CROSS JOIN … AS "Б" WHERE …`
  on both providers

#### Scenario: Join inside a comma element
- **WHEN** a branch reads `ИЗ А, Б ЛЕВОЕ СОЕДИНЕНИЕ В ПО В.x = Б.y`
- **THEN** the `LEFT JOIN` follows the `CROSS JOIN` in the written order,
  and a condition naming a field of `А` is an `UnknownField` diagnostic

#### Scenario: Ordering by a projection alias
- **WHEN** `ВЫБРАТЬ ГОД(Дата) КАК Год ИЗ … УПОРЯДОЧИТЬ ПО Год УБЫВ` is
  compiled without joins or grouping
- **THEN** generated SQL orders by the year expression

### Requirement: Resolve queryable objects and fields bilingually
The compiler SHALL accept Russian and English metadata-kind names and standard
field names, Config descriptor field names, unique bare object names for
inspection, and exact canonical physical table names for inspection. Ambiguous
or missing names SHALL be diagnosed rather than guessed.

#### Scenario: Standard field alias
- **WHEN** a catalog query refers to `Код`, `Наименование`, or `Ссылка`
- **THEN** the compiler resolves the corresponding live `Code`, `Description`,
  or `ID` physical representation

#### Scenario: Compound field projection
- **WHEN** a selected logical field has multiple physical representation
  members
- **THEN** generated SQL projects every member with a stable logical label

### Requirement: Provide an interactive PostgreSQL REPL
`open-sdbl-cli` SHALL offer `open-sdbl console postgres` with existing
connection/authentication options and the `repl` alias. It SHALL load metadata at
startup, accept semicolon-terminated multiline UTF-8 queries and execute every
generated statement in a verified read-only `READ COMMITTED` transaction.
Interactive terminals SHALL get session history, completion and, when styled,
syntax highlighting. Linux editing SHALL use `IUTF8` and recover from byte-invalid
input lines.

#### Scenario: Interactive command hint
- **WHEN** the console enters regular editing on a capable interactive
  terminal and the footer fits
- **THEN** a compact footer for `\dt`, `\di`, `\d`, `\refresh`, `\help`, and
  `\q` remains on the final terminal row while normal output scrolls above it

#### Scenario: Syntax highlighting
- **WHEN** the user edits a lexically complete SDBL query with colors enabled
- **THEN** keywords, literals, comments, parameters, and known metadata names
  are displayed with distinct ANSI styles without changing the query text

#### Scenario: Metadata-aware completion
- **WHEN** the user presses Tab after a partial command, keyword, object, or
  field name
- **THEN** the line editor offers case-insensitive candidates derived from
  console commands and the current resolved metadata snapshot

#### Scenario: Recall query history
- **WHEN** the user presses Up or Down in an interactive console
- **THEN** the line editor navigates queries and commands entered earlier in
  the current console session

#### Scenario: Query execution
- **WHEN** the user enters a supported 1C query terminated by `;`
- **THEN** the CLI displays SDBL-to-SQL generation time, exact generated SQL,
  PostgreSQL execution time, column labels, rows, and row count and then
  prompts for the next command

#### Scenario: Recoverable error
- **WHEN** compilation or PostgreSQL execution fails
- **THEN** the console prints the error and elapsed phase time, rolls back the
  statement transaction, and remains available

#### Scenario: Recoverable byte-invalid input
- **WHEN** one input line is not valid UTF-8
- **THEN** the console discards the affected statement, reports the input
  error, and accepts the next command without closing the database connection

#### Scenario: UTF-8 terminal editing
- **WHEN** the console runs on an interactive Linux terminal with `IUTF8`
  disabled
- **THEN** it enables `IUTF8` while reading commands and restores the previous
  terminal attributes before exit

#### Scenario: Session lifecycle
- **WHEN** input reaches EOF or the user enters `\q`
- **THEN** the CLI restores terminal state, closes the PostgreSQL connection,
  and exits successfully

### Requirement: Provide metadata discovery commands
The console SHALL implement `\dt`, `\di`, `\d <metadata-name>`, `\refresh`,
`\help`, and `\q` using the resolved metadata snapshot.

#### Scenario: List tables
- **WHEN** the user enters `\dt`
- **THEN** the console lists logical kind/name, GUID, canonical physical table,
  SchemaStorage status, and live-catalog status

#### Scenario: List indexes
- **WHEN** the user enters `\di`
- **THEN** the console lists owning logical metadata, declared index, live
  index, normalized logical key, and match status

#### Scenario: Describe metadata
- **WHEN** the user enters `\d <qualified-or-unique-name>`
- **THEN** the console displays the object identity followed by its logical
  attributes, physical members/types, and declared/live indexes

### Requirement: Compile application-defined value presentations
The core SHALL support `.Представление`/`.Presentation`,
`ПРЕДСТАВЛЕНИЕССЫЛКИ`/`REFPRESENTATION` and `ПРЕДСТАВЛЕНИЕ`/`PRESENTATION` in
projections. Before generating SQL it SHALL request one deduplicated batch of all
possible reference target IDs. The application supplies fields and a structured
template per target. The core SHALL validate and compile these plans to PostgreSQL
without accepting application SQL or metadata names.

#### Scenario: Joined and deferred presentations
- **WHEN** a joined presentation consumes a supported one-hop field
- **THEN** its join starts from the dereference alias and reuses compatible
  ancestor joins. Deferred payloads and batch lookup keys carry raw reference
  bytes, without hexadecimal text encoding.

#### Scenario: Source reference presentation
- **WHEN** a query applies `ПРЕДСТАВЛЕНИЕССЫЛКИ` to the source `Ссылка`
- **THEN** the request contains the source object GUID and the generated SQL
  applies its returned plan to the source row without an unnecessary join

#### Scenario: Fixed reference field presentation
- **WHEN** a reference field has one SchemaStorage target
- **THEN** the request contains that target GUID and generated SQL uses one
  reusable LEFT JOIN to evaluate the target's returned template

#### Scenario: Multiple possible reference targets
- **WHEN** a pure reference field can contain more than one target type
- **THEN** the request contains every target GUID and generated SQL selects the
  corresponding template by the physical RTRef type discriminator

#### Scenario: Universal reference target
- **WHEN** SchemaStorage declares an empty `R` target and a bounded query
  presents that reference
- **THEN** the main SQL returns the 20-byte `RTRef ‖ RRRef` binary payload as
  a runtime-typed reference column for the projected value and retains its
  predicates and `TOP`/`LIMIT`

#### Scenario: Bounded deferred lookup
- **WHEN** the application resolves deferred payloads from returned rows
- **THEN** it groups them by runtime RTRef object type and uses core-generated
  batch lookup SQL with the validated presentation plan for that object only,
  and the lookup returns the raw 16-byte reference as its key column

#### Scenario: Unknown runtime reference type
- **WHEN** a deferred payload contains an RTRef discriminator absent from the
  metadata snapshot
- **THEN** resolution fails explicitly instead of choosing a table by name or
  rendering the raw binary reference as a presentation

#### Scenario: Scalar REFPRESENTATION
- **WHEN** `ПРЕДСТАВЛЕНИЕССЫЛКИ` receives a non-reference expression
- **THEN** it preserves that expression's value and does not request a plan

#### Scenario: Scalar PRESENTATION
- **WHEN** `ПРЕДСТАВЛЕНИЕ` receives a non-reference expression such as `4`
- **THEN** generated SQL converts it to text and the logical result is `"4"`

#### Scenario: Identifier-only callback protocol
- **WHEN** the application receives a presentation request or returns a plan
- **THEN** objects and custom attributes are identified by real metadata GUIDs
  and standard fields by stable numeric IDs, with no table or field name in the
  protocol

#### Scenario: Safe template
- **WHEN** the application returns a concatenation of field IDs and literal
  text
- **THEN** the core quotes SQL identifiers and literals itself and emits no
  application-provided raw SQL

#### Scenario: Invalid presentation plan
- **WHEN** a plan is missing, references a field outside its target object, or
  has an invalid expression shape
- **THEN** compilation fails with a typed diagnostic before database execution

#### Scenario: Presentation of a dereferenced JOIN field
- **WHEN** a joined projection presents `Ссылка.ДоговорКонтрагента` or
  `ЦФО.Сам_БизнесРегион`
- **THEN** generated SQL first joins the owner of the selected property and
  then joins the property's presentation target from that owner alias

#### Scenario: Reused dereference ancestor
- **WHEN** ordinary projection and presentation require the same first-hop
  dereference
- **THEN** generated SQL contains one shared ancestor join followed by only the
  required presentation joins

#### Scenario: Presentation through joins and unions
- **WHEN** presentation projections occur in supported JOIN, transposed FULL
  JOIN, or compatible UNION branches
- **THEN** each branch retains its validated bindings and compatible output
  shape

### Requirement: Cache CLI presentation plans
The console application SHALL cache presentation plans in a bounded async Moka
cache keyed by metadata generation, object ID, language, and policy version.
Metadata refresh SHALL change the generation and prevent reuse of stale plans.
The cache SHALL remain outside the core crate.

#### Scenario: Repeated presentation query
- **WHEN** two console queries in one metadata generation request the same
  object, language, and policy
- **THEN** the CLI provider reuses the cached plan

#### Scenario: Metadata refresh
- **WHEN** `\\refresh` installs a new metadata snapshot
- **THEN** subsequent presentation planning cannot observe plans cached for the
  prior generation

### Requirement: Provide kind-specific default CLI presentations
The console SHALL select its default structured template by resolved target kind.
A catalog with live Description and Code uses `Наименование (Код)`; a document
with live Number and `Date` uses `<Тип> <Номер> от <Период>`. Тип is the Russian
Config synonym or metadata name; Период is the standard `Дата`/`Date` field.
Missing optional fields SHALL have deterministic, non-failing fallbacks.

#### Scenario: Catalog reference
- **WHEN** the CLI resolves a catalog target exposing Description and Code
- **THEN** its structured plan concatenates Description, `" ("`, Code, and
  `")"`

#### Scenario: Document reference
- **WHEN** the CLI resolves a document target exposing Number and Date
- **THEN** its structured plan concatenates localized document type, `" "`,
  Number, `" от "`, and Date

#### Scenario: Internal callback identities
- **WHEN** either default template is returned to the core
- **THEN** every field remains a numeric standard-field ID and only separator
  and type presentation text is represented as a literal

### Requirement: Compile source-free scalar SELECT branches
Using authoritative resolved metadata, `open-sdbl` SHALL compile one or more
`ВЫБРАТЬ`/`SELECT` branches to one PostgreSQL `SELECT`. `ИЗ`/`FROM` MAY be omitted
for source-independent bounded scalar projections: literals, parentheses, unary
operators, bounded arithmetic and logic, and literal
`PRESENTATION`/`ПРЕДСТАВЛЕНИЕ` or `REFPRESENTATION`/`ПРЕДСТАВЛЕНИЕССЫЛКИ` calls.
Output SHALL retain the expression’s native type and report its kind; only
presentation calls convert arguments to text.

#### Scenario: Source dependencies in scalar branches
- **WHEN** a source-free branch uses a field, wildcard, join or source-dependent
  clause
- **THEN** compilation fails before execution. Source-backed branches retain their
  projection, source, join, union, filter, order and diagnostic behavior.

#### Scenario: Source-free numeric literal
- **WHEN** the query is `SELECT 4;`
- **THEN** generated SQL selects the numeric value `4` without a FROM clause
  and the column kind is number

#### Scenario: Source-free scalar presentation
- **WHEN** the query is `SELECT ПРЕДСТАВЛЕНИЕ(4);`
- **THEN** generated SQL selects textual value `4` without requesting a
  reference presentation plan

#### Scenario: Source-free field rejection
- **WHEN** a source-free branch projects an identifier
- **THEN** compilation reports that a field requires FROM and produces no SQL

### Requirement: Compile bounded COUNT projections
The compiler SHALL accept bilingual `COUNT`/`КОЛИЧЕСТВО` projections with
`*`, one resolved field, or `DISTINCT`/`РАЗЛИЧНЫЕ` followed by one resolved
field. It SHALL compile a native COUNT whose column kind is number. A pure
compound reference SHALL count its RRef value member. Other compound fields
and COUNT over a transposed FULL JOIN SHALL fail before execution.

#### Scenario: Count all catalog rows
- **WHEN** a query selects `COUNT(*)` from a resolved catalog
- **THEN** generated SQL counts all filtered source rows and the CLI receives
  one numeric aggregate value

#### Scenario: Count distinct field values
- **WHEN** a query selects `КОЛИЧЕСТВО(РАЗЛИЧНЫЕ Код)`
- **THEN** generated PostgreSQL uses `COUNT(DISTINCT <resolved Code column>)`

#### Scenario: Unsafe FULL JOIN count
- **WHEN** a query projects COUNT from a FULL JOIN that is transposed to UNION
  ALL
- **THEN** compilation reports the unsupported aggregate shape and emits no SQL

### Requirement: Compile SUM, MIN, and MAX projections
The compiler SHALL translate `SUM`/`СУММА`, `MIN`/`МИНИМУМ` and `MAX`/`МАКСИМУМ`
of one resolved field to native aggregates. `SUM` returns number kind; `MIN`/`MAX`
retain the argument kind. `COUNT(DISTINCT field)` and its Russian form remain
supported. Only COUNT accepts wildcard or DISTINCT. All aggregates SHALL share
compound-field, projection-mixing and transposed FULL JOIN checks.

#### Scenario: Numeric sum
- **WHEN** a query selects `СУММА(<numeric-field>)`
- **THEN** generated SQL applies SUM to the resolved physical column without a
  text conversion

#### Scenario: Minimum and maximum
- **WHEN** a query selects `MIN(field)` and `МАКСИМУМ(field)`
- **THEN** generated SQL returns both aggregate values in the field's native
  type

#### Scenario: Distinct count remains supported
- **WHEN** a query selects `COUNT(DISTINCT field)`
- **THEN** generated PostgreSQL retains DISTINCT inside COUNT

#### Scenario: Invalid SUM wildcard
- **WHEN** a query uses `SUM(*)`
- **THEN** compilation reports that wildcard is supported only by COUNT

### Requirement: Compile information-register SliceLast sources
`InformationRegister.<name>.SliceLast([period][, condition])` and
`РегистрСведений.<name>.СрезПоследних([period][, condition])` SHALL resolve main
table, Period, Config dimensions and separators from the snapshot. PostgreSQL
SHALL retain all rows at the greatest eligible Period per dimension/separator
partition. Optional period is a scalar literal; optional condition allows only
direct fields and bounded expression operators. Unsupported uses or other register
kinds SHALL fail before execution.

#### Scenario: Current latest slice
- **WHEN** an empty-argument SliceLast source is queried
- **THEN** generated PostgreSQL returns rows at the greatest Period for every
  authoritative dimension and data-separator combination

#### Scenario: Tied latest records
- **WHEN** more than one record in a partition has the greatest eligible Period
- **THEN** every tied record remains in the slice

#### Scenario: Period boundary
- **WHEN** SliceLast receives a scalar period literal
- **THEN** the Period upper bound is applied before greatest-period selection

#### Scenario: Virtual condition precedes slicing
- **WHEN** a condition is passed as the second SliceLast parameter
- **THEN** it filters candidate records before greatest-period selection

#### Scenario: WHERE follows slicing
- **WHEN** an ordinary WHERE follows a SliceLast source
- **THEN** it filters the already selected latest rows and cannot reveal an
  older record

#### Scenario: Joined SliceLast source
- **WHEN** either side of a supported JOIN is an information-register SliceLast
  source
- **THEN** the derived relation participates with the same alias and field
  resolution behavior as its main metadata source

#### Scenario: Invalid SliceLast source
- **WHEN** SliceLast is applied to another metadata kind, a table without
  Period, a parameter period, or a condition containing a reference-property
  dereference
- **THEN** compilation returns a positional diagnostic and no SQL

### Requirement: Compile information-register SliceFirst sources
`InformationRegister.<name>.SliceFirst([period][, condition])` and
`РегистрСведений.<name>.СрезПервых([period][, condition])` SHALL resolve main
table, Period, Config dimensions and separators via snapshot. PostgreSQL SHALL
retain all rows at the least eligible Period per dimension/separator partition. A
period literal is an inclusive lower bound; conditions allow only direct fields
and bounded expression operators. Unsupported uses or other register kinds SHALL
fail before execution.

#### Scenario: Earliest slice
- **WHEN** an empty-argument SliceFirst source is queried
- **THEN** PostgreSQL ranks Period ascending within every authoritative
  dimension and data-separator partition

#### Scenario: Tied earliest records
- **WHEN** more than one record in a partition has the least eligible Period
- **THEN** every tied record remains in the slice

#### Scenario: Inclusive period boundary
- **WHEN** SliceFirst receives a scalar period literal
- **THEN** candidates are restricted to Period greater than or equal to that
  literal before least-period selection

#### Scenario: Filter placement
- **WHEN** SliceFirst receives a virtual condition and is followed by WHERE
- **THEN** the virtual condition filters candidates before ranking and WHERE
  filters the completed earliest slice

#### Scenario: Joined SliceFirst source
- **WHEN** either side of a supported JOIN is an information-register
  SliceFirst source
- **THEN** the derived relation retains normal alias and field-resolution
  behavior

#### Scenario: SliceLast compatibility
- **WHEN** an existing SliceLast query is compiled after directional
  generalization
- **THEN** it retains descending order and an inclusive upper period bound

#### Scenario: Invalid SliceFirst source
- **WHEN** SliceFirst is applied to another metadata kind, a table without
  Period, a parameter period, or a condition containing a reference-property
  dereference
- **THEN** compilation returns a positional diagnostic and no SQL

### Requirement: Compile accumulation-register Balance sources
For balance registers, `AccumulationRegister.<name>.Balance([period][,
condition])` / `РегистрНакопления.<name>.Остатки([period][, condition])` SHALL
resolve totals only from the same object GUID’s `DBNames` `AccumRgT` entry,
present in SchemaStorage and the live catalog. Totals SHALL group by Config
dimensions and separators, merge split totals, expose Config resources with
`Balance`/`Остаток` suffixes and remove all-zero groups.

#### Scenario: Historical balance inputs
- **WHEN** `Balance` receives a scalar period literal or direct
  dimension/separator condition
- **THEN** the period is an exclusive upper boundary. Historical balances start
  from a stored totals anchor and apply only the bounded signed movement delta.
  The condition filters before aggregation.

#### Scenario: Current balances
- **WHEN** Balance is called without a period
- **THEN** only the latest `_AccumRgT*` totals period contributes and split
  rows are merged by dimensions

#### Scenario: Balance at a point
- **WHEN** Balance receives a period literal
- **THEN** a stored totals anchor is combined with active movements so only
  movements strictly before that point affect the result

#### Scenario: Zero balance
- **WHEN** every resource sum for one dimension combination is zero
- **THEN** that combination is absent from the Balance result

#### Scenario: Balance filter placement
- **WHEN** Balance receives a virtual condition and is followed by WHERE
- **THEN** the virtual condition restricts both totals and movement branches
  before aggregation and WHERE filters aggregated balances

#### Scenario: Invalid balance register
- **WHEN** Balance is used on a non-accumulation object, a turnover-only
  register, or a register without a matching declared and live `AccumRgT` table
- **THEN** compilation returns a diagnostic and no SQL

### Requirement: Compile accumulation-register Turnovers sources
`AccumulationRegister.<name>.Turnovers([begin][, end][, periodicity][,
condition])` / `РегистрНакопления.<name>.Обороты` SHALL group active movements by
Config dimensions and separators, exposing resources with `Turnover`/`Оборот`
suffixes. Balance registers apply direction; turnover-only registers sum stored
values. Optional scalar begin/end literals define a half-open interval. The
initial subset requires omitted periodicity and accepts a direct
dimension/separator condition in slot four.

#### Scenario: All-time turnovers
- **WHEN** Turnovers is called without arguments
- **THEN** active resource movements are aggregated by dimensions

#### Scenario: Bounded turnovers
- **WHEN** begin and end literals are provided
- **THEN** generated PostgreSQL applies `Period >= begin` and `Period < end`
  before aggregation

#### Scenario: Turnover filter
- **WHEN** the fourth condition parameter is provided with an omitted
  periodicity slot
- **THEN** it restricts direct dimension/separator fields before aggregation

#### Scenario: Joined aggregate source
- **WHEN** Balance or Turnovers participates in a supported JOIN
- **THEN** its derived relation retains ordinary alias, reference-property, and
  outer-filter behavior

#### Scenario: Unsupported periodicity
- **WHEN** the third Turnovers parameter is nonempty
- **THEN** compilation reports unsupported periodic grouping and emits no SQL

### Requirement: Complete qualified virtual-table sources
The interactive console SHALL derive virtual-table completion candidates from
the resolved metadata kind. It SHALL offer Russian and English virtual-table
names after bare, Russian-kind-qualified, and English-kind-qualified register
object spellings, including an empty argument list accepted by the parser. It
SHALL NOT offer register virtual tables for unrelated metadata kinds.

#### Scenario: Accumulation-register virtual completion
- **WHEN** Tab follows a partial qualified accumulation-register source
- **THEN** completion offers `Остатки()`/`Balance()` and
  `Обороты()`/`Turnovers()` candidates for that object

#### Scenario: Information-register virtual completion
- **WHEN** Tab follows a partial qualified information-register source
- **THEN** completion offers `СрезПоследних()`/`SliceLast()` and
  `СрезПервых()`/`SliceFirst()` candidates for that object

#### Scenario: Non-register object completion
- **WHEN** completion candidates are built for a catalog or another unrelated
  metadata kind
- **THEN** no register virtual-table suffix is attached to that object

### Requirement: Route CLI PostgreSQL connections through an optional SOCKS5 proxy
The `open-sdbl-cli` package SHALL accept `--socks5-proxy HOST:PORT` for
`metadata postgres`, `console postgres`, and the `repl` compatibility alias.
When present, the CLI SHALL establish the PostgreSQL byte stream with the
SOCKS5 CONNECT command using the no-authentication method. It SHALL send a
non-IP PostgreSQL host to the proxy as a domain name rather than resolving it
locally. When absent, the CLI SHALL retain its direct PostgreSQL connection
behavior.

#### Scenario: Proxied metadata connection
- **WHEN** `metadata postgres` receives a valid SOCKS5 proxy endpoint
- **THEN** its metadata session uses a SOCKS5 CONNECT tunnel to the requested
  PostgreSQL host and port

#### Scenario: Proxied console connection
- **WHEN** `console postgres` or `repl postgres` receives a valid SOCKS5 proxy
  endpoint
- **THEN** its complete PostgreSQL session uses the negotiated SOCKS5 tunnel

#### Scenario: Proxy-side database name resolution
- **WHEN** the PostgreSQL host is a DNS name and a SOCKS5 proxy is configured
- **THEN** the CONNECT request carries that name in SOCKS5 domain-address form

#### Scenario: Direct connection compatibility
- **WHEN** no SOCKS5 proxy option is provided
- **THEN** the CLI connects directly with the existing PostgreSQL connection
  and authentication options

#### Scenario: Invalid proxy endpoint
- **WHEN** the proxy value lacks a host, lacks a valid nonzero port, or contains
  an unbracketed IPv6 address
- **THEN** the CLI reports a usage error before attempting a connection

#### Scenario: Proxy negotiation failure
- **WHEN** the proxy cannot be reached, requires another authentication method,
  times out, or rejects the CONNECT request
- **THEN** the CLI reports a SOCKS5 connection error without exposing database
  credentials

### Requirement: Bound proxied PostgreSQL startup
After a SOCKS5 proxy accepts the CONNECT request, the `open-sdbl-cli` package
SHALL apply its connection timeout to PostgreSQL startup and authentication over
the tunneled stream. Expiration SHALL close the incomplete stream and report
that PostgreSQL startup through SOCKS5 timed out. This deadline SHALL NOT alter
the existing direct connection path.

#### Scenario: Silent database target after SOCKS5 CONNECT
- **WHEN** the proxy establishes the requested tunnel but the database endpoint
  returns no PostgreSQL startup or authentication response
- **THEN** the CLI terminates the connection attempt after the configured
  connection timeout with a PostgreSQL-through-SOCKS5 timeout error

#### Scenario: Responsive PostgreSQL startup
- **WHEN** PostgreSQL completes startup and authentication within the deadline
- **THEN** the CLI starts the connection driver and continues metadata loading

#### Scenario: Direct connection compatibility
- **WHEN** no SOCKS5 proxy is configured
- **THEN** the existing `tokio-postgres` direct connection behavior remains in
  effect

### Requirement: Build the completion catalog from indexed metadata
The interactive console SHALL project queryable fields at most once per live
named object during each completion-catalog rebuild, resolve reference targets
through indexed physical-table identity, and deduplicate candidates through
normalized membership rather than repeated full candidate scans. It SHALL
preserve the existing commands, keywords, object spellings, field aliases,
qualified fields, reference paths, case-insensitive uniqueness, and sorted
completion behavior.

#### Scenario: Duplicate spelling with different case
- **WHEN** multiple metadata sources contribute candidates differing only by
  case
- **THEN** only the first spelling is retained, as before

#### Scenario: Qualified field completion
- **WHEN** a resolved object exposes a queryable field alias
- **THEN** completion includes the same bare and object-qualified candidates

#### Scenario: Reference path completion
- **WHEN** a queryable reference field has a uniquely resolved target object
- **THEN** completion includes the same source-alias and target-alias paths
  without reprojecting the target for each reference field

### Requirement: Report metadata-loading progress without contaminating output
Standalone `metadata` on PostgreSQL and MSSQL SHALL show one rate-limited stderr
progress line on capable terminals: phase, Config percent, processed/total
resources and compressed bytes. Counters SHALL be measured, unknown totals
explicit and successful interactive completion timed. The console SHALL use its
startup scene or single-line stage fallback. Both commands SHALL retain permanent
diagnostics with redirected stderr.

#### Scenario: Interactive metadata loading
- **WHEN** `metadata` acquires a snapshot with stderr attached to a
  capable terminal
- **THEN** the user sees phase changes and Config transfer reach 100%
  when the measured counters reach the known totals

#### Scenario: Redirected metadata snapshot
- **WHEN** `open-sdbl metadata postgres` stdout is redirected or piped
- **THEN** stdout contains only the existing tabular snapshot records

#### Scenario: Noninteractive diagnostics
- **WHEN** standard error is not a terminal
- **THEN** progress rendering is suppressed while ordinary errors and
  warnings remain available on standard error

#### Scenario: Zero and unknown totals
- **WHEN** Config totals in the standalone `metadata` line are still unknown
  or known to be zero
- **THEN** unknown totals and percent are shown as unknown, and a known
  empty transfer displays zero counts and reaches completion without
  fabricating work

### Requirement: Complete query sources through the metadata hierarchy
The interactive console SHALL use a dedicated source-completion catalog after
`ИЗ`/`FROM` and `СОЕДИНЕНИЕ`/`JOIN`. Every ordinary source candidate SHALL
have the form `Type.MetadataName`, where `Type` is the resolved object's
Russian or English metadata kind. Source completion SHALL exclude bare object
names, field aliases, reference paths, and physical PostgreSQL table names.

#### Scenario: Empty source prefix
- **WHEN** the user presses Tab immediately after `ИЗ` or `FROM`
- **THEN** every metadata candidate is qualified as `Type.MetadataName`

#### Scenario: Partial metadata type
- **WHEN** the user enters a partial type after a source keyword
- **THEN** completion offers matching qualified objects of that type and does
  not offer fields or physical tables

#### Scenario: Register virtual source
- **WHEN** a qualified register source is followed by a partial virtual-table
  suffix
- **THEN** completion offers only virtual tables valid for that register kind

#### Scenario: Non-source field completion
- **WHEN** completion occurs outside a source position
- **THEN** field aliases and qualified reference paths remain available

### Requirement: Escape untrusted data in terminal output
Every CLI output path that prints database-derived or metadata-derived
text SHALL escape control characters and Unicode bidirectional override
characters so that stored data cannot inject terminal escape sequences,
and SHALL bound the number of printed rows and the width of each cell.

#### Scenario: Stored escape sequence
- **WHEN** a query result cell contains an ESC-initiated control
  sequence or an OSC payload
- **THEN** the printed cell shows an escaped textual form and the
  terminal state (screen, title, clipboard) is unaffected

#### Scenario: Oversized result set
- **WHEN** a query returns more rows than the display limit
- **THEN** the CLI prints up to the limit plus a trailer stating how
  many rows were omitted

#### Scenario: Narrow terminal
- **WHEN** the terminal is too narrow to display every result column
- **THEN** the CLI prints the fitting prefix and a trailer stating how many
  columns were omitted

### Requirement: Secure PostgreSQL transport by default
The CLI SHALL default PostgreSQL to encrypted transport with certificate
chain and hostname verification, SHALL honor `PGSSLMODE` in the absence
of an explicit mode, and SHALL require an explicit plaintext opt-in.
Private trust roots SHALL apply only in a verifying mode.

#### Scenario: Default connection
- **WHEN** the user connects without transport flags or `PGSSLMODE`
- **THEN** the connection uses TLS with full verification or fails with
  a diagnostic

#### Scenario: Explicit plaintext opt-in
- **WHEN** the user supplies legacy `--sslmode disable` or
  `PGSSLMODE=disable` without `--insecure-plaintext`
- **THEN** the CLI refuses to connect and names the required legacy opt-in
  and the explicit canonical equivalent
- **WHEN** the user supplies `--tls-mode disable` or the valid legacy
  combination
- **THEN** the CLI uses plaintext and warns before connecting

#### Scenario: Private PostgreSQL CA
- **WHEN** a private CA file is supplied in `verify-ca` or
  `verify-full` mode
- **THEN** PostgreSQL TLS validates the server chain against that CA
  instead of the system roots and validates the hostname in
  `verify-full` mode

### Requirement: Warn when certificate verification is disabled
The CLI SHALL warn on stderr before using an encrypted backing connection
without certificate and hostname verification. The CLI SHALL offer
`--trust-ca-file` with a verifying mode for private or self-signed
deployments.

#### Scenario: Trust flag warning
- **WHEN** the user passes `--trust-server-certificate` for MSSQL or
  selects `require` for either provider
- **THEN** a warning explains that encryption is enabled and the peer
  certificate and hostname will be unverified

### Requirement: Keep database sessions read-only
Sessions SHALL establish provider-enforced read-only semantics where available.
Query failure SHALL leave no open transaction; failed rollback poisons the
session. Before reads, sessions SHALL NOT probe role membership, isolation level
or transaction count. The compiler emits only `SELECT`; account provisioning
belongs to the operator.

#### Scenario: PostgreSQL session
- **WHEN** a query is executed over a PostgreSQL session
- **THEN** it runs inside a `READ COMMITTED READ ONLY` transaction

#### Scenario: MSSQL verification
- **WHEN** a query is executed over an MSSQL session
- **THEN** no verification statement is sent first: the session opens its
  own transaction, reads, and rolls back

#### Scenario: Failed rollback
- **WHEN** a rollback after a failed query itself fails
- **THEN** the session is not reused; the CLI reports the state and
  reconnects or exits

#### Scenario: Login with wider rights
- **WHEN** the login is a member of `db_owner`, or the session runs at an
  isolation level other than read committed
- **THEN** the query runs, because neither changes what the CLI sends

### Requirement: Cancel and bound in-flight queries
Query execution SHALL be cancellable from the keyboard without killing
the process, SHALL restore the terminal state on interruption, and SHALL
be bounded by client-side and server-side timeouts.

#### Scenario: Interrupted query
- **WHEN** the user presses Ctrl-C while a query is executing
- **THEN** the in-flight query is cancelled on the server, the terminal
  is restored, and the REPL returns to its prompt

#### Scenario: Stalled server
- **WHEN** the server stops responding after the handshake
- **THEN** the operation fails with a timeout diagnostic instead of
  hanging indefinitely

### Requirement: Handle credentials without lingering copies
The CLI SHALL read password files through a single opened descriptor
(verifying file type, ownership, and permissions on that descriptor),
SHALL zeroize password material it owns after use, SHALL remove
credential environment variables from the process environment once
consumed, and SHALL NOT accept passwords through command-line
arguments.

#### Scenario: Password file indirection
- **WHEN** the password file path is replaced between check and use
- **THEN** the CLI's checks and its read operate on the same opened
  file, so the substitution cannot bypass validation

#### Scenario: No password flag
- **WHEN** the user passes any password-bearing command-line flag
- **THEN** the CLI rejects it and points at the supported credential
  channels

### Requirement: Authenticate to SOCKS5 proxies
The SOCKS5 client SHALL support username/password authentication in
addition to unauthenticated access, and SHALL surface the proxy's reply
code when a connection is refused.

#### Scenario: Authenticated proxy
- **WHEN** the proxy offers only username/password authentication and
  credentials are configured
- **THEN** the tunnel is established using RFC 1929 authentication

#### Scenario: Authentication downgrade
- **WHEN** proxy credentials are configured
- **THEN** the client does not advertise anonymous authentication and rejects
  a proxy that selects it

### Requirement: Discover extension and service sources
Metadata discovery and completion SHALL surface change-registration,
calculation-kind dependency, and extra-dimension sources under their
owning objects, and SHALL list extension-added attributes alongside base
attributes of the extended object.

#### Scenario: Completing a change-registration source
- **WHEN** the user completes a FROM clause for a registered object
- **THEN** the change-registration source spelling is offered

#### Scenario: Describing an extended object
- **WHEN** the user describes an object extended by a configuration
  extension
- **THEN** the output lists extension-added attributes with their
  extension origin

### Requirement: Render typed cells client-side
On both providers the CLI SHALL read typed cells without server text conversion or
new production decoding dependencies and resolve deferred presentations from raw
reference bytes. Shared rendering SHALL use `0x` plus uppercase hex for binary,
`true`/`false` for booleans, `YYYY-MM-DD HH:MM:SS` without fractions for
date-times, declared numeric scale, canonical lowercase UUIDs and `NULL` for
absent values.

#### Scenario: PostgreSQL reference cell
- **WHEN** a PostgreSQL query returns a `bytea` reference column
- **THEN** the CLI prints the bytes as `0x…` in upper-case hexadecimal

#### Scenario: MSSQL numeric cell
- **WHEN** an MSSQL query returns a `numeric(15,2)` value `15.5`
- **THEN** the CLI prints `15.50`

#### Scenario: Timestamp cell
- **WHEN** either provider returns a date-time value
- **THEN** the CLI prints it as `YYYY-MM-DD HH:MM:SS`

#### Scenario: Unsupported PostgreSQL wire type
- **WHEN** a PostgreSQL result contains a column type the CLI cannot decode
- **THEN** the CLI reports a data error naming the type instead of printing
  garbage

### Requirement: Compile reference UUID expressions
The compiler SHALL accept bilingual `УНИКАЛЬНЫЙИДЕНТИФИКАТОР`/`UUID` with
exactly one field argument that resolves to a reference member and SHALL
compile it with pure SQL into PostgreSQL `uuid` or MSSQL `uniqueidentifier`
in canonical 1C field order, reporting the column kind as UUID. `NULL`
references SHALL yield `NULL`. The expression SHALL be usable wherever scalar
expressions are, including projections and predicates.

#### Scenario: Source reference
- **WHEN** a query projects `УНИКАЛЬНЫЙИДЕНТИФИКАТОР(Ссылка)` from a catalog
- **THEN** PostgreSQL SQL reorders the `_IDRRef` bytes with `substring` and
  casts the hex text to `uuid`, and MSSQL SQL reverses the first three groups
  and casts to `uniqueidentifier`

#### Scenario: Known GUID
- **WHEN** the physical reference bytes are `9022249e3a1ac4b94be8faddd2f8bde9`
- **THEN** both databases return `d2f8bde9-fadd-4be8-9022-249e3a1ac4b9`

#### Scenario: Dereferenced and compound arguments
- **WHEN** the argument is `Ссылка.Владелец` or a compound field with an
  `RRRef` member
- **THEN** the dereference join is reused and only the `RRRef` member is
  decoded

#### Scenario: Invalid argument
- **WHEN** the argument is a non-reference field, a literal, a `ЗНАЧЕНИЕ`
  expression, or the query has no FROM
- **THEN** compilation returns a positional diagnostic and emits no SQL

### Requirement: Compile bounded SDBL to Microsoft SQL Server
The core library SHALL expose MSSQL compile and prepare APIs that reuse the
existing bounded SDBL parser, metadata resolution, and presentation-plan
protocol while emitting native T-SQL. Existing PostgreSQL APIs and generated
PostgreSQL SQL SHALL remain compatible.

#### Scenario: MSSQL projection and limit
- **WHEN** an MSSQL query selects logical 1C fields with `ПЕРВЫЕ`/`TOP`
- **THEN** generated T-SQL quotes physical identifiers, converts supported
  text-rendered values, and applies `TOP` in SQL Server

#### Scenario: MSSQL rowversion projection
- **WHEN** a selected logical field is backed by an MSSQL `timestamp` or
  `rowversion` column
- **THEN** generated T-SQL projects the physical column without `CAST` or
  `CONVERT`, and the CLI renders the received binary value as hexadecimal text

#### Scenario: Binary literal comparison
- **WHEN** a filter compares a binary or rowversion field with a validated
  `0x` hexadecimal literal
- **THEN** MSSQL T-SQL contains a native varbinary literal and PostgreSQL SQL
  contains an equivalent `bytea` literal without treating the value as text

#### Scenario: Presentation from a configuration-extension table
- **WHEN** an MSSQL reference target has a canonical physical table and one or
  more `X`-suffixed configuration-extension table variants
- **THEN** direct reads, dereferences, and presentation joins use one
  deterministic `UNION ALL` relation over the canonical and exact extension
  variants, allowing referenced rows redirected by 1C to resolve normally

#### Scenario: Unicode and binary values
- **WHEN** an MSSQL query contains Cyrillic strings or compares reference type
  discriminators
- **THEN** generated T-SQL uses Unicode string literals and native varbinary
  literals without PostgreSQL casts

#### Scenario: Dialect isolation
- **WHEN** the same supported SDBL is compiled for PostgreSQL and MSSQL
- **THEN** each output uses its native limit, cast, literal, aggregate, and
  virtual-table syntax without textual post-processing

### Requirement: Provide a read-only MSSQL console
The CLI SHALL provide `open-sdbl console mssql` and `open-sdbl metadata mssql`
using SQL Server authentication, TDS over direct TCP or the existing SOCKS5
transport, TLS certificate validation by default, and an optional explicit
server-certificate trust flag. The password SHALL be read from
`MSSQL_PASSWORD`. The console SHALL request read-only application intent and
execute only fixed metadata SELECTs or SQL generated from the bounded SELECT
compiler.

#### Scenario: MSSQL connection defaults
- **WHEN** a user supplies host, database, user, and `MSSQL_PASSWORD`
- **THEN** the CLI connects to port 1433 with TLS validation and read-only
  application intent

#### Scenario: Explicit certificate trust
- **WHEN** the server uses an untrusted certificate and the user supplies
  `--trust-server-certificate`
- **THEN** the CLI opts out of certificate validation for that connection and
  documents the security tradeoff

#### Scenario: Missing password
- **WHEN** SQL authentication is requested without `MSSQL_PASSWORD`
- **THEN** the CLI fails before opening a connection and does not print a
  password value

#### Scenario: Query execution
- **WHEN** the user enters a supported semicolon-terminated SDBL SELECT
- **THEN** the console prints native T-SQL, execution time, textual columns,
  rows, and row count and remains available after recoverable errors

#### Scenario: Defense in depth
- **WHEN** the MSSQL provider is deployed
- **THEN** documentation requires a SQL login whose effective permissions are
  limited to SELECT because read-only application intent is not authorization

### Requirement: Preserve trusted CLI diagnostic layout
Argument diagnostics SHALL render the built-in short usage layout with
real line breaks. Diagnostics SHALL escape dynamic text before it reaches
the terminal. The missing PostgreSQL legacy plaintext opt-in SHALL retain
its stable plain-text code, summary, cause, and remediation fields.

#### Scenario: Missing plaintext opt-in
- **WHEN** legacy PostgreSQL plaintext mode is requested without its
  explicit insecure opt-in flag
- **THEN** stderr includes `OPEN_SDBL_CLI_PG_PLAINTEXT_OPT_IN_REQUIRED`,
  explains the cause, and names the legacy opt-in, canonical alternative,
  and verified default without ANSI styling or a full manual

#### Scenario: External error text
- **WHEN** an argument or runtime error field contains terminal control
  characters or bidirectional formatting characters
- **THEN** they appear in escaped textual form and the built-in line
  breaks remain readable

### Requirement: Construct date values
The compiler SHALL accept `ДАТАВРЕМЯ`/`DATETIME` with integer year, month, and
day components followed by optional hour, minute, and second components. It
SHALL validate the calendar value and generate a typed date expression for
PostgreSQL and MSSQL. MSSQL generation SHALL apply the configured `_YearOffset`
when the expression participates in a source-backed query and SHALL remove that
offset from projected logical output.

#### Scenario: Date-only constructor
- **WHEN** `ДАТАВРЕМЯ` receives year, month, and day
- **THEN** the omitted time is midnight and generated SQL contains a typed date
  rather than an untyped user-concatenated literal

#### Scenario: Date-time constructor
- **WHEN** `DATETIME` receives all six valid integer components
- **THEN** generated SQL preserves the exact hour, minute, and second

#### Scenario: Invalid constructor
- **WHEN** component count, numeric form, range, calendar date, or offset MSSQL
  year is invalid
- **THEN** compilation returns a positional diagnostic and emits no SQL

### Requirement: Calculate beginning-of-period values
`НАЧАЛОПЕРИОДА`/`BEGINOFPERIOD` SHALL compile a date expression and bilingual
minute, hour, day, week, ten-day, month, quarter, half-year or year to equivalent
native SQL on both providers in projections and predicates. Week starts Monday
until regional first-weekday metadata is available. A known unsupported period
(`СЕКУНДА`) SHALL yield `Syntax`; an unknown name yields `UnsupportedFeature`.

#### Scenario: Virtual-table period expressions
- **WHEN** a virtual table accepts a period
- **THEN** `ДАТАВРЕМЯ` and date parameters are valid, as are `НАЧАЛОПЕРИОДА`,
  `КОНЕЦПЕРИОДА` and `ДОБАВИТЬКДАТЕ` nested over them. `ДОБАВИТЬКДАТЕ` accepts a
  numeric literal or parameter count. Compilation uses the physical storage date
  domain.

#### Scenario: Nested date constructor
- **WHEN** `НАЧАЛОПЕРИОДА` wraps a `ДАТАВРЕМЯ` expression
- **THEN** the nested typed date is truncated to the requested boundary

#### Scenario: Source field boundary
- **WHEN** a source-backed projection or filter applies `НАЧАЛОПЕРИОДА` to a
  date field
- **THEN** generated SQL evaluates the function in the database and preserves
  MSSQL year-offset semantics

#### Scenario: Virtual-table date argument
- **WHEN** `Обороты(НАЧАЛОПЕРИОДА(&П, МЕСЯЦ), КОНЕЦПЕРИОДА(&П, МЕСЯЦ))`
  is compiled with a date value for `&П`
- **THEN** both bounds render the inlined date in the storage domain,
  truncated to the month and extended to its last second

#### Scenario: Unknown period
- **WHEN** the second argument is absent or is not a supported period identifier
- **THEN** compilation returns a positional diagnostic and emits no SQL

#### Scenario: Second period
- **WHEN** `НАЧАЛОПЕРИОДА(Дата, СЕКУНДА)` is compiled
- **THEN** compilation fails with a `Syntax` diagnostic at the period token

### Requirement: Compile IN-list predicates

The compiler SHALL accept bilingual `В`/`IN` after a scalar expression and a
non-empty parenthesized, comma-separated list of scalar expressions. It SHALL
preserve list order, compile each member using the left operand's type context,
and emit an SQL `IN (...)` predicate for PostgreSQL and MSSQL.

#### Scenario: Several predefined catalog values
- **WHEN** a predicate uses
  `В (ЗНАЧЕНИЕ(Справочник.бит_СтатусыОбъектов.Утвержден), ЗНАЧЕНИЕ(Справочник.бит_СтатусыОбъектов.ДополнительныеУсловияПоДоговору_Проверен))`
- **THEN** generated SQL compares the left operand with both resolved catalog
  `_IDRRef` lookup expressions in the same order

#### Scenario: English alias and typed literals
- **WHEN** a predicate uses `IN` with one or more scalar literals
- **THEN** each literal uses the target dialect and the left field's resolved
  physical type

#### Scenario: Empty or malformed list
- **WHEN** `В`/`IN` is followed by an empty list, a trailing comma, or no closing
  parenthesis
- **THEN** compilation returns a positional diagnostic and emits no SQL

### Requirement: Alias projected query columns
The `open-sdbl` query compiler SHALL accept an explicit `КАК`/`AS` alias after
each supported projection expression and SHALL expose that alias as the stable
logical result label in PostgreSQL and MSSQL output.

#### Scenario: Field and dereference aliases
- **WHEN** direct and one-hop reference-property projections are followed by
  explicit aliases
- **THEN** generated SQL and `CompiledQuery.columns` use the requested aliases
  instead of the underlying field-path labels

#### Scenario: Compound projection alias
- **WHEN** an explicitly aliased logical field expands into several physical
  SQL columns
- **THEN** every member receives a unique deterministic label derived from the
  requested alias and its existing compound-member suffix

#### Scenario: Missing projection alias
- **WHEN** `КАК`/`AS` is not followed by a contextual identifier
- **THEN** compilation returns a positional diagnostic and no SQL is produced

### Requirement: Query authoritative tabular sections
The `open-sdbl` query compiler SHALL accept a document or catalog source shaped
as `<kind>.<object>.<section>`. It SHALL resolve the parent object through
DBNames and Config, resolve the section by a nested Config descriptor and its
exact DBNames `VT` entry, and require the resulting
`<parent-physical-table>_VT<number>` or its exact configuration-extension
`X[digits]` variants in SchemaStorage and the live catalog.

#### Scenario: Joined document tabular section
- **WHEN** a document tabular section is joined to another metadata source by
  its `Ссылка` field, the opposing field is a compound reference, and fields
  are selected with explicit aliases
- **THEN** generated SQL reads the exact tabular-section table, uses its owner
  reference in the JOIN, compares both the reference payload and the
  authoritative target-type discriminator, and preserves the requested output
  labels

#### Scenario: Reference property from a tabular section
- **WHEN** a tabular-section field or owner reference has one authoritative
  SchemaStorage reference target and a target property is selected
- **THEN** the existing reusable one-hop LEFT JOIN resolves that property

#### Scenario: Extended tabular-section storage
- **WHEN** the canonical tabular-section table is absent and SchemaStorage plus
  the live catalog contain exact `X[digits]` variants
- **THEN** fields are resolved from an authoritative variant and generated SQL
  reads all exact variants through one deterministic relation

#### Scenario: Inline SchemaStorage declaration
- **WHEN** SchemaStorage declares a section as
  `{"VT<number>","I",0,"<parent>",...}`
- **THEN** metadata resolution exposes the canonical
  `<parent>_VT<number>` table, its declared columns, and the implied
  `<parent>_IDRRef` owner reference

#### Scenario: Standard tabular-section fields
- **WHEN** the section table declares its parent reference and numbered line
  field
- **THEN** they are queryable as `Ссылка`/`ID` and
  `НомерСтроки`/`LineNo` respectively

#### Scenario: Invalid tabular-section mapping
- **WHEN** the parent, nested descriptor, exact `VT` entry, SchemaStorage table,
  or live table is missing or ambiguous
- **THEN** compilation returns a specific diagnostic without guessing from
  similarly prefixed physical tables

### Requirement: Compile metadata value expressions

The compiler SHALL accept `ЗНАЧЕНИЕ`/`VALUE` with exactly one
`<kind>.<object>.<value>` metadata path for catalog and enumeration kinds. It
SHALL resolve the object and value through the metadata snapshot and permit the
expression in projections and predicates.

#### Scenario: Enumeration value
- **WHEN** a query uses
  `ЗНАЧЕНИЕ(Перечисление.бит_ВидыСтатусовОбъектов.Статус)`
- **THEN** PostgreSQL and MSSQL SQL contain the enumeration GUID in physical 1C
  byte order as a typed binary expression

#### Scenario: Catalog predefined value
- **WHEN** a query uses
  `ЗНАЧЕНИЕ(Справочник.бит_СтатусыОбъектов.Утвержден)`
- **THEN** generated SQL returns `_IDRRef` from the resolved catalog table by
  equality on `_PredefinedID` and the stable metadata GUID

#### Scenario: Hierarchical symbolic name
- **WHEN** a catalog value name contains underscores such as
  `ДополнительныеУсловияПоДоговору_Проверен`
- **THEN** the complete symbolic name is resolved exactly as one path component
  without splitting or inspecting presentation data

#### Scenario: Invalid value expression
- **WHEN** the path shape, kind, object, value, live table, or required physical
  columns are unsupported, absent, or ambiguous
- **THEN** compilation returns a positional diagnostic and emits no SQL

### Requirement: Detect the MSSQL dialect level at connection
When connecting to Microsoft SQL Server the CLI SHALL read
`SERVERPROPERTY('ProductVersion')`, map major versions below 11 to the
`Sql2008` level and 11 or above to `Sql2012`, print the chosen level and the
server version, and use that level for every compiled query. The
`--mssql-dialect 2008|2012` option SHALL override detection and SHALL be
rejected for other providers or values.

#### Scenario: SQL Server 2008 R2
- **WHEN** the server reports product version `10.50.6000.34`
- **THEN** the console prints the `2008` level and `НАЧАЛОПЕРИОДА` queries
  execute without error 195

#### Scenario: Explicit override
- **WHEN** the user passes `--mssql-dialect 2008` against SQL Server 2019
- **THEN** the console compiles with the `Sql2008` level and the query results
  equal those of the default level

### Requirement: Compile cast expressions
`ВЫРАЗИТЬ`/`CAST` SHALL accept one expression and `СТРОКА(n)`, `ЧИСЛО(p,s)`,
`БУЛЕВО`, `ДАТА` or a tabular metadata object. Scalar casts use native conversions
on both providers and report the target kind. Metadata casts require a reference
field and guard its value by runtime type. One following `.Field` MAY dereference
through a type-guarded join reusing the presentation cache. Unsupported targets,
invalid non-reference arguments or deeper paths SHALL give positional diagnostics.

#### Scenario: Bounded string
- **WHEN** a query projects `ВЫРАЗИТЬ(Комментарий КАК СТРОКА(500))`
- **THEN** PostgreSQL SQL uses `substring(… from 1 for 500)`, MSSQL SQL uses
  `CONVERT(nvarchar(500), …)`, and the column kind is a string of length 500

#### Scenario: Narrowed dereference
- **WHEN** a query projects `ВЫРАЗИТЬ(Регистратор КАК Документ.Заказ).Дата`
  from a universal reference field
- **THEN** generated SQL joins the document table on `RRRef` with an `RTRef`
  guard and projects its date column

#### Scenario: Fixed target mismatch
- **WHEN** a field references exactly one catalog and the cast names a
  different object
- **THEN** compilation fails with a positional diagnostic

### Requirement: Render boolean predicates on MSSQL
When a boolean field, boolean literal, or boolean cast appears in a predicate
position (`WHERE`, `ON`, or an operand of `AND`, `OR`, `NOT`), generated
T-SQL SHALL compare it with `0x01`/`0x00` so that SQL Server accepts it;
PostgreSQL SQL SHALL keep the bare boolean form.

#### Scenario: Bare boolean field
- **WHEN** a query filters with `ГДЕ Проведен И Код = "A"`
- **THEN** MSSQL SQL contains `([t].[_posted] = 0x01)` and PostgreSQL SQL
  contains the bare column

### Requirement: Compile conditional expressions
`ВЫБОР КОГДА <predicate> ТОГДА <value> … [ИНАЧЕ <value>] КОНЕЦ` / `CASE WHEN …
THEN … [ELSE …] END` SHALL work wherever scalars are accepted, as native SQL
`CASE` with predicate conditions on both providers. Branch kinds SHALL match the
first non-wildcard kind or yield a positional diagnostic. Different reference
targets/widths widen to one runtime-typed payload over their union of targets.
Omitted `ИНАЧЕ` yields `NULL`.

#### Scenario: Conditional projection
- **WHEN** a query projects `ВЫБОР КОГДА Проведен ТОГДА "Да" ИНАЧЕ "Нет" КОНЕЦ`
- **THEN** both dialects emit `CASE WHEN … THEN … ELSE … END`, MSSQL compares
  the boolean field with `0x01` in the condition, and the column kind is string

#### Scenario: Conditional predicate on MSSQL
- **WHEN** `ГДЕ ВЫБОР КОГДА Сумма > 0 ТОГДА ИСТИНА ИНАЧЕ ЛОЖЬ КОНЕЦ` is
  compiled for MSSQL
- **THEN** the generated predicate compares the `CASE` expression with `0x01`

#### Scenario: References to different objects
- **WHEN** one branch yields a document reference and another a catalog
  reference
- **THEN** both branches are rendered as `RTRef ‖ RRRef` payloads and the
  column kind is a runtime-typed reference targeting both objects

#### Scenario: Incompatible branches
- **WHEN** one branch yields a number and another a string
- **THEN** compilation fails with a positional diagnostic at the second branch

### Requirement: Compile default-value expressions
The compiler SHALL accept bilingual `ЕСТЬNULL(<value>, <fallback>)` /
`ISNULL(…)` and SHALL render it as `COALESCE(value, fallback)` on both
providers. The column kind SHALL be the value's kind, or the fallback's kind
when the value is the `NULL` literal, and the two kinds SHALL be compatible;
reference operands SHALL be widened by the same rule as `ВЫБОР` branches.

#### Scenario: Default after an outer join
- **WHEN** a query projects `ЕСТЬNULL(Остатки.КоличествоОстаток, 0)` over a
  left join
- **THEN** generated SQL contains `COALESCE(…, 0)` and the column kind is
  number

#### Scenario: Date default on MSSQL
- **WHEN** `ЕСТЬNULL(Дата, ДАТАВРЕМЯ(1, 1, 1))` is projected with a non-zero
  year offset
- **THEN** the `DATEADD(year, -offset, …)` correction wraps the whole
  `COALESCE` exactly once

### Requirement: Compile pattern predicates
The compiler SHALL accept `<value> [НЕ] ПОДОБНО <pattern> [СПЕЦСИМВОЛ
<escape>]` / `[NOT] LIKE … [ESCAPE …]` in predicate positions and SHALL
render `LIKE` with the pattern passed through unchanged on both providers,
adding `ESCAPE` when supplied and `NOT` when negated. The operands SHALL have
the string kind or a wildcard kind. Using the operator as a projected value
or with non-string operands SHALL fail with a positional diagnostic.

#### Scenario: Bracket class pattern
- **WHEN** a query filters with `Код ПОДОБНО "[0-9]%"`
- **THEN** PostgreSQL and MSSQL SQL both contain `LIKE` with the literal
  pattern `[0-9]%` and no rewritten pattern

#### Scenario: Negated pattern with an escape character
- **WHEN** a query filters with `Наименование НЕ ПОДОБНО "%\_%" СПЕЦСИМВОЛ "\"`
- **THEN** generated SQL wraps the `LIKE … ESCAPE …` predicate in `NOT (…)`

### Requirement: Aggregate arbitrary scalar expressions
`СУММА`, `СРЕДНЕЕ`, `МИНИМУМ`, `МАКСИМУМ`, and `КОЛИЧЕСТВО([РАЗЛИЧНЫЕ] …)`
SHALL accept any scalar expression as their argument. `СУММА`, `СРЕДНЕЕ`,
and `КОЛИЧЕСТВО` SHALL report a number kind; `МИНИМУМ`/`МАКСИМУМ` SHALL
report the argument's kind and SHALL aggregate the payload of a reference
expression on both providers. `СРЕДНЕЕ` SHALL render as `AVG` and SHALL
refuse `РАЗЛИЧНЫЕ` and `*` as `СУММА` does. Aggregates nested in aggregates
SHALL fail with a positional diagnostic.

#### Scenario: Conditional sum
- **WHEN** a query projects `СУММА(ВЫБОР КОГДА Вид = ЗНАЧЕНИЕ(…) ТОГДА Сумма ИНАЧЕ 0 КОНЕЦ)`
- **THEN** generated SQL contains `SUM(CASE WHEN … END)` and the column kind
  is number

#### Scenario: Distinct count of an expression
- **WHEN** a query projects `КОЛИЧЕСТВО(РАЗЛИЧНЫЕ НАЧАЛОПЕРИОДА(Дата, МЕСЯЦ))`
- **THEN** generated SQL contains `COUNT(DISTINCT …)` over the period
  expression

#### Scenario: Grouped average
- **WHEN** a query projects `СРЕДНЕЕ(Т.Цена * Т.Количество) КАК Среднее`
  in a grouped branch
- **THEN** generated SQL contains `AVG(…)` over the product and the column
  kind is number

### Requirement: Compile named query parameters
Named `&Имя` parameters SHALL work wherever scalars are accepted, match
case-insensitively and inline typed dialect literals. Scalar parameters render for
the other operand’s column type without a kind check, like written literals; their
column kind follows the supplied value. Date parameters SHALL work as
virtual-table periods and any parameter in virtual-table conditions.

#### Scenario: Parameter literal encodings
- **WHEN** the compiler inlines a `ParameterValue`
- **THEN** it supports `NULL`, booleans, decimals from unscaled integer and scale,
  strings, MSSQL year-offset dates, 16-byte references with an `RTRef` guard
  against runtime-typed fields, raw binary and lists in `В`/`IN`. Empty lists
  yield an always-false predicate; `NULL` elements render as `NULL`.

#### Scenario: Date and reference parameters
- **WHEN** `ГДЕ Дата >= &Начало И Склад = &Склад` is compiled with a date and
  a catalog reference value for MSSQL with a non-zero year offset
- **THEN** generated SQL contains the shifted date literal and the 16-byte
  binary literal compared with the warehouse `RRRef`

#### Scenario: List parameter
- **WHEN** `Склад В (&Склады)` is compiled with a list of two references
- **THEN** generated SQL contains `IN (0x…, 0x…)` in list order

#### Scenario: Virtual-table period parameter
- **WHEN** `РегистрСведений.Курсы.СрезПоследних(&Период, Валюта = &Валюта)` is
  compiled with a date and a reference value
- **THEN** the slice uses the date literal as its period bound and the
  reference literal in its condition

### Requirement: Compile empty references
The compiler SHALL accept `ЗНАЧЕНИЕ(<Вид>.<Объект>.ПустаяСсылка)` /
`VALUE(<Kind>.<Object>.EmptyRef)` for every metadata kind that has a
reference table and SHALL render it as a 16-byte zero binary literal whose
kind is a fixed reference to that object.

#### Scenario: Empty document reference
- **WHEN** a query filters with `Заказ = ЗНАЧЕНИЕ(Документ.Заказ.ПустаяСсылка)`
- **THEN** generated SQL compares the order `RRRef` with sixteen zero bytes
  and the expression kind is a reference to the order document

### Requirement: Compare references with output-format binary values
The compiler SHALL accept a binary literal or a `Binary` parameter as the
other operand of `=`, `<>`, or `В`/`IN` against a reference field when its
length matches the field's output format: 16 bytes for a single-member
reference and 20 bytes (`RTRef ‖ RRRef`) for a runtime-typed field, in which
case the comparison SHALL be split into member comparisons. Any other length
SHALL fail with a positional diagnostic naming the expected form.

#### Scenario: Pasting a printed recorder
- **WHEN** a query filters with `Регистратор = 0x<40 hex digits>` copied from
  the console output of a runtime-typed field
- **THEN** generated SQL compares `_RTRef` with the first four bytes and
  `_RRRef` with the remaining sixteen

#### Scenario: Wrong width
- **WHEN** a 16-byte literal is compared with a runtime-typed field
- **THEN** compilation fails with a positional diagnostic that names the
  20-byte form

### Requirement: Manage console query parameters
The console SHALL store SDBL literals with `\set <Имя> <литерал>`, list original
text and value kind via `\params`, remove a parameter via `\unset <Имя>` and print
syntax for bare `\set`. Literals include numbers, strings, `ИСТИНА`/`ЛОЖЬ`,
`NULL`, `ДАТАВРЕМЯ(…)`, `0x…`, `ЗНАЧЕНИЕ` of an enumeration value or empty
reference, and parenthesized lists of these. Execution SHALL pass only referenced
parameters and preserve compiler diagnostics.

#### Scenario: Stored parameter used by a query
- **WHEN** the user enters `\set Период ДАТАВРЕМЯ(2024, 1, 1)` and then a
  query referencing `&Период`
- **THEN** the query compiles with the stored date and the generated SQL
  contains the date literal

#### Scenario: Listing parameters
- **WHEN** the user enters `\params` after setting a date and a list
- **THEN** the console prints one line per parameter with its name, the
  literal as entered, and its kind

#### Scenario: Stale parameter
- **WHEN** a stored parameter is not referenced by the next query
- **THEN** the query compiles without an unused-parameter diagnostic

#### Scenario: Missing parameter
- **WHEN** a query references a parameter that was never set
- **THEN** the console prints the compiler's positional parameter diagnostic
  and remains available

### Requirement: Compile grouped branches
`СГРУППИРОВАТЬ ПО <keys>`/`GROUP BY` SHALL follow the branch filter, with optional
`ИМЕЮЩИЕ <predicate>`/`HAVING`. Each key SHALL be a one-hop field path, projection
alias or expression textually equal to a projected expression. Every non-aggregate
projection SHALL match a key or yield a positional diagnostic. Grouped ordering is
limited to keys and projection aliases. Grouping with `ПОЛНОЕ СОЕДИНЕНИЕ` SHALL
fail.

#### Scenario: Physical grouping and aggregate scope
- **WHEN** a grouped branch is rendered
- **THEN** SQL groups on all physical members of reference keys and physical
  columns of inline key presentations. `HAVING` compiles as a predicate allowing
  aggregates. Aggregates are allowed in grouped projection `ВЫБОР` branches and
  rejected in `ГДЕ`, `ПО` and grouping keys.

#### Scenario: Grouped sum over a reference key
- **WHEN** a query projects `Номенклатура, СУММА(Количество)` and groups by
  `Номенклатура`
- **THEN** both dialects emit `GROUP BY` over the `_RTRef` and `_RRRef`
  members of the field and project the one-column reference payload

#### Scenario: Ungrouped projection
- **WHEN** a grouped query projects a field that is neither aggregated nor a
  key
- **THEN** compilation fails with a positional diagnostic at that field

#### Scenario: Having predicate
- **WHEN** a query groups by `Склад` and filters with
  `ИМЕЮЩИЕ СУММА(Количество) > 100`
- **THEN** generated SQL contains `HAVING SUM(…) > 100` and no aggregate in
  `WHERE`

#### Scenario: Aggregate inside a conditional projection
- **WHEN** a grouped query projects
  `ВЫБОР КОГДА СУММА(Количество) > 0 ТОГДА "Есть" ИНАЧЕ "Нет" КОНЕЦ`
- **THEN** generated SQL contains the `CASE` with `SUM(…)` in its condition

#### Scenario: Dereferenced key with a presentation
- **WHEN** a query groups by `Номенклатура.Родитель` and projects
  `ПРЕДСТАВЛЕНИЕ(Номенклатура.Родитель)`
- **THEN** generated SQL joins the parent through the shared reference join
  and groups by the joined key and presentation columns

### Requirement: Compile nested query sources
A source `(<query>) [КАК] <alias>` in `ИЗ` or any join SHALL compile
independently. Its output columns and kinds become derived fields. Nested queries
MAY use unions, grouping, joins, `ПЕРВЫЕ`, `РАЗЛИЧНЫЕ` and inline presentations.
Deferred presentations and `*` SHALL be refused. Enclosing-only identifiers give
positional diagnostics. Nested statements SHALL count toward parser depth and work
budget.

#### Scenario: Ordering a derived source
- **WHEN** a nested query specifies final ordering
- **THEN** every branch must have `ПЕРВЫЕ`. Ordering of a nested union is dropped
  because branches have their own limits and the union has none.

#### Scenario: Dereferencing a derived column
- **WHEN** the derived kind is a reference
- **THEN** a fixed single target supports one-hop dereference via the shared join
  cache. A runtime-typed column uses composite-reference rules with its known
  targets as declared candidates.

#### Scenario: Grouped nested source joined to a catalog
- **WHEN** a query joins `(ВЫБРАТЬ Номенклатура, СУММА(Количество) КАК Итог ИЗ … СГРУППИРОВАТЬ ПО Номенклатура) КАК Т`
  to `Справочник.Номенклатура` on `Т.Номенклатура = Н.Ссылка`
- **THEN** both dialects emit the nested statement as a parenthesized derived
  table with the alias, and `Т.Итог` is projected as a number column

#### Scenario: Dereference through a derived reference
- **WHEN** the outer query projects `Т.Номенклатура.Наименование`
- **THEN** generated SQL left-joins the catalog on the derived reference
  column and projects its description

#### Scenario: First N as a source
- **WHEN** a nested source is `ВЫБРАТЬ ПЕРВЫЕ 10 Ссылка, Дата ИЗ Документ.Заказ УПОРЯДОЧИТЬ ПО Дата УБЫВ`
- **THEN** MSSQL emits `TOP (10) … ORDER BY` and PostgreSQL emits
  `ORDER BY … LIMIT 10` inside the derived table

#### Scenario: Correlated reference
- **WHEN** a nested query's filter names a field of the outer source
- **THEN** compilation fails with a positional diagnostic at that field

#### Scenario: Nested union of limited branches
- **WHEN** `ВЫБРАТЬ ПЕРВЫЕ 10 Д.Ссылка КАК Ссылка ПОМЕСТИТЬ ВТ ИЗ Документ.X КАК Д ОБЪЕДИНИТЬ ВСЕ ВЫБРАТЬ ПЕРВЫЕ 10 Д.Ссылка ИЗ Документ.Y КАК Д УПОРЯДОЧИТЬ ПО Ссылка;`
  is compiled
- **THEN** the definition compiles with a limit on each branch and no
  `ORDER BY`

#### Scenario: Nested union with an unlimited branch
- **WHEN** one branch of an ordered nested union has no `ПЕРВЫЕ`
- **THEN** compilation fails with a positional diagnostic

### Requirement: Compile subquery membership predicates
The compiler SHALL accept `<expr> [НЕ] В (<query>)` / `[NOT] IN (SELECT …)` with
one compatible column and `<expr> НЕ В (<list>)`. Scalars render as `[NOT] IN
(…)`. Reference operands compare `RRRef`: runtime-typed left with fixed subquery
adds an `RTRef` guard; fixed left with runtime-typed subquery filters it by that
`RTRef`; two runtime-typed sides compare payloads. Extra subquery columns SHALL
give a positional diagnostic.

#### Scenario: Reference membership
- **WHEN** a query filters with `Номенклатура В (ВЫБРАТЬ Ссылка ИЗ Справочник.Номенклатура ГДЕ ПометкаУдаления)`
  on a fixed-target field
- **THEN** generated SQL compares the field's `RRRef` with `IN (SELECT …)`
  over the catalog `_IDRRef`

#### Scenario: Guarded membership
- **WHEN** the left operand is a runtime-typed reference and the subquery
  projects catalog references
- **THEN** generated SQL wraps the `IN` predicate with an `RTRef` equality
  for that catalog

#### Scenario: Negated list
- **WHEN** a query filters with `Код НЕ В ("1", "2")`
- **THEN** generated SQL contains `NOT IN ('1', '2')`

### Requirement: Compile temporary-table batches
Semicolon-separated batches SHALL accept `ПОМЕСТИТЬ <Имя>`/INTO or `ДОБАВИТЬ
<Имя>`/ADD after the first selection list, optional trailing `ИНДЕКСИРОВАТЬ ПО
<поля>`/INDEX BY or `ИНДЕКСИРОВАТЬ ПО НАБОРАМ ((…), …)`/INDEX BY SETS with
optional УНИКАЛЬНО/UNIQUE, and `УНИЧТОЖИТЬ <Имя>`/DROP. Index fields SHALL name
output labels and emit no SQL. Each statement charges the work budget; more than
64 SHALL yield `WorkBudgetExceeded`.

#### Scenario: Defining, appending and dropping CTEs
- **WHEN** a batch creates or changes a temporary table
- **THEN** CTEs are `vt1`, `vt2`, … in definition order. `INTO` uses nested-query
  rules (no `*`, no deferred presentations, ordering only with `ПЕРВЫЕ`). `ADD`
  rebinds via `SELECT … FROM <previous> UNION ALL <statement>` after checking
  column count, compatible positional kinds, identical reference targets and
  width; `NULL` is compatible with anything. `DROP` emits nothing and hides the
  name for reuse.

#### Scenario: Reading a visible temporary table
- **WHEN** `ИЗ <Имя> [КАК <Псевдоним>]` appears as a bare identifier, including in
  joins, nested queries or `В (ВЫБРАТЬ …)`
- **THEN** the derived source exposes stored columns and kinds, defaulting the
  alias to the table name. Definitions retain storage dates so the final MSSQL
  projection corrects dates once.

#### Scenario: Final batch result
- **WHEN** compilation reaches the last statement
- **THEN** the single output statement’s `WITH` contains exactly its reachable
  CTEs in ascending order. Final `INTO` or `ADD` returns one `Количество` row
  counting rows placed or appended; final `DROP` returns no statement.

#### Scenario: Define and read a temporary table
- **WHEN** a batch is `ВЫБРАТЬ Ссылка КАК Товар, СУММА(Количество) КАК Итог ПОМЕСТИТЬ Обороты ИЗ … СГРУППИРОВАТЬ ПО Ссылка; ВЫБРАТЬ Т.Товар, Т.Итог ИЗ Обороты КАК Т ГДЕ Т.Итог > 0`
- **THEN** both dialects emit `WITH "vt1" AS (…) SELECT … FROM "vt1" AS "Т" WHERE …`
  with the dialect's identifier quoting and the columns `Товар` (reference)
  and `Итог` (number)

#### Scenario: Append rows
- **WHEN** a second statement is `ВЫБРАТЬ Наименование КАК Наименование ДОБАВИТЬ ВТ ИЗ Справочник.Услуги`
  after `ВТ` was placed from `Справочник.Товары` with one string column
- **THEN** the batch defines `vt2 AS (SELECT "Наименование" FROM "vt1" UNION ALL SELECT … )`,
  later reads of `ВТ` use `vt2`, and the `WITH` list carries `vt1` before
  `vt2`

#### Scenario: Structure mismatch on append
- **WHEN** `ДОБАВИТЬ` appends two columns to a one-column table or a
  reference column of another target
- **THEN** compilation fails with a `TemporaryTable` diagnostic at the
  `ДОБАВИТЬ` token and no SQL is produced

#### Scenario: Placement count
- **WHEN** the batch ends with a `ПОМЕСТИТЬ` statement
- **THEN** the generated statement is `WITH … SELECT COUNT(*) AS "Количество" FROM "vtN"`
  with one number column labelled `Количество`

#### Scenario: Drop and redefine
- **WHEN** a batch drops `ВТ` and then places `ВТ` again
- **THEN** the second definition succeeds as a new CTE, a read between the
  drop and the redefinition fails with a `TemporaryTable` diagnostic, and a
  batch ending with the drop yields no statement

#### Scenario: Unreachable definition omitted
- **WHEN** the final statement reads only `ВТ2` while `ВТ1` was placed
  earlier and is not referenced by `ВТ2`
- **THEN** the `WITH` list contains only the CTE of `ВТ2`

#### Scenario: Index clause ignored
- **WHEN** a definition ends with `ИНДЕКСИРОВАТЬ ПО НАБОРАМ ((Код, Наименование) УНИКАЛЬНО, (Артикул))`
- **THEN** the batch compiles without any index SQL, and a field absent
  from the selection list fails with a `TemporaryTable` diagnostic at that
  field

#### Scenario: Definition restrictions
- **WHEN** a `ПОМЕСТИТЬ` statement projects `*`, requests a deferred
  presentation, orders without `ПЕРВЫЕ`, or appears inside a nested query
- **THEN** compilation fails with a positional diagnostic

### Requirement: Manage temporary tables across compilations
`open-sdbl` SHALL expose `TempTablesManager`, a plain value retaining definitions
across compilations (name, CTE name, SQL, columns, dependencies, visibility). It
SHALL expose visible names and CompiledColumns, `contains`, `is_empty` and
`clear`. The first definition binds dialect and snapshot; a different dialect
yields `TemporaryTable` and a different snapshot yields `SnapshotMismatch`. A
manager SHALL hold at most 256 definitions.

#### Scenario: Sharing temporary tables across API calls
- **WHEN** `QueryCompiler::compile_batch(source, &options, &mut manager)` or
  `Prepared::compile_batch(snapshot, &options, &mut manager)` compiles a batch
- **THEN** visible definitions are available, successful compilation alone commits
  definitions/drops, and a final `УНИЧТОЖИТЬ` returns `Ok(None)`.
  `QueryCompiler::prepare_with(source, &manager)` collects presentation targets
  with visible tables.

#### Scenario: Private temporary-table manager
- **WHEN** `compile`, `compile_with`, `prepare`, `compile_with_presentations` or
  `Prepared::compile` accepts a batch
- **THEN** the manager is private to the call and a batch returning no rows gives
  a `TemporaryTable` diagnostic

#### Scenario: Definition reused by a later batch
- **WHEN** an application compiles `ВЫБРАТЬ … ПОМЕСТИТЬ ВТ ИЗ … ГДЕ Дата > &Период`
  with a bound `Период` and then compiles `ВЫБРАТЬ Т.Дата ИЗ ВТ КАК Т`
  with the same manager and no parameters
- **THEN** the second SQL contains the first definition with the inlined
  date literal and no unused-parameter diagnostic is raised

#### Scenario: Failed batch leaves the manager unchanged
- **WHEN** a batch places `ВТ1` and then fails on its second statement
- **THEN** the manager still lists the tables it had before the call

#### Scenario: Manager listing
- **WHEN** an application iterates `manager.tables()` after placing and
  appending to `ВТ`
- **THEN** it sees one entry `ВТ` with the columns and kinds of the first
  definition

#### Scenario: Batch without rows through compile
- **WHEN** an application calls `compile` on `УНИЧТОЖИТЬ ВТ`
- **THEN** compilation fails with a `TemporaryTable` diagnostic

### Requirement: Materialize temporary tables through an opt-in host callback
An opt-in batch path SHALL compile in order and call the host once per `ПОМЕСТИТЬ`
or `ДОБАВИТЬ` selection with SQL and projected kinds. The manager SHALL retain
returned typed rows so later statements avoid rereading the source. Final
placement reports that callback’s row count; final ordinary selection returns SQL
for host execution; final `УНИЧТОЖИТЬ` returns no result. Existing `compile_batch`
calls retain CTE-only behavior.

#### Scenario: Source changes after placement
- **WHEN** a host returns a row `Before` for `ПОМЕСТИТЬ ВТ`, changes the source row to `After`, then compiles a read of `ВТ`
- **THEN** that read uses a literal `Before` row and never contains the source table query

#### Scenario: Dependent placement and append
- **WHEN** a batch places `ВТ1`, places `ВТ2` from `ВТ1`, and appends a further row to `ВТ2`
- **THEN** the host receives one selection per placement or append, in order, and the resulting `ВТ2` contains only the rows returned by those selections

#### Scenario: Drop, redefinition, and failure
- **WHEN** a batch drops `ВТ`, then reads it before redefining it
- **THEN** compilation fails with `TemporaryTable` and the manager remains as it was before the failed batch

#### Scenario: Typed empty and null rows
- **WHEN** the callback returns no rows or a `NULL` under a supported projected column kind
- **THEN** the retained relation preserves the declared column type and cardinality for both SQL dialects

#### Scenario: Invalid or excessive host rows
- **WHEN** the callback returns a row of the wrong width, a value incompatible with its column kind, an unsupported column kind, or more retained bytes than the manager budget
- **THEN** compilation fails with `TemporaryTable` without committing the batch's manager changes

#### Scenario: Later missing session parameter
- **WHEN** the first statement places rows but a later statement requires an absent session parameter
- **THEN** the compiler reports the missing parameter before invoking the placement callback and leaves the manager unchanged

#### Scenario: Host read fails
- **WHEN** the placement callback reports a database error
- **THEN** that error is propagated unchanged and the manager remains unchanged

#### Scenario: SQL Server date offset
- **WHEN** SQL Server uses a nonzero `_YearOffset` and a placement projects a date
- **THEN** the callback SQL projects the logical 1C date, while later SQL stores the value in the physical date domain

### Requirement: Manage console temporary tables
The console SHALL keep one `TempTablesManager` per session and run all statements
through `prepare_with` and `Prepared::compile_batch`. It SHALL execute and display
emitted statements, including a placement’s `Количество` row, or print names
dropped when none is emitted. `\tables` lists visible names and column
labels/kinds. `\refresh` clears the manager with a notice; source completion
offers visible names.

#### Scenario: Batch entered statement by statement
- **WHEN** the user enters a `ПОМЕСТИТЬ` statement terminated by `;` and
  then a query reading that table terminated by `;`
- **THEN** the first shows a `Количество` row, the second executes the
  `WITH` statement, and `\tables` lists the table in between

#### Scenario: Drop notice
- **WHEN** the user enters `УНИЧТОЖИТЬ ВТ;`
- **THEN** the console prints that `ВТ` was dropped, executes no SQL, and
  `\tables` no longer lists it

#### Scenario: Refresh clears definitions
- **WHEN** the user enters `\refresh` after placing a table
- **THEN** the console reloads metadata, prints that temporary tables were
  cleared, and `\tables` reports none

### Requirement: Widen reference equalities in join conditions
Unequal-width reference join keys SHALL compare `RTRef ‖ RRRef` payloads. A fixed
reference gains its target type number before the identifier; a composite
concatenates `_RTRef` and `_RRRef`; a runtime-typed derived or temporary column
stays as stored. The widened expression SHALL mark the join anchor. Equal-width
operands retain direct comparison.

#### Scenario: Fixed reference joined to a temporary-table column
- **WHEN** a catalog is joined to a temporary table on `Д.Ссылка = П.Ссылка`
  where `П.Ссылка` was placed from a composite register field
- **THEN** both dialects compare the catalog's type number concatenated
  with `_IDRRef` against the payload column, and the join matches rows

#### Scenario: Composite field joined to a derived column
- **WHEN** a register's composite `Объект` is joined to a grouped nested
  source's `Документ` column that was projected from the same composite field
- **THEN** generated SQL compares `_RTRef ‖ _RRRef` with the derived column
  instead of failing with a missing-target diagnostic

#### Scenario: Payload against payload
- **WHEN** two temporary tables are joined on runtime-typed columns
- **THEN** generated SQL compares the two columns directly

### Requirement: Dereference references inside join conditions
A join condition SHALL accept one-hop fixed single-target dereferences of the
joined or earlier sources anywhere. When used, each source’s dereference joins
SHALL group in parentheses next to its relation so every `ON` can see them.
Without a dereference the join list stays flat. A `ПОЛНОЕ [ВНЕШНЕЕ] СОЕДИНЕНИЕ`
with a dereferencing condition SHALL give a positional diagnostic.

#### Scenario: Tabular section joined through its owner
- **WHEN** a query joins `Документ.Корреспонденция.Корреспонденты КАК К`
  to `Справочник.ДокументыПредприятия КАК Д` on `К.Ссылка.Основание = Д.Ссылка`
- **THEN** both dialects emit the tabular section grouped with a `LEFT JOIN`
  of its owner document and compare the owner's `Основание` column with the
  catalog identifier in the `ON` clause

#### Scenario: Earlier source dereferenced in a later condition
- **WHEN** the third source of a chain is joined on a property of the first
  source's reference field
- **THEN** the first source is rendered as a group with its dereference
  join and the third `ON` references that join's alias

#### Scenario: Flat rendering preserved
- **WHEN** no join condition dereferences a reference
- **THEN** the generated SQL is identical to the SQL generated before this
  change

### Requirement: Dereference composite reference fields
One-hop dereference SHALL support composite `_RTRef`/`_RRRef` fields and
runtime-typed derived or temporary columns. Use declared SchemaStorage targets
when present, otherwise all reference-kind metadata objects with the attribute.
Skip candidates lacking it. No candidates SHALL yield `UnknownField`; more than
the 256-table SQL Server statement limit SHALL yield `UnsupportedFeature` naming
`ВЫРАЗИТЬ`. Presentation of the result or a second hop SHALL yield
`UnsupportedFeature`.

#### Scenario: Composite candidate columns
- **WHEN** multiple candidate targets provide the attribute
- **THEN** `LEFT JOIN` each candidate via the shared join key guarded by type
  number. `CASE` on reference type selects its column or `NULL` for other types.
  Attribute variants must agree or yield a positional diagnostic. Use widest
  string length, number without precision, or a runtime-typed reference payload
  with the union of targets.

#### Scenario: Any-reference field dereferenced by attribute scan
- **WHEN** a query projects `Связь.СвязанныйОбъект.РегистрационныйНомер`
  from a register whose `СвязанныйОбъект` declares no targets and two
  catalogs define `РегистрационныйНомер`
- **THEN** both dialects left-join each catalog on `_RRRef` with an `_RTRef`
  type guard and project `CASE WHEN _RTRef = <type1> THEN … WHEN _RTRef =
  <type2> THEN … END` as a string column

#### Scenario: Declared multi-target field
- **WHEN** a query filters on `Регистратор.Номер` of a register whose
  recorder declares three document targets
- **THEN** only the declared documents are joined, each with its type
  guard, and the filter compares the `CASE` value

#### Scenario: Temporary-table payload column
- **WHEN** a temporary table placed from a composite field is read with
  `Т.Ссылка.Наименование`
- **THEN** the payload column is split into its type and identifier parts
  for the guarded joins and the `CASE` value

#### Scenario: Many candidates
- **WHEN** an any-reference field of a real configuration is dereferenced
  to an attribute defined by 94 objects
- **THEN** every candidate is joined and the server plans the statement,
  as the platform answers such a query

#### Scenario: Too many candidates
- **WHEN** an any-reference field is dereferenced to an attribute defined
  by more objects than one statement can join
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic that
  suggests narrowing the field with `ВЫРАЗИТЬ`

### Requirement: Manage console session parameters
`\session <Имя> [=] <литерал>` SHALL store any literal accepted by `\set`. Bare
`\session` lists literal text and value kind; `\session clear` forgets all;
malformed arguments print syntax. Every query SHALL receive all session
parameters, including unused ones without error. A referenced `\set` parameter
takes precedence over the same session name.

#### Scenario: Session parameter used by a query
- **WHEN** the user enters `\session ТекущийПользователь = "Иванов"` and
  then a query referencing `&ТекущийПользователь`
- **THEN** the query compiles with the stored string

#### Scenario: Unreferenced session parameter
- **WHEN** a stored session parameter is not referenced by the next query
- **THEN** the query compiles without a diagnostic

### Requirement: Manage console access restrictions
`\restrict <Вид.Объект[.ТабличнаяЧасть]> <условие>` SHALL resolve the table or
section in the snapshot at entry and store the condition by target. Bare
`\restrict` lists targets and conditions, marking those derived from current-user
roles; `\restrict clear` forgets all. Operator entries SHALL replace earlier
entries at their target and have typed origin. Derived restrictions SHALL never
replace typed ones.

#### Scenario: Using stored restrictions
- **WHEN** a batch is compiled
- **THEN** the console passes only restrictions requested by the prepared batch
  and the session parameters. `Restriction` diagnostics display like other
  compiler diagnostics. Without stored restrictions a `РАЗРЕШЕННЫЕ` query runs
  unfiltered.

#### Scenario: Restricted query
- **WHEN** the user enters `\restrict Справочник.Номенклатура Организация =
  &Орг`, a matching `\session Орг …`, and then
  `ВЫБРАТЬ РАЗРЕШЕННЫЕ … ИЗ Справочник.Номенклатура`
- **THEN** the generated SQL wraps the catalog in the restricted derived
  table

#### Scenario: Restriction for an unread table
- **WHEN** a stored restriction names a table the next query does not read
- **THEN** the query compiles without a diagnostic

#### Scenario: Unknown target
- **WHEN** the user enters `\restrict Справочник.Нет Код = "1"`
- **THEN** the console prints the metadata lookup error and stores nothing

#### Scenario: Typed restriction over a derived one
- **WHEN** the operator types `\restrict` for a target `\as` derived
- **THEN** the typed condition replaces it and the listing no longer
  marks that target as derived

### Requirement: Calculate end-of-period values
The compiler SHALL accept `КОНЕЦПЕРИОДА`/`ENDOFPERIOD` with a date
expression and the nine periods of `НАЧАЛОПЕРИОДА` and SHALL render the
last second of the period on PostgreSQL and both MSSQL dialect levels:
the beginning of the next period minus one second, where a ten-day period
ends on the 10th, the 20th, or the last day of the month and a week ends
on Sunday. The result kind SHALL be date.

#### Scenario: End of month
- **WHEN** `КОНЕЦПЕРИОДА(ДАТАВРЕМЯ(2020, 2, 10), МЕСЯЦ)` is compiled
- **THEN** the SQL evaluates to `2020-02-29 23:59:59` on both providers

#### Scenario: End of ten-day period
- **WHEN** `КОНЕЦПЕРИОДА(Дата, ДЕКАДА)` is applied to `2020-06-15` and to
  `2020-02-29`
- **THEN** the results are `2020-06-20 23:59:59` and `2020-02-29 23:59:59`

### Requirement: Shift dates by periods
`ДОБАВИТЬКДАТЕ`/`DATEADD` SHALL shift a date by bilingual second, minute, hour,
day, week, ten-day, month, quarter, half-year or year using a numeric expression,
field or parameter count. Month-based shifts clamp to the target month’s last day.
Fractional counts round half away from zero for second through week and month, and
truncate toward zero for ten-day, quarter, half-year and year. Result kind is
date; counts outside number, parameter or unknown kind SHALL give `Syntax`.

#### Scenario: Month-end clamping
- **WHEN** `ДОБАВИТЬКДАТЕ(ДАТАВРЕМЯ(2020, 1, 31, 23, 59, 59), МЕСЯЦ, 1)`
  is compiled
- **THEN** the SQL evaluates to `2020-02-29 23:59:59` on both providers

#### Scenario: Fractional count
- **WHEN** `ДОБАВИТЬКДАТЕ(Дата, ДЕНЬ, 1.5)` and `ДОБАВИТЬКДАТЕ(Дата, ГОД,
  1.5)` are compiled
- **THEN** the first adds two days and the second adds one year

#### Scenario: Count from a field
- **WHEN** `ДОБАВИТЬКДАТЕ(Т.Дата, ДЕНЬ, Т.Количество)` is compiled for a
  numeric field
- **THEN** generated SQL adds the field's rounded value in days

### Requirement: Compute date differences
`РАЗНОСТЬДАТ`/`DATEDIFF` SHALL return numeric signed boundaries crossed between
two dates as SQL Server `DATEDIFF` does, for bilingual second, minute, hour, day,
month, quarter or year. Earlier second dates yield negative counts. `НЕДЕЛЯ`,
`ДЕКАДА` and `ПОЛУГОДИЕ` SHALL give `Syntax`. Seconds, minutes and hours MUST
avoid 32-bit overflow across the full 1C date range on both providers. MSSQL SHALL
apply any year offset to obtain logical dates before subtraction.

#### Scenario: Boundary counting
- **WHEN** `РАЗНОСТЬДАТ(ДАТАВРЕМЯ(2020, 12, 31, 23, 59, 59), ДАТАВРЕМЯ(2021, 1, 1), ДЕНЬ)`
  is compiled
- **THEN** the SQL evaluates to `1` on both providers, and `ГОД` gives `1`

#### Scenario: Seconds over the full range
- **WHEN** `РАЗНОСТЬДАТ(ДАТАВРЕМЯ(1, 1, 1), ДАТАВРЕМЯ(2021, 3, 15, 10, 30, 30), СЕКУНДА)`
  is compiled
- **THEN** the SQL evaluates to `63751401030` on both providers

#### Scenario: Unsupported unit
- **WHEN** `РАЗНОСТЬДАТ(А, Б, НЕДЕЛЯ)` is compiled
- **THEN** compilation fails with a `Syntax` diagnostic at the unit token

### Requirement: Extract date parts
Both providers SHALL support `ГОД`, `КВАРТАЛ`, `МЕСЯЦ`, `ДЕНЬГОДА`, `ДЕНЬ`,
`НЕДЕЛЯ`, `ДЕНЬНЕДЕЛИ`, `ЧАС`, `МИНУТА`, `СЕКУНДА` and English equivalents on a
date field or date-kind expression. Return the integer calendar part (quarter 1–4,
day of year or month as requested); on MSSQL use the logical date after
year-offset correction. Non-date input SHALL give `Syntax`. The functions SHALL
nest with other date functions and work as `GROUP BY` keys.

#### Scenario: Week and weekday numbering
- **WHEN** a query extracts `НЕДЕЛЯ` or `ДЕНЬНЕДЕЛИ`
- **THEN** weekdays run Monday 1 through Sunday 7 regardless of server settings.
  Weeks begin Monday, the week containing January 1 is week 1, and numbering
  restarts on January 1.

#### Scenario: Grouping by year
- **WHEN** `ВЫБРАТЬ ГОД(Т.Дата) КАК Год, КОЛИЧЕСТВО(*) КАК Н ИЗ … СГРУППИРОВАТЬ ПО ГОД(Т.Дата)`
  is compiled
- **THEN** generated SQL projects and groups by the year expression and the
  column kind is number

#### Scenario: Platform week numbering
- **WHEN** `НЕДЕЛЯ(Дата)` is applied to 2021-01-03, 2021-01-04, 2024-12-30,
  and 2025-01-01
- **THEN** the results are 1, 2, 53, and 1 on both providers

#### Scenario: Weekday under a year offset
- **WHEN** `ДЕНЬНЕДЕЛИ(Дата)` and `ГОД(Дата)` are compiled for MSSQL with
  year offset 2000
- **THEN** generated SQL applies `DATEADD(year, -2000, …)` to the column
  before taking the parts

### Requirement: Test reference types with the REFS operator
`<поле> ССЫЛКА <Вид>.<Объект>` / `<field> REFS <Kind>.<Object>` SHALL work
wherever comparisons are supported. The operand MAY be a direct field, a one-hop
reference property or `ВЫРАЗИТЬ(<поле> КАК <Вид>.<Объект>)` to the same target.
The cast retains that type and otherwise yields NULL, so the test applies to the
field. A different fixed target or non-reference operand SHALL give Syntax.
Source-free statements SHALL reject REFS.

#### Scenario: Reference type evidence
- **WHEN** a REFS predicate tests a composite field, runtime-typed nested column
  or fixed field of the requested table
- **THEN** compare the composite type member to the target database type number,
  compare the first four payload bytes, or return constant true respectively.
  Fixed-target truth includes the empty reference.

#### Scenario: Composite attribute
- **WHEN** `ГДЕ Т.Объект ССЫЛКА Справочник.Товары` is compiled for a
  composite attribute
- **THEN** generated SQL compares `Т._Fld<N>_RTRef` with the catalog's
  type number on both providers

#### Scenario: Fixed-target attribute
- **WHEN** `ГДЕ Т.Клиент ССЫЛКА Справочник.Клиенты` is compiled for an
  attribute typed with that catalog only
- **THEN** generated SQL contains a true predicate, and naming another
  catalog fails with a `Syntax` diagnostic

#### Scenario: Value position
- **WHEN** `ВЫБОР КОГДА Т.Объект ССЫЛКА Справочник.Товары ТОГДА 1 ИНАЧЕ 0 КОНЕЦ`
  is compiled
- **THEN** the type test is the `CASE` condition

#### Scenario: Cast operand
- **WHEN** `ГДЕ ВЫРАЗИТЬ(Т.Объект КАК Справочник.Товары) ССЫЛКА Справочник.Товары`
  is compiled for a composite attribute
- **THEN** generated SQL compares the attribute's type member with the
  catalog's type number, as the uncast field would

### Requirement: Compute query totals
Top-level `ИТОГИ`/TOTALS SHALL emit platform linear traversal: optional
`ОБЩИЕ`/OVERALL row, then a group total before its rows recursively at each
control point. Groups follow first appearance in the ordered result; details
retain order. Each total carries current and enclosing keys, aggregates its
group’s result columns and sets other columns to `NULL`.
`CompileOptions::totals_level(true)` SHALL append numeric `__level` matching
`Уровень()`; the console enables it.

#### Scenario: Totals syntax and targets
- **WHEN** a statement ends in `ИТОГИ [<поле> [КАК Псевдоним], …] ПО [ОБЩИЕ]
  [<контрольная точка> [ПЕРИОДАМИ(<период>[, <дата>[, <дата>]])] [КАК Псевдоним],
  …]` or `TOTALS … BY [OVERALL] …`
- **THEN** a totals field is an expression over aggregates of result columns. A
  bare aggregate targets its argument column; an expression targets its alias.
  Unknown result aliases give `Syntax`; later fields for a column win.

#### Scenario: Totals validation
- **WHEN** `ПЕРИОДАМИ`, a placement or a nested query accompanies totals
- **THEN** `ПЕРИОДАМИ` requires a date control point and date literals or
  parameters and leaves rows unchanged. Combining totals with
  `ПОМЕСТИТЬ`/`ДОБАВИТЬ` gives `Syntax`. Nested totals or a control point outside
  the result columns give `UnsupportedFeature`.

#### Scenario: Overall and one level
- **WHEN** `ВЫБРАТЬ Т.Родитель КАК Родитель, Т.Наименование КАК Имя,
  Т.Цена КАК Цена ИЗ … УПОРЯДОЧИТЬ ПО Т.Цена УБЫВ ИТОГИ СУММА(Цена) ПО
  ОБЩИЕ, Родитель` is executed
- **THEN** the first row has `NULL` parent and name and the total price,
  each parent's total row precedes its items, parents appear in the
  order of their most expensive item, and the level column reads `0`,
  `1`, `2`

#### Scenario: Totals without fields
- **WHEN** `ИТОГИ ПО Родитель` is executed
- **THEN** each total row carries the parent and `NULL` in the other
  columns

#### Scenario: Union and TOP inputs
- **WHEN** the statement has `ОБЪЕДИНИТЬ ВСЕ` or `ПЕРВЫЕ 3` and totals
- **THEN** the totals are computed over the union rows, or the three
  selected rows, respectively

#### Scenario: Temporary table
- **WHEN** `ПОМЕСТИТЬ ВТ … ИТОГИ СУММА(Цена) ПО ОБЩИЕ` is compiled
- **THEN** compilation fails with a `Syntax` diagnostic at the `ИТОГИ`
  token

### Requirement: Compute hierarchy totals
`ИЕРАРХИЯ` or `ТОЛЬКО ИЕРАРХИЯ` SHALL apply to one fixed single-target reference
control point for a hierarchical catalog. `Parent` lookup SHALL include extension
and base tables. Sibling folders follow first appearance of any row beneath them.
Ignore a plain key on the same column immediately before the hierarchy key. A
second hierarchy key yields `UnsupportedFeature`; a nonhierarchical target yields
`Syntax`. `ParentID`/`OwnerID` also accept `Родитель`/`Parent` and
`Владелец`/`Owner`.

#### Scenario: Hierarchy traversal and aggregation
- **WHEN** `ИЕРАРХИЯ` is requested
- **THEN** before value rows, emit one total per ancestor folder of the values
  present, aggregating the folder’s own rows and all descendants. `ТОЛЬКО
  ИЕРАРХИЯ` instead groups values by parent folder and emits hierarchy rows only
  for folders above those parents.

#### Scenario: Hierarchy levels
- **WHEN** a hierarchy total, group or detail row is emitted
- **THEN** a folder’s level is its tree depth. A group is one deeper than the
  preceding hierarchy row (its folder, or its own row for a folder with rows
  beneath). A detail is one deeper than its group. `ОБЩИЕ` shifts all these levels
  by one.

#### Scenario: Hierarchy totals
- **WHEN** `… ПО Товар ИЕРАРХИЯ` is executed over items of folders
  `Мебель` ⊃ {`Стол`, `Кухня` ⊃ {`Табурет`}} ordered by name
- **THEN** the rows are the `Мебель` hierarchy total (level 0), the
  `Кухня` hierarchy total (1), the `Табурет` group total (2) and detail
  (3), then the `Стол` group total (1) and detail (2)

#### Scenario: Only hierarchy
- **WHEN** `… ПО Товар ТОЛЬКО ИЕРАРХИЯ` is executed over the same rows
- **THEN** the rows are the `Мебель` hierarchy total (level 0, all
  three items), the `Кухня` group total (1) with `Табурет` beneath it
  (2), and the `Мебель` group total (1) with `Стол` beneath it (2)

#### Scenario: Parent alias
- **WHEN** a query projects `Т.Родитель` from a hierarchical catalog
- **THEN** it resolves to the `_ParentIDRRef` column

### Requirement: Compile type literals and the value-type function
`ТИП(Строка | Число | Дата | Булево | <Вид>.<Объект>)` / `TYPE(String | Number |
Date | Boolean | …)` SHALL yield a Type constant; invalid arguments give Syntax.
`ТИПЗНАЧЕНИЯ(<выражение>)` / `VALUETYPE(…)` SHALL yield a Type expression; UUID,
binary or unclassified inputs give UnsupportedFeature. Both functions work
source-free when their argument does. Comparisons and `В (…)` use the five-byte
TypeValue encoding.

#### Scenario: Determining a value’s type
- **WHEN** `ТИПЗНАЧЕНИЯ` inspects a composite field
- **THEN** read `_TYPE` and, for references, the table number from `_RTRef` or the
  single reference target. For a derived composite use the `_TYPE` column beside
  the payload; for a runtime-typed payload without it use its prefix. Primitive or
  fixed-reference fields, literals, bound parameters and expressions yield their
  constant type. `NULL` or an unbound parameter yields the `NULL` type, never SQL
  `NULL`.

#### Scenario: Console type names
- **WHEN** the console renders a `Type` column
- **THEN** it displays `Null`, `Неопределено`, `Булево`, `Число`, `Строка`, `Дата`
  or the referenced object’s `<Вид>.<Имя>`

#### Scenario: Composite attribute
- **WHEN** `ГДЕ ТИПЗНАЧЕНИЯ(Т.Объект) = ТИП(Справочник.Товары)` is
  compiled for a composite attribute
- **THEN** the predicate compares the encoded type, built from
  `_Fld<N>_TYPE` and `_Fld<N>_RTRef`, with `0x0800000035`

#### Scenario: Projected type
- **WHEN** `ВЫБРАТЬ ТИПЗНАЧЕНИЯ(Т.Объект), ТИПЗНАЧЕНИЯ(Т.Цена), ТИП(Строка)`
  is compiled
- **THEN** the columns are of kind `Type`, the first reads the members,
  the second is `0x0300000000` unless the price is `NULL`, and the third
  is the constant `0x0500000000`

#### Scenario: Rejected argument
- **WHEN** `ТИП(УникальныйИдентификатор)` is compiled
- **THEN** compilation fails with a `Syntax` diagnostic

### Requirement: Compile the undefined literal
`НЕОПРЕДЕЛЕНО`/`UNDEFINED` SHALL have kind `Undefined` and render as SQL `NULL`.
`<выражение> = НЕОПРЕДЕЛЕНО` SHALL test the expression’s type, matching only an
undefined value, including in a composite. For kinds unable to hold undefined it
returns constant false (`<>` true). The literal is compatible with every kind like
`NULL` in `ВЫБОР`, `ЕСТЬNULL` and `ОБЪЕДИНИТЬ`; a column consisting solely of it
reports `Undefined`.

#### Scenario: Composite filter
- **WHEN** `ГДЕ Т.Объект = НЕОПРЕДЕЛЕНО` is compiled
- **THEN** generated SQL compares the encoded type of the field with
  `0x0100000000`

#### Scenario: Fixed field
- **WHEN** `ГДЕ Т.Цена = НЕОПРЕДЕЛЕНО` is compiled
- **THEN** generated SQL contains a false predicate and no diagnostic

### Requirement: Order by computed expressions
`УПОРЯДОЧИТЬ ПО`/`ORDER BY` SHALL accept supported expressions as well as field
paths and aliases. For physical expressions it SHALL emit the expression with
written key order and `ВОЗР`/`УБЫВ` direction. Joined, grouped and union branches
requiring projected keys SHALL use their unprojected-field diagnostic for
expression keys. `ИТОГИ` SHALL project expression keys as hidden columns for
wrapper ordering. Type ordering follows encoding: undefined, primitives,
references by table number.

#### Scenario: Conditional ordering
- **WHEN** `… УПОРЯДОЧИТЬ ПО ВЫБОР КОГДА Цена > 10 ТОГДА 0 ИНАЧЕ 1 КОНЕЦ, Имя`
  is compiled for a single-source branch
- **THEN** generated SQL orders by that `CASE` and then by the name

#### Scenario: Ordering by a type
- **WHEN** `… УПОРЯДОЧИТЬ ПО ТИПЗНАЧЕНИЯ(Т.Объект), Имя` is executed over
  a composite attribute
- **THEN** the rows come out grouped by type in the platform's order

#### Scenario: Expression key in a joined branch
- **WHEN** an expression key is used in a branch with a join
- **THEN** compilation fails with `UnsupportedFeature` and the message
  that the ordering key must occur in the projection

### Requirement: Test compound fields for NULL
`ЕСТЬ [НЕ] NULL` / `IS [NOT] NULL` SHALL accept a compound field — a
composite attribute or a runtime-typed reference — and SHALL render the
test on one representative physical member: the `_TYPE` discriminator
when the field has one, otherwise the `RRRef` value member. A compound
field with neither member SHALL keep reporting that it can be projected
but not used in expressions.

#### Scenario: Composite attribute of a present row
- **WHEN** `ВЫБОР КОГДА Т.Объект ЕСТЬ NULL ТОГДА 1 ИНАЧЕ 0 КОНЕЦ` is
  executed over rows of the catalog itself
- **THEN** every row answers `0`, because the discriminator is always
  written

#### Scenario: Composite attribute of a missing join row
- **WHEN** the same test is applied to the composite attribute of a
  `ЛЕВОЕ СОЕДИНЕНИЕ` whose row is absent
- **THEN** the answer is `1`, and `ЕСТЬ НЕ NULL` answers `0`

### Requirement: Compile range predicates
The compiler SHALL accept `<выражение> [НЕ] МЕЖДУ <нижняя> И <верхняя>` /
`<expression> [NOT] BETWEEN <lower> AND <upper>` wherever comparisons are
accepted, with any supported scalar expressions as the value and the
bounds, and SHALL render `BETWEEN` / `NOT BETWEEN`. The bounds SHALL be
inclusive, reversed bounds SHALL select no rows, and a `NULL` value SHALL
not match, as on the platform.

#### Scenario: Numeric range
- **WHEN** `ГДЕ Т.Цена МЕЖДУ 8 И 22` is compiled
- **THEN** generated SQL is `(… BETWEEN 8 AND 22)` and the rows with the
  bound values are selected

#### Scenario: Negated range over expressions
- **WHEN** `ГДЕ Т.Цена НЕ МЕЖДУ Т.Цена - 1 И Т.Цена + 1` is compiled
- **THEN** generated SQL is `(NOT (… BETWEEN … AND …))`

### Requirement: Compile hierarchy membership
`<поле> [НЕ] В ИЕРАРХИИ (<список> | <запрос>)` / `<field> [NOT] IN HIERARCHY (…)`
SHALL work wherever `В` is accepted. Membership includes seeds and descendants
through `_ParentIDRRef`; `НЕ` negates it. A catalog without a live parent column
uses plain membership. The tested field SHALL reference exactly one catalog; seeds
must be constants or a subquery. Other targets or field seeds yield
`UnsupportedFeature`. Statements defining temporary tables SHALL refuse the
predicate.

#### Scenario: Recursive hierarchy descent
- **WHEN** a membership predicate needs descendants
- **THEN** emit one statement-level recursive CTE per predicate, `WITH RECURSIVE`
  on PostgreSQL or `WITH` on SQL Server, tested via `EXISTS` so a `NULL` seed
  cannot swallow the result

#### Scenario: Folder subtree
- **WHEN** `ГДЕ Т.Ссылка В ИЕРАРХИИ (ВЫБРАТЬ Г.Ссылка ИЗ Справочник.Товары КАК Г ГДЕ Г.Наименование = "Мебель")`
  is executed over a catalog whose `Мебель` folder holds `Кухня`
- **THEN** the rows are `Мебель`, `Кухня`, and every item beneath them

#### Scenario: Item seed
- **WHEN** the seed is an item rather than a folder
- **THEN** only that item is selected

#### Scenario: Empty reference
- **WHEN** the seed is the empty reference of the catalog
- **THEN** every row of the catalog is selected, because every chain of
  parents ends at the empty reference

#### Scenario: Catalog without a hierarchy
- **WHEN** the target catalog has no parent column
- **THEN** the predicate is plain membership in the seeds

### Requirement: Compile the scalar string and arithmetic functions
The compiler SHALL translate supported string and numeric functions per dialect,
check arity at parse time and report `Syntax` for wrong argument kinds while
accepting `NULL` and unclassified values. String functions return string and
others number. PostgreSQL SQL SHALL fit the minimum server version and cast 1C
extension character columns to `text` before the call.

#### Scenario: Scalar function repertoire
- **WHEN** an SDBL expression calls a supported function
- **THEN** accept `ПОДСТРОКА(x, n, m)`, `ДлинаСтроки(x)`, `СокрЛП(x)`, `СокрЛ(x)`,
  `СокрП(x)`, `ВРег(x)`, `НРег(x)`, `Лев(x, n)`, `Прав(x, n)`, `СтрНайти(x, s)`,
  `СтрЗаменить(x, s, r)`, `Окр(x[, n])`, `Цел(x)`, `Sqrt`, `Exp`, `Log`, `Log10`,
  `Pow`, `Cos`, `Sin`, `Tan`, `ACos`, `ASin` and `ATan` and their English
  spellings. `Log` is natural and `Log10` decimal. `Окр` rounds half away from
  zero including negative scales; `Цел` truncates toward zero.

#### Scenario: String functions
- **WHEN** `ПОДСТРОКА(Т.Наименование, 2, 3)`, `Лев(Т.Наименование, 3)`,
  and `СтрНайти(Т.Наименование, "ан")` are compiled
- **THEN** PostgreSQL renders `substring(… from 2 for 3)`,
  `substring(… from 1 for 3)`, and `position('ан' in …)`, and the results
  match the platform row for row

#### Scenario: Trailing spaces
- **WHEN** `ДлинаСтроки("  а  ")` is compiled
- **THEN** the answer is 5 on both providers, so SQL Server cannot use
  `LEN` alone

#### Scenario: Wrong argument kind
- **WHEN** `ВРег(Т.Цена)` is compiled
- **THEN** compilation fails with a `Syntax` diagnostic naming the
  expected kind

### Requirement: Group register virtual tables by the dimensions in use
`Остатки` and `Обороты` SHALL answer one row per combination of the
dimensions the statement resolves against the source, summing their
resources over every other dimension, as the platform does. A statement
that resolves no dimension SHALL get exactly one row. A dimension named
only inside the virtual table's own condition SHALL not add a grouping
level. Every virtual table SHALL also be accepted without its argument
list, which is how the platform writes it when no argument is given.

#### Scenario: One dimension of two
- **WHEN** `ВЫБРАТЬ О.Товар, О.КоличествоОборот ИЗ РегистрНакопления.Продажи.Обороты КАК О`
  is executed over a register with dimensions `Товар` and `Клиент`
- **THEN** there is one row per товар, its turnover summed over клиенты

#### Scenario: No dimension
- **WHEN** only a resource is selected
- **THEN** there is exactly one row holding the turnover of the register

#### Scenario: Condition on an unread dimension
- **WHEN** the virtual table's condition filters by `Клиент` and the
  statement selects only the resource
- **THEN** there is one row, filtered but not grouped

### Requirement: Compile turnovers by period
`РегистрНакопления.X.Обороты(Начало, Конец, Периодичность, Условие)` SHALL
accept a calendar periodicity from `Секунда` to `Год`, written as a bare
period name, and SHALL group the turnovers by the beginning of the period
each record falls into, exposing it as the `Период` field. The grouping
SHALL apply even when the statement never reads `Период`, as the platform
answers one row per period. `Регистратор` and `Запись` SHALL be an
`UnsupportedFeature` diagnostic.

#### Scenario: Monthly turnovers
- **WHEN** `ВЫБРАТЬ О.Период, О.Товар, О.КоличествоОборот ИЗ РегистрНакопления.Продажи.Обороты(, , Месяц, ) КАК О`
  is executed
- **THEN** there is one row per month and товар, the period being the
  first day of the month

#### Scenario: Period never read
- **WHEN** only the resource is selected from a monthly turnover table
- **THEN** there is still one row per month

#### Scenario: Recorder periodicity
- **WHEN** the periodicity is `Регистратор`
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic

### Requirement: Compile the balance-and-turnovers table
`РегистрНакопления.X.ОстаткиИОбороты(Начало, Конец, Периодичность,
МетодДополненияПериодов, Условие)` SHALL expose dimensions and per-resource
`НачальныйОстаток`, `Приход`, `Расход`, `Оборот` and `КонечныйОстаток` for balance
registers. Sum all five across unread dimensions. Turnover-only registers SHALL be
refused; periodicity and period completion method yield `UnsupportedFeature`.

#### Scenario: Opening and closing balance
- **WHEN** a balance-and-turnovers read specifies a period
- **THEN** opening is signed movement before `Начало`. Receipts and expenses split
  `[Начало, Конец)` movements by record kind; turnover is their difference and
  closing is opening plus turnover.

#### Scenario: Whole register
- **WHEN** `ВЫБРАТЬ О.Товар, О.КоличествоПриход, О.КоличествоКонечныйОстаток ИЗ РегистрНакопления.Продажи.ОстаткиИОбороты КАК О`
  is executed
- **THEN** there is one row per товар with its receipts and closing
  balance

#### Scenario: Interval
- **WHEN** the table is read over `[2024-02-01, 2024-05-01)`
- **THEN** the opening balance holds the movements before February and
  the closing balance adds the turnover of the interval

#### Scenario: Periodicity
- **WHEN** a periodicity is given
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic

### Requirement: Compile turnovers by recorder
`РегистрНакопления.X.Обороты` SHALL accept `Регистратор` and `Запись` as
its periodicity. `Регистратор` SHALL group the turnovers by the period
and the recorder of the records and SHALL expose the `Период` and
`Регистратор` fields; `Запись` SHALL additionally group by and expose
`НомерСтроки`, so each register record answers its own row. Neither
grouping SHALL be dropped when the statement does not read the columns.
`НомерСтроки` SHALL stay unavailable under `Регистратор`, as on the
platform.

#### Scenario: Turnovers of each document
- **WHEN** `ВЫБРАТЬ О.Период, О.Регистратор, О.КоличествоОборот ИЗ РегистрНакопления.Продажи.Обороты(, , Регистратор, ) КАК О`
  is executed
- **THEN** there is one row per document and dimension combination in use

#### Scenario: Each record
- **WHEN** the periodicity is `Запись`
- **THEN** `НомерСтроки` is available and each register record answers
  its own row

### Requirement: Walk reference paths of any depth
A field path SHALL follow any number of single-target references, joining each
target to the preceding alias and reading the last segment from the final table.
Identical hops within a branch share one join. Paths work in projections, `ГДЕ`,
`СГРУППИРОВАТЬ ПО` and `УПОРЯДОЧИТЬ ПО` wherever one hop works. Continuation
through a composite reference SHALL give `UnsupportedFeature` naming the field
because no single table determines the next hop.

#### Scenario: Two hops
- **WHEN** `ВЫБРАТЬ Т.Поставщик.Родитель.Наименование ИЗ Справочник.Товары КАК Т`
  is executed
- **THEN** the answer is the name of the supplier's folder, and `NULL`
  where either reference is empty

#### Scenario: Shared prefix
- **WHEN** a query reads `Т.Поставщик.Родитель.Наименование` and
  `Т.Поставщик.Родитель.Код`
- **THEN** the generated SQL joins the supplier once and its folder once

#### Scenario: Composite in the middle
- **WHEN** the path continues through a composite reference
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic

### Requirement: Dereference standard fields through a composite reference
A dereference through a reference that admits several tables SHALL
resolve standard fields as well as attributes. SchemaStorage names no
target for such a reference, so the candidates are scanned from the
snapshot; the scan SHALL treat every accepted spelling of a standard
field as present in every reference object and leave the candidate limit
and its `ВЫРАЗИТЬ` advice unchanged.

#### Scenario: Recorder date
- **WHEN** `ВЫБРАТЬ О.Регистратор.Дата ИЗ РегистрНакопления.Продажи КАК О`
  is executed
- **THEN** the answer is the date of the document that wrote each record

#### Scenario: Parent of a composite attribute
- **WHEN** `ВЫБРАТЬ Т.Объект.Родитель ИЗ Справочник.Товары КАК Т` is
  executed over an attribute holding references to two catalogs
- **THEN** the rows whose value is a catalog with a parent answer it, and
  the others answer `NULL`

### Requirement: Keep a recorded corpus of real queries
The repository SHALL retain real 1C query texts, recorded compiler results, typed
parameter values and a configuration fixture pruned to reachable objects. Only
lexer- and parser-accepted queries qualify, excluding captions beginning with a
query keyword. Tests SHALL recompile every entry with its typed parameters rather
than untyped `NULL`, fail on any difference and assert the applicable compile
count. Entries missing required fixture metadata SHALL be marked and excluded from
that count.

#### Scenario: Unchanged compiler
- **WHEN** the corpus test runs against an unchanged compiler
- **THEN** every query produces its recorded SQL or diagnostic

#### Scenario: Improvement
- **WHEN** a change makes a previously refused query compile
- **THEN** the test fails with the difference, and the recorded result and
  the count are updated in the same commit

#### Scenario: Recording a caption
- **WHEN** the corpus is re-recorded from a configuration whose texts
  include an interface caption such as `Выбрать пользователя`
- **THEN** the caption is not recorded, because no query can be parsed
  from it

#### Scenario: Query with a typed parameter
- **WHEN** a recorded query slices a register with `&ДатаОкончания`
- **THEN** the harness binds that parameter to a date and the query
  compiles, instead of being refused for an untyped parameter

#### Scenario: Entry beyond the fixture
- **WHEN** a recorded query names a metadata object the pruned fixture
  does not carry
- **THEN** the entry is reported as inapplicable rather than as a
  compiler gap, and it is excluded from the asserted count

### Requirement: Resolve the computed standard fields
`ЭтоГруппа` / `IsFolder` SHALL resolve to the negation of the stored
`Folder` column, and `Предопределенный` SHALL resolve to the
`PredefinedID` column differing from the empty reference, because the
platform computes both rather than storing them. They SHALL answer in a
projection, a predicate, a grouping key, an ordering key and through a
reference, SHALL carry the boolean column kind, and SHALL be spelled as a
bit on SQL Server.

#### Scenario: Folders of a catalog
- **WHEN** `ВЫБРАТЬ Т.ЭтоГруппа ИЗ Справочник.Товары КАК Т ГДЕ Т.ЭтоГруппа`
  is executed over a hierarchical catalog
- **THEN** only the folders answer, with the value true, exactly as on
  the platform

#### Scenario: Predefined items
- **WHEN** `ВЫБРАТЬ Т.Предопределенный ИЗ Справочник.Товары КАК Т` is
  executed
- **THEN** only the predefined items answer true

#### Scenario: Through a reference
- **WHEN** the field is read as `Т.Поставщик.ЭтоГруппа`
- **THEN** it answers from the joined table, and `NULL` where the
  reference is empty

### Requirement: Resolve the predefined-data name
`ИмяПредопределенныхДанных`/`PredefinedDataName` SHALL derive the symbolic string
name from the owner’s predefined values and stored `PredefinedID`, yielding an
empty string for ordinary rows. It SHALL work in projections, predicates, grouping
and ordering and be refused without a `PredefinedID` column. Through a reference
it SHALL read the joined table and remain `NULL` when no row matches.

#### Scenario: Predefined items of a catalog
- **WHEN** `ВЫБРАТЬ Т.ИмяПредопределенныхДанных ИЗ Справочник.Товары КАК Т`
  is executed
- **THEN** each predefined item answers its declared name and every other
  row answers an empty string, exactly as on the platform

#### Scenario: Filtering by the name
- **WHEN** the field is compared with a declared name in `ГДЕ`
- **THEN** only the item declared under that name answers

#### Scenario: Through a reference
- **WHEN** the field is read as `Т.Поставщик.ИмяПредопределенныхДанных`
- **THEN** it answers from the joined table, and `NULL` where the
  reference is empty

#### Scenario: Object without predefined data
- **WHEN** the field is read from a document
- **THEN** the compiler reports an unknown field, as the platform does

### Requirement: Rendering a deferred presentation
A deferred presentation column that the database answers as `NULL` SHALL
stay `NULL` in the console output, because a row carrying no reference has
no presentation. A reference that no object answers SHALL keep its
unresolved marker.

#### Scenario: A row without a reference
- **WHEN** a deferred presentation column is `NULL`
- **THEN** the console prints it as `NULL`

#### Scenario: A reference no object answers
- **WHEN** the lookup finds no object for a reference
- **THEN** the console prints the unresolved marker

### Requirement: Read a single constant as its own table
A source written as `Константа.<Имя>` / `Constant.<Name>` SHALL expose the
stored value under the field name `Значение` / `Value`, not under the name
of the constant, because that is the name the platform answers to. The
field SHALL behave like any other field of the source: it SHALL project,
filter, group, order, dereference when it holds a reference, and carry the
column kind of its stored type. The separator predicates of the constant's
table SHALL apply as they do to any other source.

#### Scenario: Value of a constant
- **WHEN** `ВЫБРАТЬ К.Значение ИЗ Константа.ОсновнойТовар КАК К` is
  compiled
- **THEN** the stored value column of the constant's table is projected,
  and the result matches the platform

#### Scenario: Constant addressed by its own name
- **WHEN** `ВЫБРАТЬ К.ОсновнойТовар ИЗ Константа.ОсновнойТовар КАК К` is
  compiled
- **THEN** compilation fails with an unknown-field diagnostic, as the
  platform reports "Поле не найдено"

#### Scenario: Dereferenced constant value
- **WHEN** the constant stores a reference and
  `ВЫБРАТЬ К.Значение.Наименование ИЗ Константа.ОсновнойТовар КАК К` is
  compiled
- **THEN** the reference is joined and its description is projected

### Requirement: Qualify a source by its full metadata name
A field MAY be qualified by the full metadata name of a source that was
written without an alias, as in `ВЫБРАТЬ Справочник.Товары.Наименование ИЗ
Справочник.Товары`. When the source carries an alias, the full name SHALL
NOT resolve, because the alias replaces the name — the platform reports
"Поле не найдено" for that shape.

#### Scenario: Unaliased source qualified by its name
- **WHEN** `ВЫБРАТЬ Справочник.Товары.Наименование ИЗ Справочник.Товары` is
  compiled
- **THEN** the field resolves against that source and the result matches
  the platform

#### Scenario: Aliased source addressed by its name
- **WHEN** `ВЫБРАТЬ Т.Наименование ИЗ Справочник.Товары КАК Т ГДЕ
  Справочник.Товары.Цена > 0` is compiled
- **THEN** compilation fails, because the alias replaces the name

#### Scenario: Full name inside a subquery condition
- **WHEN** a correlated subquery selects from `Задача.ЗадачаИсполнителя`
  without an alias and its condition names
  `Задача.ЗадачаИсполнителя.Выполнена`
- **THEN** the field resolves against that source

### Requirement: Project a tabular section
A projection MAY name a tabular section of a source — `Д.Товары`,
`Д.Товары.(Поле, …)`, or `Д.Товары.*` — which the platform answers as a
nested result inside that column. `Д.Товары` SHALL select the owner
reference, the line number and every attribute of the section; the
parenthesized form SHALL select exactly the named columns; `Д.Товары.*`
SHALL select the same columns as `Д.Товары`. A section used anywhere but a
projection SHALL keep failing with `UnsupportedFeature`.

#### Scenario: Section projected whole
- **WHEN** `ВЫБРАТЬ Д.Номер, Д.Товары ИЗ Документ.Продажа КАК Д` is
  compiled
- **THEN** the query compiles and its nested result carries the rows of the
  section, matching the platform column for column

#### Scenario: Section in a predicate
- **WHEN** a `ГДЕ` names a tabular section
- **THEN** compilation fails, because a section is a table and not a value

### Requirement: Carry a unique identifier in a composite value
Mixed-type branches containing UUIDs or raw bytes SHALL compile using composite
members `_U` and `_B` respectively. Such branches carry the `Null` type tag,
matching `ТИПЗНАЧЕНИЯ`; other branches write typed zeroes to those members. This
extends the platform’s stored `_TYPE/_L/_N/_T/_S/_RTRef/_RRRef` layout for
transient query values; the platform has no stored binary member.

#### Scenario: Identifier beside a reference
- **WHEN** `ВЫБОР КОГДА Т.Цена > 5 ТОГДА УНИКАЛЬНЫЙИДЕНТИФИКАТОР(Т.Ссылка)
  ИНАЧЕ Т.Клиент КОНЕЦ` is compiled
- **THEN** the value carries the identifier in `_U`, the reference in the
  payload, and the row's type tag says which branch answered

#### Scenario: Stored binary field beside a reference
- **WHEN** a branch reads a field stored as raw bytes and another reads a
  reference
- **THEN** the bytes are carried in `_B` and the value compiles

#### Scenario: Type of such a value
- **WHEN** `ТИПЗНАЧЕНИЯ` is applied to that value
- **THEN** the identifier rows answer the `Null` type, as the platform
  answers

### Requirement: Test a tabular-section column in a predicate
Comparisons MAY use `<источник>.<Состав>.<Поле>` for a source’s tabular section
column. They SHALL compile as `EXISTS` correlated with the owner, returning the
owner once if any section row satisfies the comparison. Outside comparisons,
including projections, grouping and ordering, the path SHALL remain unsupported.

#### Scenario: Owner with several matching rows
- **WHEN** `ВЫБРАТЬ Д.Номер ИЗ Документ.Продажа КАК Д ГДЕ
  Д.Товары.Количество > 2` is compiled over a document whose section has
  two rows above two
- **THEN** that document answers once, as the platform answers, and
  `КОЛИЧЕСТВО(*)` counts it once

#### Scenario: Correlated with an outer source
- **WHEN** a subquery selects from a task and compares
  `Задача.ЗадачаИсполнителя.Предметы.Предмет` with a column of the outer
  query
- **THEN** the `EXISTS` carries both correlations

#### Scenario: Path in a projection
- **WHEN** a projection names `Д.Товары.Количество`
- **THEN** compilation fails, because a section column is not a value of
  the owner row

### Requirement: Present a ВЫБОР whose branches differ in type
`ПРЕДСТАВЛЕНИЕ` of `ВЫБОР` SHALL present each branch independently in one string
column, allowing mixed kinds. A string yields itself, a reference yields the
application plan’s presentation and `NULL` yields `NULL`. A non-field reference
expression requiring deferred presentation SHALL give `UnsupportedFeature` because
deferral applies to a whole column.

#### Scenario: String beside a reference
- **WHEN** `ПРЕДСТАВЛЕНИЕ(ВЫБОР КОГДА Т.Цена > 5 ТОГДА "нет" ИНАЧЕ
  Т.Клиент КОНЕЦ)` is compiled
- **THEN** the string rows answer the string and the reference rows answer
  the presentation of the reference, as the platform answers

#### Scenario: Composite field as the subject and a branch
- **WHEN** the `ВЫБОР` chooses by a composite reference field and falls
  back to that field
- **THEN** the presentation compiles, with the composite branch presented
  through its targets

### Requirement: Present an aggregate
`ПРЕДСТАВЛЕНИЕ` MAY take an aggregate as its argument. Such a projection
SHALL count as an aggregated projection, so the branch aggregates like any
other, whether or not it groups. A non-reference aggregate SHALL answer its
own value as text; a reference aggregate SHALL answer through the
presentation protocol, as a reference expression does.

#### Scenario: Presented count
- **WHEN** `ВЫБРАТЬ ПРЕДСТАВЛЕНИЕ(КОЛИЧЕСТВО(*)) ИЗ Справочник.Товары` is
  compiled
- **THEN** the branch aggregates and the column answers the count as text,
  as the platform answers

#### Scenario: Presented reference aggregate
- **WHEN** `ВЫБРАТЬ ПРЕДСТАВЛЕНИЕ(МАКСИМУМ(Т.Клиент)) ИЗ Справочник.Товары
  КАК Т` is compiled
- **THEN** the column carries the greatest reference for the presentation
  protocol to resolve, which answers what the platform answers

#### Scenario: Presented aggregate of a group
- **WHEN** the same projection appears beside `СГРУППИРОВАТЬ ПО`
- **THEN** every group answers its own aggregate

### Requirement: Test a composite reference in В ИЕРАРХИИ
`В ИЕРАРХИИ` MAY test a field whose value is a composite reference. The
identifier member SHALL be compared with the seeds and their descendants,
and the type member SHALL be required to equal the type of the catalog the
seeds belong to, because a value of another type is under no seed. When
the seeds' catalog has no parent column the predicate SHALL degenerate to
membership, exactly as it does for a single-target field.

#### Scenario: Composite value under a group
- **WHEN** a catalog attribute holds either a product or a client and the
  predicate names a product group as its seed
- **THEN** the rows holding a product under that group answer, and the
  rows holding a client do not

#### Scenario: Branch of unbound parameters beside a reference
- **WHEN** an alternative mixes a nested `ВЫБОР` whose branches are all
  `NULL` with a branch carrying a reference
- **THEN** the untyped branches are rendered as `NULL` of the reference
  type, so the server accepts the alternative

#### Scenario: Seeds of a catalog without hierarchy
- **WHEN** the seeds are clients, whose catalog has no parent column
- **THEN** the predicate answers the rows whose value is that client,
  as the platform answers

### Requirement: Compare a composite column of a tabular section
The `EXISTS` of a tabular-section predicate MAY compare a column stored as
a reference pair. Such a column SHALL be compared by its `RTRef ‖ RRRef`
payload, and the other side SHALL be widened to a payload as it is in any
other comparison of a composite reference. A column that is composite in
another way SHALL keep its diagnostic.

#### Scenario: Section column holding any reference
- **WHEN** a predicate compares `Задача.ЗадачаИсполнителя.Предметы.Предмет`
  with a catalog reference
- **THEN** the `EXISTS` compares the payload of the section column with
  the widened reference, and the owner answers once

#### Scenario: Section column that is not a reference pair
- **WHEN** the compared column spreads over members that are not a
  reference pair
- **THEN** compilation fails, naming the column

### Requirement: Compile system enumeration values
`ЗНАЧЕНИЕ`/`VALUE` SHALL accept bilingual two-part system enumeration paths
wherever a numeric literal is allowed, including virtual-table conditions. Unknown
types or values SHALL give `Syntax` naming them.

#### Scenario: Stored system enumeration values
- **WHEN** a supported type and member are selected
- **THEN** `ВидДвиженияНакопления`/`AccumulationRecordType` maps
  `Приход`/`Receipt` to 0 and `Расход`/`Expense` to 1;
  `ВидДвиженияБухгалтерии`/`AccountingRecordType` maps `Дебет`/`Debit` to 0 and
  `Кредит`/`Credit` to 1; `ВидСчета`/`AccountType` maps `Активный`/`Active`,
  `Пассивный`/`Passive` and `АктивноПассивный`/`ActivePassive` to 0, 1 and 2.

#### Scenario: Movement kind in a predicate
- **WHEN** `ГДЕ Т.ВидДвижения = ЗНАЧЕНИЕ(ВидДвиженияНакопления.Расход)` is compiled
- **THEN** the SQL compares the `_RecordKind` column with `1`

#### Scenario: Account kind
- **WHEN** `ВЫБОР КОГДА О.Счет.Вид = ЗНАЧЕНИЕ(ВидСчета.АктивноПассивный) ТОГДА …` is compiled
- **THEN** the dereferenced `_Kind` column of the chart of accounts is
  compared with `2`

#### Scenario: Unknown value
- **WHEN** `ЗНАЧЕНИЕ(ВидСчета.Дебет)` is compiled
- **THEN** compilation fails with a `Syntax` diagnostic that names the value

### Requirement: Expose chart-of-accounts standard fields
A chart of accounts SHALL expose `Вид`/`Kind`, `Забалансовый`/`OffBalance`
and `Порядок`/`Order` as standard fields, also through a dereference.

#### Scenario: Off-balance accounts
- **WHEN** `ГДЕ Счета.Забалансовый` is compiled over `ПланСчетов.Управленческий`
- **THEN** the SQL reads the `_OffBalance` column

### Requirement: Accept a zero row count
`ПЕРВЫЕ 0`/`TOP 0` SHALL be accepted like any other count and SHALL
render as `LIMIT 0` on PostgreSQL and `TOP (0)` on SQL Server, so the
statement answers its columns and no rows, as on the platform.

#### Scenario: Empty temporary table
- **WHEN** `ВЫБРАТЬ ПЕРВЫЕ 0 Т.Ссылка КАК Ссылка ПОМЕСТИТЬ ВТ ИЗ Справочник.Номенклатура КАК Т` is compiled
- **THEN** the PostgreSQL text ends the temporary table's statement with
  `LIMIT 0` and no diagnostic is reported

### Requirement: Expose receipts and expenses on turnovers
`РегистрНакопления.<Имя>.Обороты` of a balance register SHALL expose,
per resource, `<Ресурс>Приход` (`<Resource>Receipt`) — the sum of the
resource over the receipt records of the interval — and `<Ресурс>Расход`
(`<Resource>Expense`) — the sum over the expense records — beside
`<Ресурс>Оборот`, and SHALL sum them over the dimensions the statement
never reads like every resource column. A turnover-only register SHALL
keep exposing the turnover only.

#### Scenario: Receipts of an order
- **WHEN** `ВЫБРАТЬ О.КоличествоПриход, О.КоличествоРасход ИЗ РегистрНакопления.Заказы.Обороты(, , , Заказ = &Заказ) КАК О` is compiled
- **THEN** the SQL sums the resource over records with `_RecordKind = 0`
  for the receipt and `_RecordKind = 1` for the expense

#### Scenario: Turnover-only register
- **WHEN** `О.КоличествоПриход` is read from a turnover-only register
- **THEN** compilation fails with an `UnknownField` diagnostic

### Requirement: Accept the period and auto periodicities
The periodicity argument of `Обороты` and `ОстаткиИОбороты` SHALL accept
`Период`/`Period` and `Авто`/`Auto` and SHALL compile either like an
omitted periodicity: the table answers one row per combination of the
dimensions in use over the whole interval and exposes no `Период`
column. (`Период` is the platform's documented default; `Авто` splits by
the period fields a query reads, which the compiler refuses, so without
them it is the default too.)

#### Scenario: Turnovers for the whole period
- **WHEN** `РегистрНакопления.Продажи.Обороты(&Н, &К, Период, )` is read by товар
- **THEN** the SQL groups by товар only and applies the interval bounds

#### Scenario: Auto without period fields
- **WHEN** `РегистрНакопления.Продажи.ОстаткиИОбороты(&Н, &К, Авто, , )` is read
- **THEN** it compiles like the table without a periodicity

### Requirement: Expose the change-registration fields
The change-registration table of an object SHALL expose `Узел`/`Node` —
the exchange-plan node the change is registered for, with the reference
behaviour of any reference field — and `НомерСообщения`/`MessageNo` as
standard fields beside the registered object's key.

#### Scenario: Changes of one node
- **WHEN** `ВЫБРАТЬ И.Ссылка ИЗ Справочник.Номенклатура.Изменения КАК И ГДЕ И.Узел = &Узел И И.НомерСообщения ЕСТЬ NULL` is compiled
- **THEN** the SQL compares the node columns of the change table with
  the parameter and tests `_MessageNo` for NULL

### Requirement: Report a parameter used as a source
A parameter written where a source is expected (`ИЗ &Таблица`, or after
a join keyword) SHALL be reported as an `UnsupportedFeature` diagnostic
positioned at the parameter and stating that a table passed as a
parameter is not supported.

#### Scenario: Value table parameter
- **WHEN** `ВЫБРАТЬ Т.Номенклатура ИЗ &ТаблицаТоваров КАК Т` is compiled
- **THEN** compilation fails with `UnsupportedFeature` at `&ТаблицаТоваров`

### Requirement: Split by the fields the statement reads under Auto
`Авто`/`Auto` periodicity on `Обороты` and `ОстаткиИОбороты` SHALL expose record
period, calendar period starts, recorder and line number as dimensions. Fields
read split rows; unread fields are summed away. `ОстаткиИОбороты` SHALL refuse
balance columns with `UnsupportedFeature` when a split field is read and return
them otherwise. `Авто` accepts a period completion method.

#### Scenario: Auto split field names
- **WHEN** periodicity is `Авто`
- **THEN** `Период` gives the record period. `ПериодСекунда`, `ПериодМинута`,
  `ПериодЧас`, `ПериодДень`, `ПериодНеделя`, `ПериодДекада`, `ПериодМесяц`,
  `ПериодКвартал`, `ПериодПолугодие` and `ПериодГод` (`SecondPeriod` …
  `YearPeriod`) give period starts. `Регистратор` and `НомерСтроки` expose the
  recorder and line number.

#### Scenario: Turnovers by month and recorder
- **WHEN** `ВЫБРАТЬ О.ПериодМесяц, О.Регистратор, О.СуммаОборот ИЗ РегистрНакопления.Продажи.Обороты(&Н, &К, Авто, ) КАК О` is compiled
- **THEN** the SQL groups by the beginning of the month of the record
  period and by the recorder columns

#### Scenario: Auto without split fields
- **WHEN** the statement reads dimensions and resources only
- **THEN** the SQL is the same as without a periodicity

#### Scenario: Balance with a split field
- **WHEN** `О.Регистратор` and `О.СуммаКонечныйОстаток` are read from `ОстаткиИОбороты(&Н, &К, Авто, ДвиженияИГраницыПериода, )`
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic

### Requirement: Compile tuple membership tests
`(<expression>, <expression>, …) [НЕ] В (<query>)` SHALL accept one compatible
subquery column per expression and render `EXISTS` with one equality per column,
or `NOT EXISTS` for negation, on both dialects wherever predicates work, including
virtual-table conditions. Other tuple uses, count or kind mismatches and
multi-type references on either side SHALL yield `UnsupportedFeature`.

#### Scenario: Pair in a slice condition
- **WHEN** `РегистрСведений.Цены.СрезПоследних(&Дата, (Номенклатура, Характеристика) В (ВЫБРАТЬ С.Номенклатура, С.Характеристика ИЗ Документ.Заказ.Товары КАК С ГДЕ С.Ссылка = &Заказ))` is compiled
- **THEN** the slice's condition holds `EXISTS (SELECT 1 FROM (…) AS "__in" WHERE "__in"."Номенклатура" = … AND "__in"."Характеристика" = …)`

#### Scenario: Column count mismatch
- **WHEN** a two-item tuple is tested against a one-column subquery
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic

### Requirement: Expose accounting-register main-table fields
`РегистрБухгалтерии.<Имя>` SHALL expose `СчетДт`/`СчетКт`
(`AccountDr`/`AccountCr`) with correspondence or `Счет` (`Account`) without it,
balance dimensions/resources by name, non-balance ones as `<Имя>Дт`/`<Имя>Кт`
(`<Name>Dr`/`<Name>Cr`), attributes and `Период`, `Регистратор`, `НомерСтроки`,
`Активность`. Names SHALL derive from Config purposes and physical side suffixes
independently of column data.

#### Scenario: Debit account
- **WHEN** `ВЫБРАТЬ Т.СчетДт, Т.Сумма, Т.СуммаВалДт ИЗ РегистрБухгалтерии.Управленческий КАК Т`
  is compiled
- **THEN** the SQL reads the debit account column, the balance resource
  column, and the debit column of the non-balance resource

#### Scenario: Non-balance name without a side
- **WHEN** a non-balance resource is read as `Т.СуммаВал`
- **THEN** compilation fails with an `UnknownField` diagnostic

### Requirement: Parse accounting virtual tables with the platform's arity
`РегистрБухгалтерии.<Имя>.Остатки`, `.Обороты`, `.ОстаткиИОбороты`,
`.ОборотыДтКт` and `.ДвиженияССубконто` SHALL accept at most 4, 8, 7, 8
and 5 arguments respectively, and SHALL be reported as an
`UnsupportedFeature` diagnostic naming the table until the stage that
compiles them lands; one argument more SHALL stay a `Syntax` diagnostic.

#### Scenario: Turnovers with an account condition
- **WHEN** `РегистрБухгалтерии.Управленческий.Обороты(&Н, &К, , Счет = &Счет, , , , )` is compiled
- **THEN** compilation fails with `UnsupportedFeature`, not with a
  syntax error about the argument count

### Requirement: Resolve predefined accounts
`ЗНАЧЕНИЕ`/`VALUE` SHALL accept a `ПланСчетов` object and SHALL resolve
the named predefined account through the chart's `_PredefinedID` column,
as it does for a catalog. Charts of characteristic types and of
calculation types SHALL stay refused until their resources are measured.

#### Scenario: Predefined account
- **WHEN** `ГДЕ О.Счет = ЗНАЧЕНИЕ(ПланСчетов.Управленческий.ПрочиеРасходы)` is compiled
- **THEN** the SQL selects `_IDRRef` of the chart's table by
  `_PredefinedID` equal to the stable identifier of `ПрочиеРасходы`

### Requirement: Compile accounting turnovers
For a corresponding accounting register, Обороты SHALL fold each active record in
`[Начало, Конец)` into debit and credit rows and group by `Счет`, used dimensions
and the calendar period if specified. It SHALL expose `<Ресурс>Оборот` (debit
minus credit), `<Ресурс>ОборотДт` and `<Ресурс>ОборотКт.` Each side reads its
non-balance dimensions/resources by side-less name from its own columns. Unread
dimensions are summed away.

#### Scenario: Accounting turnover arguments
- **WHEN** the compiler binds `РегистрБухгалтерии.<Имя>.Обороты(Начало, Конец,
  Периодичность, УсловиеСчета, Субконто, Условие, УсловиеКорСчета, КорСубконто)`
- **THEN** a register without extra dimensions omits both `Субконто` slots, as
  measured on UNF: `Обороты(Начало, Конец, Периодичность, УсловиеСчета, Условие,
  УсловиеКорСчета)`. `УсловиеСчета` filters the side’s account `Счет`; `Условие`
  sees its view of the record. Extra-dimension lists, balanced-account arguments,
  `Авто` and noncorresponding registers give `UnsupportedFeature` naming the
  unsupported construct. `Регистратор` and `Запись` split as in accumulation
  tables.

#### Scenario: Turnovers by account and organization
- **WHEN** `ВЫБРАТЬ О.Счет, О.Организация, О.СуммаОборотДт ИЗ РегистрБухгалтерии.Управленческий.Обороты(&Н, &К, , Счет = &Счет) КАК О`
  is compiled
- **THEN** the SQL unions a debit branch and a credit branch of the main
  table, applies the account condition to each side's account, and sums
  the debit rows into `СуммаОборотДт`

#### Scenario: Non-balance resource
- **WHEN** `О.СуммаВалОборотКт` is read
- **THEN** the credit branch reads `_Fld<N>Ct` and the debit branch
  `_Fld<N>Dt` under one column, and the credit sum answers the column

#### Scenario: Condition fifth without extra dimensions
- **WHEN** `Обороты(&Н, &К, МЕСЯЦ, , СценарийПланирования = &С)` is compiled for the UNF register
- **THEN** the fifth argument is the condition and a seventh argument is
  a `Syntax` diagnostic

#### Scenario: Balanced account requested
- **WHEN** the balanced-account condition is given
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic

### Requirement: Compile accounting balances
`РегистрБухгалтерии.<Имя>.Остатки(Период, УсловиеСчета, [Субконто], Условие)` on a
corresponding register SHALL return `<Ресурс>Остаток` per account and used
dimensions: active debit minus credit before `Период`, or all active records if
omitted. After summing away unread dimensions, `<Ресурс>ОстатокДт` is its positive
part and `<Ресурс>ОстатокКт` its negated negative part. Drop all-zero groups; omit
`Субконто` for registers without extra dimensions.

#### Scenario: Balance parts after pruning
- **WHEN** `ВЫБРАТЬ О.Счет, О.СуммаОстатокДт ИЗ РегистрБухгалтерии.Управленческий.Остатки(&Д) КАК О`
  is compiled
- **THEN** the organization is summed away first and the debit part is
  the positive part of the summed balance, not a sum of the parts

#### Scenario: Zero balance
- **WHEN** every resource balance of one combination is zero
- **THEN** the combination is absent from the result

### Requirement: Compile accounting balances and turnovers
`РегистрБухгалтерии.<Имя>.ОстаткиИОбороты` SHALL return opening balance before
`Начало`, net/debit/credit turnover over `[Начало, Конец)` and closing balance per
account and used dimensions. Derive debit/credit parts of both balances at the
grain read. Calendar or record periodicity splits rows and refuses balances;
`Авто` exposes split dimensions and refuses balances only if read. Completion
follows accumulation-table rules.

#### Scenario: Accounting balance-and-turnovers signature
- **WHEN** the caller reads `РегистрБухгалтерии.<Имя>.ОстаткиИОбороты(Начало,
  Конец, Периодичность, МетодДополненияПериодов, УсловиеСчета, [Субконто],
  Условие)`
- **THEN** each resource exposes `<Ресурс>НачальныйОстаток`, `<Ресурс>Оборот`,
  `<Ресурс>ОборотДт`, `<Ресурс>ОборотКт` and `<Ресурс>КонечныйОстаток`

#### Scenario: Balances by account
- **WHEN** `ВЫБРАТЬ О.Счет, О.СуммаНачальныйОстаток, О.СуммаКонечныйОстатокКт ИЗ РегистрБухгалтерии.Управленческий.ОстаткиИОбороты(&Н, &К, , , Счет = &Счет) КАК О`
  is compiled
- **THEN** the opening balance sums the records before `&Н`, the closing
  balance every record before `&К`, and the credit part is derived from
  the closing balance

#### Scenario: Auto with a balance
- **WHEN** the table is read under `Авто` with `Организация` and
  `СуммаКонечныйОстаток`
- **THEN** it compiles as the whole interval; reading `Регистратор` as
  well fails with an `UnsupportedFeature` diagnostic

### Requirement: Dereference in virtual-table conditions
Reference paths in conditions, account conditions and access restrictions of
accumulation or accounting `Остатки`, `Обороты` and `ОстаткиИОбороты` SHALL use
ordinary type-guarded LEFT JOINs from the filtered relation’s alias and read the
joined column. Each folded accounting branch joins from its own account;
accumulation balance totals and movement branches join from their own bases.

#### Scenario: Account condition through the account's kind
- **WHEN** `РегистрБухгалтерии.Управленческий.Обороты(&Н, &К, , Счет.Вид = ЗНАЧЕНИЕ(ВидСчета.Активный))` is compiled
- **THEN** the debit branch joins the chart on `_AccountDtRRef`, the
  credit branch on `_AccountCtRRef`, and both filter on the chart's
  `_Kind`

#### Scenario: Balance filtered through a parent
- **WHEN** `РегистрНакопления.ЗапасыНаСкладах.Остатки(&Д, Номенклатура.Родитель = &Р)` is compiled
- **THEN** both the totals branch and the movement branch join the
  catalog on their own alias

### Requirement: Running balances of a split table
On PostgreSQL and SQL Server 2012+, split accumulation or accounting
`ОстаткиИОбороты` SHALL compute opening and closing balances as running sums
partitioned by dimensions, including accounting debit/credit parts derived from
those sums. Splits include calendar period, recorder, record and read `Авто`
fields. A query reading no balances keeps the relation without windows. SQL Server
2008 SHALL refuse split balance columns with `UnsupportedFeature` naming the
server.

#### Scenario: Running-sum buckets
- **WHEN** the split table computes balances
- **THEN** bucket active movements before `Конец` by grain. Movements before
  `Начало` form a first bucket dropped after the window. `НачальныйОстаток` sums
  preceding buckets; `КонечныйОстаток` includes the current one. Under `Авто`,
  `НомерСтроки` selects record grain; otherwise `Регистратор` or `Период` selects
  recorder grain; otherwise use the finest calendar level read.

#### Scenario: Balances by recorder
- **WHEN** `ВЫБРАТЬ О.Регистратор, О.КоличествоНачальныйОстаток, О.КоличествоКонечныйОстаток ИЗ РегистрНакопления.Остатки.ОстаткиИОбороты(&Н, &К, Авто, , ) КАК О`
  is compiled for PostgreSQL
- **THEN** the balances are `SUM(SUM(…)) OVER (PARTITION BY <dimensions>
  ORDER BY … ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING)` and `…
  CURRENT ROW` over the record buckets, and the bucket before `&Н` is
  dropped

#### Scenario: Turnovers only
- **WHEN** the same table is read for `ПериодДень` and `КоличествоОборот`
- **THEN** the relation carries no window

#### Scenario: SQL Server 2008
- **WHEN** a split table's balance is read with the `Sql2008` dialect level
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic

### Requirement: Compile the extra-dimension values table
`РегистрБухгалтерии.<Имя>.Субконто` (`ExtDimensions`) SHALL compile as
the register's `_AccRgED` table with `Период`, `Регистратор`,
`НомерСтроки`, `УточнениеПериода`, `ВидДвижения` (`Correspond`, the
side of the record), `Вид` (a reference to the chart of characteristic
types) and `Значение` (a value of several types).

#### Scenario: Values of a record
- **WHEN** `ВЫБРАТЬ С.Вид, С.Значение, С.ВидДвижения ИЗ РегистрБухгалтерии.Хозрасчетный.Субконто КАК С ГДЕ С.Регистратор = &Д` is compiled
- **THEN** the SQL reads `_KindRRef`, the `_Value_*` members and
  `_Correspond` of the register's `_AccRgED` table

### Requirement: Extra dimensions of the aggregating tables
Accounting `Остатки`, `Обороты` and `ОстаткиИОбороты` SHALL expose
side-independent `Субконто<k>`/`ExtDimension<k>` and
`ВидСубконто<k>`/`ExtDimensionType<k>` through the register’s level count. Read
debit `_ValueDt<k>_*` and `_KindDt<k>RRef` or corresponding `Ct` columns.
`Условие` sees these dimensions and aggregation sums away unread ones. Without
`Субконто`, positions follow the account’s own order.

#### Scenario: Remapping extra-dimension positions
- **WHEN** `Субконто` specifies one kind or a parenthesized list, each a
  `ЗНАЧЕНИЕ(ПланВидовХарактеристик.…)` or reference-bound parameter
- **THEN** `Субконто<j>` takes the value of the level carrying the `j`-th kind.
  Exclude records whose account lacks any listed kind.

#### Scenario: Positional extra dimensions
- **WHEN** `ВЫБРАТЬ О.Счет, О.Субконто1, О.СуммаОстаток ИЗ РегистрБухгалтерии.Хозрасчетный.Остатки(&Д, Счет = &Счет) КАК О` is compiled
- **THEN** each branch reads its side's first value under one name and
  the balance is grouped by account and that value

#### Scenario: Listed kinds
- **WHEN** `Остатки(&Д, , ЗНАЧЕНИЕ(ПланВидовХарактеристик.ВидыСубконтоХозрасчетные.Контрагенты))` is read for `Субконто1`
- **THEN** `Субконто1` is the value of the level whose kind is
  `Контрагенты` on the record's side, and records of accounts without
  that kind are excluded

#### Scenario: Unread extra dimensions
- **WHEN** the statement reads `Счет` and a resource only
- **THEN** the extra dimensions are summed away like any dimension

### Requirement: Compile debit-credit turnovers
ОборотыДтКт SHALL group active `[Начало, Конец)` records by `СчетДт`/`СчетКт`,
balance dimensions, `Дт`/`Кт` sides of non-balance dimensions, used side-specific
extra dimensions/types and periodicity split, summing away unread dimensions.
Balance resources expose `<Ресурс>Оборот`; non-balance resources expose
`<Ресурс>ОборотДт`/`<Ресурс>ОборотКт`. Conditions see the record’s own fields.

#### Scenario: Debit-credit turnover arguments and kinds
- **WHEN** the caller uses `РегистрБухгалтерии.<Имя>.ОборотыДтКт(Начало, Конец,
  Периодичность, УсловиеСчетаДт, СубконтоДт, УсловиеСчетаКт, СубконтоКт, Условие)`
- **THEN** omit `Субконто` slots without extra dimensions.
  `СубконтоДт<k>`/`ВидСубконтоДт<k>` and `СубконтоКт<k>`/`ВидСубконтоКт<k>` expose
  the used levels. Each listed kind maps its side’s `Субконто<j>` and excludes
  records where that side’s account lacks it.

#### Scenario: Correspondence with extra dimensions
- **WHEN** `ВЫБРАТЬ О.СчетДт, О.СчетКт, О.СубконтоДт1, О.СуммаОборот ИЗ РегистрБухгалтерии.Хозрасчетный.ОборотыДтКт(&Н, &К, , СчетДт В (&Счета), , , , Организация = &Орг) КАК О`
  is compiled
- **THEN** the SQL groups the main table by both accounts and the debit
  side's first value and sums the balance resource

#### Scenario: Without extra dimensions
- **WHEN** the UNF register is read with six arguments
- **THEN** it compiles, and an eighth argument is a `Syntax` diagnostic

### Requirement: Compile the records with extra dimensions
`РегистрБухгалтерии.<Имя>.ДвиженияССубконто(Начало, Конец, Условие,
Порядок, Первые)` SHALL answer the records of `[Начало, Конец)` with
the main table's fields and `СубконтоДт<k>`, `ВидСубконтоДт<k>`,
`СубконтоКт<k>`, `ВидСубконтоКт<k>` read from the inline columns;
`Условие` SHALL see the same fields; `Порядок` and `Первые` SHALL be
`UnsupportedFeature` diagnostics.

#### Scenario: Records of one contractor
- **WHEN** `ВЫБРАТЬ Д.Регистратор, Д.СубконтоКт1, Д.Сумма ИЗ РегистрБухгалтерии.Хозрасчетный.ДвиженияССубконто(&Н, &К, СубконтоКт1 = &Контрагент) КАК Д`
  is compiled
- **THEN** the SQL reads the register's rows with the period bounds and
  the credit side's first value compared

### Requirement: Project expressions of grouped fields
In a statement with `СГРУППИРОВАТЬ ПО`, a projection that is neither a
key nor aggregated SHALL be accepted when every field it reads is named
by a grouping key or the projection is an expression a key spells;
otherwise it SHALL stay an `UnsupportedFeature` diagnostic.

#### Scenario: Negated grouped resource
- **WHEN** `ВЫБРАТЬ Д.Сумма, -Д.Сумма КАК Минус ИЗ … КАК Д СГРУППИРОВАТЬ ПО Д.Сумма`
  is compiled
- **THEN** the SQL groups by the resource column and projects its
  negation

#### Scenario: Ungrouped operand
- **WHEN** a projection reads a field no key names
- **THEN** the diagnostic names the projection

### Requirement: Two-sided condition of the records table
The condition of `РегистрБухгалтерии.<Имя>.ДвиженияССубконто` SHALL
accept, besides the record's fields, the side-less names `Счет`,
`Субконто<k>`, `ВидСубконто<k>` and the names of the non-balance
dimensions and resources; a condition reading any of them SHALL select
the records for which it holds with the debit fields or with the credit
fields substituted. A condition reading none of them SHALL be compiled
once.

#### Scenario: Account of either side
- **WHEN** `ДвиженияССубконто(&Н, &К, Организация = &О И Счет = &С)` is
  compiled
- **THEN** the predicate is the organisation test with the debit account
  test, `OR` the organisation test with the credit account test

#### Scenario: Dereference through a two-sided name
- **WHEN** the condition reads `Счет.Код`
- **THEN** the debit and the credit account are each joined to the chart
  of accounts

### Requirement: Long aliases of nested sources resolve by their text
A field of a nested query or temporary table SHALL resolve by the alias
the text gave the projection, even when the emitted SQL label is
truncated to the provider's limit or suffixed for uniqueness.

#### Scenario: Alias over the PostgreSQL limit
- **WHEN** a nested query projects `… КАК БольничныйЗаСчетРаботодателяСпецРежим`
  and the outer statement reads that alias
- **THEN** the query compiles and the outer projection reads the
  truncated label the nested SELECT emitted

### Requirement: Correspondence of accounting turnovers
`РегистрБухгалтерии.<Имя>.Обороты` SHALL expose `КорСчет`/`BalancedAccount`,
`<Измерение>Кор`/`<Dimension>Balanced` for each non-balance dimension, and
`КорСубконто<k>`/`ВидКорСубконто<k>`
(`BalancedExtDimension<k>`/`BalancedExtDimensionType<k>`) from the opposite side.
`КорСубконто` lists kinds as `Субконто` does for the account, excluding rows
missing an opposite kind. `УсловиеКорСчета` compiles with the account and record
conditions using those names. Unread correspondence is summed away.

#### Scenario: Turnovers with the correspondent account
- **WHEN** `ВЫБРАТЬ О.Счет, О.КорСчет, О.СуммаОборотДт ИЗ РегистрБухгалтерии.Хозрасчетный.Обороты(&Н, &К, , , , , НЕ КорСчет В (&Счета), ) КАК О`
  is compiled
- **THEN** the debit branch projects the credit account as the
  correspondence and tests it against the list, the credit branch the
  debit account, and the outer aggregation groups by both accounts

#### Scenario: Listed balanced kind
- **WHEN** the `КорСубконто` argument lists a kind
- **THEN** each branch picks the value by the opposite side's kinds

### Requirement: Shared names of a derived source fall back to labels
When two or more columns of a nested query or temporary table carry the
same name, each SHALL be addressable by its emitted label — the first
under the name itself, the next under the allocator's suffixed label —
instead of an `AmbiguousField` diagnostic.

#### Scenario: Two unaliased fields of one name
- **WHEN** a nested query projects `Д.Организация, Д.ПодразделениеДт КАК Организация`
  and the outer statement reads `Организация` and `Организация_2`
- **THEN** both resolve to their columns

### Requirement: Compound accounting fields carry member labels
A compound field of an accounting virtual table or record table SHALL
label its columns as `<Имя>_TYPE`, `<Имя>_S`, `<Имя>_N`, `<Имя>_T`,
`<Имя>_L` and `<Имя>` for the reference member, so that a `UNION` branch
projecting a scalar or `НЕОПРЕДЕЛЕНО` in that position is spread over
the same members. The member SHALL be told by the requested name even
when the output label is cut to the dialect's identifier limit.

#### Scenario: Undefined against an extra dimension
- **WHEN** one branch projects `О.Субконто2` of `Обороты` and the other
  `НЕОПРЕДЕЛЕНО`
- **THEN** the union compiles with the second branch spread over the
  members of the first

#### Scenario: Undefined against a long-named composite field
- **WHEN** one branch projects `Д.СубконтоПоАмортизационнойПремии1` and
  the other `НЕОПРЕДЕЛЕНО`, the `_TYPE` label exceeding the PostgreSQL
  identifier limit
- **THEN** the union compiles with the second branch spread over both
  members

### Requirement: Qualified index fields
`ИНДЕКСИРОВАТЬ ПО` SHALL accept a field written as a path
(`Псевдоним.Поле`); the last segment SHALL name the selection-list
label, and a label absent from the selection list SHALL remain a
`TemporaryTable` diagnostic.

#### Scenario: Index field qualified by the source alias
- **WHEN** `ВЫБРАТЬ Т.Код, Т.Наименование ПОМЕСТИТЬ ВТ ИЗ Справочник.Номенклатура КАК Т ИНДЕКСИРОВАТЬ ПО Т.Код, Наименование;`
  is compiled
- **THEN** the statement compiles as with `ИНДЕКСИРОВАТЬ ПО Код, Наименование`

#### Scenario: Qualified field outside the selection list
- **WHEN** `ИНДЕКСИРОВАТЬ ПО Т.Артикул` names a label not projected
- **THEN** the diagnostic is `TemporaryTable`

### Requirement: Index fields by name and by projected path
An index field of `ИНДЕКСИРОВАТЬ ПО` SHALL be accepted when its last
segment equals a column's emitted label or the alias the text gave that
column, or — for a qualified field — when the first branch projects
exactly that field path under any alias.

#### Scenario: Qualified field projected under another alias
- **WHEN** `ВЫБРАТЬ Т.Code КАК Код ПОМЕСТИТЬ ВТ ИЗ … КАК Т ИНДЕКСИРОВАТЬ ПО Т.Code`
  is compiled
- **THEN** the statement compiles

#### Scenario: Unprojected qualified field
- **WHEN** `ИНДЕКСИРОВАТЬ ПО Т.Date` names a field the branch does not
  project
- **THEN** the diagnostic is `TemporaryTable`

### Requirement: Order by a compound field
An `УПОРЯДОЧИТЬ ПО` term naming a field of several columns — by path or
by the alias of its projection — SHALL order by each column in the
field's column order, every column with the term's direction.

#### Scenario: Recorder and extra dimension
- **WHEN** `… УПОРЯДОЧИТЬ ПО Д.Регистратор, Д.СубконтоДт1 УБЫВ` is compiled
- **THEN** the `ORDER BY` lists the recorder's type and reference columns
  ascending, then the extra dimension's type and reference columns
  descending

### Requirement: Accumulation balance and turnovers by recorder
`РегистрНакопления.<Имя>.ОстаткиИОбороты` SHALL accept `Регистратор` and
`Запись` as the periodicity: one row per dimensions combination, record
period and recorder — and line number for `Запись` — with the receipts,
expenses and turnover of the bucket and the opening and closing balances
as running sums over the buckets before it, on a server with window
frames; SQL Server 2008 SHALL refuse the balance columns as for a
calendar periodicity.

#### Scenario: By recorder
- **WHEN** `ОстаткиИОбороты(&Н, &К, Регистратор, , )` is compiled and
  `Регистратор` and `СуммаНачальныйОстаток` are read
- **THEN** the relation groups by the record period and the recorder and
  the opening balance is a window sum over the earlier buckets

### Requirement: Tuple membership with references of several types
In `(<элементы>) [НЕ] В (<подзапрос>)`, an item or a subquery column that
is a reference of several types SHALL be compared as the RTRef ‖ RRRef
payload, the fixed side widened to it; a composite field item SHALL be
compared member by member with a composite projection of the subquery,
its type-reference member included.

#### Scenario: Recorder and line number
- **WHEN** `(Д.Регистратор, Д.НомерСтроки) В (ВЫБРАТЬ П.Регистратор, П.НомерСтроки ИЗ …)` is compiled
- **THEN** the `EXISTS` compares the recorder payloads and the line
  numbers

#### Scenario: Extra dimensions
- **WHEN** `(Д.СубконтоДт1, Д.СубконтоДт2) В (ВЫБРАТЬ П.СубконтоДт1, П.СубконтоДт2 ИЗ …)` is compiled
- **THEN** each item compares its type column and its payload with the
  projection's members

### Requirement: Hierarchy tests in temporary-table definitions
`[НЕ] В ИЕРАРХИИ (…)` SHALL be accepted in a statement with `ПОМЕСТИТЬ`
or `ДОБАВИТЬ`: the recursive CTEs it needs SHALL be defined before the
table's CTE in the `WITH` list of every statement reading the table,
under names unique per table, with `WITH RECURSIVE` on PostgreSQL.

#### Scenario: Temporary table filtered by a hierarchy
- **WHEN** `ВЫБРАТЬ Т.Код ПОМЕСТИТЬ ВТ ИЗ Справочник.Номенклатура КАК Т ГДЕ Т.Ссылка В ИЕРАРХИИ (&Группа); ВЫБРАТЬ ВТ.Код ИЗ ВТ КАК ВТ;`
  is compiled
- **THEN** the final SQL opens with `WITH RECURSIVE`, defines the
  hierarchy CTE, then the table's CTE, and the table's body reads the
  hierarchy by that name

### Requirement: Unaliased fields are labelled as written
A projected field without `КАК` SHALL carry the label of its path
segments after the source alias, as the text spells them and run
together — `Ссылка` for `Т.Ссылка`, `Ref` for `Т.Ref`, `Регистратор`
for `Д.Регистратор`, `ОрганизацияНаименование` for
`Д.Организация.Наименование` — with the member suffixes of a compound
field appended; a nested query or temporary table exposes the column
under that name.

#### Scenario: Temporary table read by the written name
- **WHEN** `ВЫБРАТЬ Д.Регистратор ПОМЕСТИТЬ ВТ ИЗ … КАК Д; ВЫБРАТЬ ВТ.Регистратор ИЗ ВТ КАК ВТ;`
  is compiled
- **THEN** the table's column is `Регистратор` and the second statement
  reads it

#### Scenario: Dereferenced path read by the run-together name
- **WHEN** `ВЫБРАТЬ Д.Организация.Наименование ПОМЕСТИТЬ ВТ ИЗ … КАК Д; ВЫБРАТЬ ВТ.ОрганизацияНаименование ИЗ ВТ КАК ВТ;`
  is compiled
- **THEN** the table's column is `ОрганизацияНаименование` and the
  second statement reads it

### Requirement: Join conditions without an anchor equality
An inner, left or right join SHALL accept any condition over the joined
source and earlier ones — a constant, a comparison with a parameter, an
inequality, `МЕЖДУ`, a dereference through `ВЫРАЗИТЬ` — rendered as the
`ON` predicate; a full join SHALL keep requiring a top-level direct-field
equality between the joined source and an earlier source, reported as
an `UnsupportedFeature` diagnostic naming the full join.

#### Scenario: Left join on a constant
- **WHEN** `… ЛЕВОЕ СОЕДИНЕНИЕ ПланСчетов.Хозрасчетный КАК Х ПО (ИСТИНА)` is compiled
- **THEN** the SQL joins with `ON TRUE`

#### Scenario: Cast dereference in the condition
- **WHEN** the condition reads `ВЫРАЗИТЬ(Д.Регистратор КАК Документ.X).Поле = Т.Поле`
- **THEN** the target of the cast is joined before the condition's join

#### Scenario: Full join without an anchor
- **WHEN** `… ПОЛНОЕ СОЕДИНЕНИЕ … ПО (ИСТИНА)` is compiled
- **THEN** the diagnostic is `UnsupportedFeature`

### Requirement: Value table parameters as sources
`ParameterValue::Table { columns, rows }` SHALL bind columns declared as
`ParameterColumn { name, kind }` of string, number, boolean, date, bytes or
reference kind. A single target uses a 16-byte identifier; several or no targets
use runtime-typed `RTRef ‖ RRRef`. `ИЗ` or a join MAY read `&Таблица [КАК
Псевдоним]` by its statement CTE name. Dates remain in storage domain; with
`ПОМЕСТИТЬ`/`ДОБАВИТЬ` the CTE travels with the definition.

#### Scenario: Inlining a value table
- **WHEN** a statement reads bound table rows
- **THEN** emit `SELECT 1 AS "__row", CAST(<value> AS <type>) … UNION ALL SELECT
  2, <values>, …`, typing the first row. An empty table uses one row of typed
  NULLs with `WHERE 1 = 0`.

#### Scenario: Two rows joined to a catalog
- **WHEN** `ВЫБРАТЬ Т.Код, П.Code ИЗ &Таблица КАК Т ВНУТРЕННЕЕ СОЕДИНЕНИЕ Справочник.X КАК П ПО П.Code = Т.Код`
  is compiled with `Таблица` bound to two rows of a string and a number
- **THEN** the SQL opens with the CTE whose first branch casts `'A'` to
  text and `1` to numeric, the second branch lists the values, and the
  catalog joins the CTE

#### Scenario: Empty table
- **WHEN** the table has no rows
- **THEN** the CTE selects `CAST(NULL AS <type>)` per column with
  `WHERE 1 = 0`

### Requirement: Diagnostics of value table parameters
A table source SHALL give `Parameter` at the parameter token for unbound or
non-table values, uneven rows, incompatible values, reference targets outside the
declaration, duplicate/empty names, zero columns,
`Null`/`Undefined`/`Type`/`Uuid`/`Unknown` columns or nested lists/tables in a
row. A table used as a scalar SHALL also give `Parameter`. Unbound preparation
SHALL allow the source and expose the statement’s named columns without kinds.

#### Scenario: Uneven row
- **WHEN** a row has two values for one column
- **THEN** the diagnostic names the row

#### Scenario: Value of another kind
- **WHEN** a string column holds a number in some row
- **THEN** the diagnostic names the row, the column and the kinds

### Requirement: Automatic ordering is accepted
`АВТОУПОРЯДОЧИВАНИЕ` after the keys of `УПОРЯДОЧИТЬ ПО`, or where the
clause would stand, SHALL be accepted and SHALL not change the SQL.

#### Scenario: After the keys
- **WHEN** `… УПОРЯДОЧИТЬ ПО Код АВТОУПОРЯДОЧИВАНИЕ` is compiled
- **THEN** the SQL orders by the code alone

### Requirement: Record auto number
`АВТОНОМЕРЗАПИСИ()` SHALL compile to `ROW_NUMBER() OVER (ORDER BY (SELECT
NULL))` of kind number in any statement; an argument SHALL be a `Syntax`
diagnostic naming zero arguments.

#### Scenario: Numbered projection
- **WHEN** `ВЫБРАТЬ АВТОНОМЕРЗАПИСИ() КАК Номер, Code ИЗ …` is compiled
- **THEN** the first column is the row number

### Requirement: Dereferences of grouping keys
`СГРУППИРОВАТЬ ПО` SHALL accept projected or scalar paths extending a field-path
key, e.g. `Сотрудник.Наименование` for `Сотрудник`, and add every read column to
`GROUP BY`. Grouped `УПОРЯДОЧИТЬ ПО` SHALL accept grouping keys, their
dereferences (adding columns to grouping), and expressions containing an
aggregate. Other unprojected fields SHALL give `UnsupportedFeature`.

#### Scenario: Projected dereference
- **WHEN** `ВЫБРАТЬ p.Орг, p.Орг.Код … СГРУППИРОВАТЬ ПО p.Орг` is compiled
- **THEN** the SQL groups by the key column and the joined code column

#### Scenario: Ordering by an aggregate
- **WHEN** `… СГРУППИРОВАТЬ ПО p.Орг УПОРЯДОЧИТЬ ПО МАКСИМУМ(p.Код) УБЫВ` is compiled
- **THEN** the SQL orders by `MAX(...) DESC`

### Requirement: Joined statements order by unprojected fields
A statement with joins and neither a union, a grouping nor `РАЗЛИЧНЫЕ`
SHALL accept an `УПОРЯДОЧИТЬ ПО` field it does not project, ordering by
the field's columns; a projected field SHALL keep ordering by its
position.

#### Scenario: Unprojected field of the joined source
- **WHEN** `ВЫБРАТЬ p.Code ИЗ … КАК p ЛЕВОЕ СОЕДИНЕНИЕ … КАК o ПО … УПОРЯДОЧИТЬ ПО o.Code, p.Code УБЫВ`
  is compiled
- **THEN** the SQL orders by the joined column, then by position 1
  descending

### Requirement: First records of the accounting records table
`РегистрБухгалтерии.<Имя>.ДвиженияССубконто(Начало, Конец, Условие, Порядок,
Первые)` SHALL take a numeric literal or number-bound parameter for `Первые`,
rendering `LIMIT` on PostgreSQL or `TOP (N)` on SQL Server. Order by ascending
record fields singly or as a tuple; absent or `NULL`-bound `Порядок` means period,
recorder, line number. `Порядок` alone has no effect. Other `Первые` or `Порядок`
forms SHALL give `UnsupportedFeature`.

#### Scenario: First record by period
- **WHEN** `ДвиженияССубконто(&Н, &К, , Период, 1)` is compiled for PostgreSQL
- **THEN** the relation ends with `ORDER BY` the period column and `LIMIT 1`

#### Scenario: First five in record order
- **WHEN** `ДвиженияССубконто(&Н, &К, Организация = &О, , 5)` is compiled
- **THEN** the relation orders by period, recorder and line number and
  keeps five rows

### Requirement: Fixed references of derived sources join typed references
A join equality between a column of a nested query or temporary table
that is a reference to one object and a field that is a reference of
several types SHALL compare the field's type discriminator with the
object's database type number found in SchemaStorage, whose table names
carry no leading underscore, and the identifiers.

#### Scenario: Temporary table joined to a recorder
- **WHEN** `… ИЗ (ВЫБРАТЬ Д.Ссылка КАК Ссылка ИЗ Документ.X КАК Д) КАК Т ВНУТРЕННЕЕ СОЕДИНЕНИЕ … КАК Р ПО Р.Регистратор = Т.Ссылка`
  is compiled
- **THEN** the `ON` compares the recorder's type column with the
  document's number and its reference column with the derived column

### Requirement: Expanded balances of the accounting register
`Остатки` SHALL expose
`<Ресурс>РазвернутыйОстатокДт`/`<Ресурс>РазвернутыйОстатокКт`; nonperiodic
`ОстаткиИОбороты` SHALL expose `<Ресурс>НачальныйРазвернутыйОстатокДт/Кт` and
`<Ресурс>КонечныйРазвернутыйОстатокДт/Кт`. At account, dimension and
extra-dimension grain take the positive balance and negated negative balance; the
outer aggregation sums over unread dimensions. Periodic `ОстаткиИОбороты` SHALL
give `UnsupportedFeature` for these fields. Without periodicity, accept period
completion.

#### Scenario: Expanded balance by account
- **WHEN** `ВЫБРАТЬ О.Счет, О.СуммаРазвернутыйОстатокДт ИЗ РегистрБухгалтерии.Хозрасчетный.Остатки(&Д, , , ) КАК О`
  is compiled
- **THEN** the inner aggregation projects the positive part of the
  group sum and the outer sums it by account

#### Scenario: Periodic table
- **WHEN** the same column is read from `ОстаткиИОбороты(&Н, &К, МЕСЯЦ, , , , )`
- **THEN** the diagnostic is `UnsupportedFeature`

### Requirement: Alias wildcard of the only source
`<Псевдоним>.*` naming a source — by its alias or, without one, by its
object name — SHALL stand for every field of that source in the
metadata order, wherever in the projection list it is written: alone
it equals `*`, and next to named fields or in a joined statement it
adds the source's fields at its place, their labels made unique as any
repeated label is. Any other `<Имя>.*` keeps naming a tabular section.

#### Scenario: Alias wildcard
- **WHEN** `ВЫБРАТЬ Т.* ИЗ Справочник.X КАК Т` is compiled
- **THEN** the SQL equals that of `ВЫБРАТЬ * ИЗ Справочник.X КАК Т`

#### Scenario: Alias wildcard among fields in a join
- **WHEN** `ВЫБРАТЬ Т.Код КАК Код, Т.* ИЗ Справочник.X КАК Т ЛЕВОЕ СОЕДИНЕНИЕ Справочник.Y КАК Д ПО Т.Код = Д.Код`
  is compiled
- **THEN** the projection is `Код` followed by every field of `Т`, the
  repeated `Код` labelled uniquely

### Requirement: Dereferences across targets in expressions
A value read through a reference of several types (`Регистратор.Поле`)
SHALL be usable in an expression as its value member — the `CASE` over
the targets the projection renders — and compared with a reference
constant SHALL compare that member with the constant's `RTRef ‖ RRRef`
payload when the constant's type is known, or with the constant itself
otherwise.

#### Scenario: Filter by the recorder's organisation
- **WHEN** `… ГДЕ П.Регистратор.Организация = ЗНАЧЕНИЕ(Справочник.Организации.ПустаяСсылка)` is compiled
- **THEN** the predicate compares the `CASE` over the recorder's targets
  with the payload of the empty reference

### Requirement: Browse users, roles and their rights in the console
The console SHALL expose user, role, restriction and template commands in name
completion. It SHALL lazily load users and rights via the read-only path on the
first command needing them and forget them on `\refresh`. Unknown users, roles,
objects or rights SHALL be reported without changing state.

#### Scenario: User and role directory commands
- **WHEN** an operator uses the directory commands
- **THEN** `\users` lists name, description, OS login, e-mail, show-in-list,
  authentication and administrative flags, and role count. `\user <имя>` shows the
  user and role names. `\roles [<подстрока>]` lists configuration roles by name
  and synonym. `\role <имя> [<Вид.Объект>]` lists each object’s granted rights, or
  one object’s rights and restriction texts.

#### Scenario: Inspecting restrictions
- **WHEN** the operator runs `\rls <Вид.Объект> [<право>]`
- **THEN** show each relevant role’s raw restriction and expanded access (`не
  ограничено`, `запрещено` or the condition) for the current user, or all roles
  without one. Bare `\rls` lists already-read role/object/right restrictions,
  limited to current-user roles when set, without reading. If nothing is loaded it
  names the command that reads rights.

#### Scenario: Template inspection
- **WHEN** the operator inspects a role’s templates
- **THEN** `\role <имя>` lists signatures (names and parameter names). `\template
  <роль> [<имя>]` lists sizes and parse status or shows the named body as stored,
  preceded by condition count, calls by template name and parameters read. An
  absent template leaves state intact; a parse error gives its position.

#### Scenario: Role absent from Config
- **WHEN** `Config` lacks a role’s rights resource, as for deleted or extension
  roles
- **THEN** remember it as unreadable, request it once and grant nothing. User-role
  commands report the count and names without failing. A command naming that role
  reports its rights are absent from `Config`.

#### Scenario: Users listed
- **WHEN** the user enters `\users` on the УНФ demo base
- **THEN** the console prints one line per user with `Абдулов (директор)`
  holding three roles

#### Scenario: Role of a user
- **WHEN** the user enters `\user Абдулов (директор)`
- **THEN** the console prints the user's flags and the role names
  `АдминистраторСистемы`, `ПолныеПрава` and
  `ИнтерактивноеОткрытиеВнешнихОтчетовИОбработок`

#### Scenario: Loaded restrictions listed
- **WHEN** the user enters `\rls` after a command that read the rights of
  a restricting role
- **THEN** the console prints one line per restricted right with the role,
  the object and the right, and no query is sent

#### Scenario: Nothing read yet
- **WHEN** the user enters `\rls` before any rights are read
- **THEN** the console prints no restriction and names the commands that
  read rights

#### Scenario: Templates of a role
- **WHEN** the user enters `\role ЧтениеЭлектронныхДокументов`
- **THEN** the listing ends with the signatures
  `ДляОбъекта(ПолеОбъекта)`, `ДляРегистра(Регистр, Поле1, …)`,
  `ПоЗначениям()` and `ПоЗначениямРасширенный()`

#### Scenario: Body of one template
- **WHEN** the user enters `\template ЧтениеЭлектронныхДокументов ДляРегистра`
- **THEN** the console prints the signature, what the body is made of,
  and the body of that template

#### Scenario: A role the configuration no longer carries
- **WHEN** `\as` accepts a user holding a role whose `<guid>.0` resource
  is absent from `Config`
- **THEN** the console names that role among those without rights and
  derives the restrictions of the others

#### Scenario: That role asked for by name
- **WHEN** `\role` or `\template` names such a role
- **THEN** the console reports that its rights are not in `Config` and
  changes nothing

### Requirement: Run allowed queries as a user
The console SHALL set the current user with `\as <пользователь>`, print it with
bare `\as` and forget it with `\as clear`. The prompt SHALL use the user name in
place of `open-sdbl` and retain continuation-prompt width. Clearing or refreshing
restores `open-sdbl=>`. `РАЗРЕШЕННЫЕ` batches SHALL apply the current user’s
`Чтение` decisions and session-expanded restrictions to every requested target.

#### Scenario: Finding extension roles
- **WHEN** the configuration lacks a role’s rights
- **THEN** read the extensions’ resource index once, fetch its `<guid>.0` rights
  resource from the store and use the extension descriptor’s role name. Only a
  role absent from both configuration and extensions is reported as granting
  nothing.

#### Scenario: Loading restriction session parameters
- **WHEN** `\as <пользователь>` selects a user
- **THEN** load available `ПараметрыОграниченияДоступа` register values,
  `ТекущийПользователь` from `Справочник.Пользователи` matched by
  `ИдентификаторПользователяИБ`, and the empty `Справочник.ВнешниеПользователи`
  reference for the current external user. Store and name only parameters not
  already held by `\session`. Absent tables or user row are allowed. For
  unreadable values in a present register report the reason, including a missing
  separator value, so the operator can supply it and retry `\as`.

#### Scenario: Deriving and refreshing restrictions
- **WHEN** a current user is selected or `\session` stores or clears a value while
  one is current
- **THEN** expand each object’s role `Чтение` restrictions against current session
  values. Store each condition on one line as derived, preserving typed targets.
  Report the derived count and each distinct expansion failure message with its
  object count without failing the command. `\as clear` and `\refresh` forget
  derived restrictions.

#### Scenario: Requested target without a stored restriction
- **WHEN** a current user runs a `РАЗРЕШЕННЫЕ` batch
- **THEN** use the roles’ session-expanded `Чтение` access: no filter for
  unrestricted access, `ЛОЖЬ` if no role grants it, otherwise combine restrictions
  with `ИЛИ`. Sections inherit owner access via `Ссылка В (ВЫБРАТЬ
  <псевдоним>.Ссылка ИЗ <владелец> КАК <псевдоним> ГДЕ <условие>)`. Expansion
  failure, including missing parameters or outdated templates, aborts the query
  with the message, role and parameter to set with `\session`.

#### Scenario: Restricted table for a user
- **WHEN** `\as Петрова (бухгалтер)` is set and a `РАЗРЕШЕННЫЕ` query
  reads a catalog a role of the user restricts
- **THEN** the query compiles with that role's expanded restriction,
  or reports the session parameter the template needs

#### Scenario: Denied table
- **WHEN** no role of the current user grants `Чтение` of the table
- **THEN** the query compiles with the restriction `ЛОЖЬ` and answers no
  rows

#### Scenario: Prompt names the user
- **WHEN** `\as Абдулов (директор)` is accepted
- **THEN** the prompt reads `Абдулов (директор)=> ` until `\as clear`

#### Scenario: Restrictions derived into the store
- **WHEN** `\as` accepts a user whose roles restrict reading of a catalog
  and the session parameters the templates read have values
- **THEN** `\restrict` lists that catalog with the expanded condition,
  marked as derived, and `\as clear` forgets it

#### Scenario: Restriction that cannot be expanded
- **WHEN** a template of one object reads a session parameter without a
  value
- **THEN** `\as` reports that message with the number of objects it
  applies to, stores the restrictions it could expand, and stays the
  current user

#### Scenario: Parameters read from the base
- **WHEN** `\as` accepts a user on the УНФ demo base
- **THEN** it names the parameters it read from
  `ПараметрыОграниченияДоступа` and derives the restrictions with them

#### Scenario: A typed parameter is kept
- **WHEN** `\session ВерсииШаблоновОграниченияДоступа …` was entered
  before `\as`
- **THEN** that value stays and `\as` does not name it among those read

#### Scenario: The current user of the base
- **WHEN** `\as ХохловМЗ` is accepted on a base whose
  `Справочник.Пользователи` carries that information-base user
- **THEN** `ТекущийПользователь` holds the reference of that element and
  a restriction comparing a row with it compiles

#### Scenario: A role of an extension
- **WHEN** `\as` accepts a user holding `_ДемоБазовыеПрава`, a role of
  the extension `_ДемоРасширение`
- **THEN** the console names that role and takes the rights its
  `<guid>.0` resource carries in the extension store

#### Scenario: The register could not be read
- **WHEN** `\as` reads a base whose `ПараметрыОграниченияДоступа` is
  separated and no value of the separator is set
- **THEN** the console says the register was not read and why, and the
  restrictions it could expand are still derived

### Requirement: Skip unreadable Config resources
A Config resource that fails UTF-8 or brace-serialization decoding SHALL
be skipped while metadata is acquired from the rest. The CLI SHALL write
a permanent stderr summary and one readable line per skipped resource
with its safe ID and cause. Suppressing progress SHALL preserve this
warning.

#### Scenario: Binary predefined resource
- **WHEN** a `.7` resource starts with bytes that are not UTF-8
- **THEN** the CLI names it and the decoding reason in a warning and
  acquires metadata from the remaining resources

#### Scenario: Multiple skips with progress hidden
- **WHEN** four unreadable Config resources are decoded with stderr
  redirected
- **THEN** stderr reports four skipped resources with four ID and cause
  lines, without terminal control bytes or repeat frames

### Requirement: Expose a missing query parameter name structurally
A query diagnostic caused by an unbound named parameter SHALL expose the name without requiring parsing of its message. A data-separator failure SHALL additionally identify that the missing value is a session parameter. Other parameter diagnostics SHALL NOT claim to be missing-session-parameter failures.

#### Scenario: An unbound named parameter
- **WHEN** compilation reaches `&Параметр` with no binding
- **THEN** the diagnostic exposes `Параметр` as its missing name while retaining its source position and message

#### Scenario: A missing separator parameter
- **WHEN** a data separator requires an unset session parameter
- **THEN** the diagnostic exposes its name and identifies the missing value as a session parameter

#### Scenario: An unused parameter
- **WHEN** a supplied parameter is never referenced
- **THEN** its diagnostic has no missing-parameter name

### Requirement: Use patched PostgreSQL TLS dependencies
The database crate SHALL require rustls 0.23.46 or newer and webpki-roots
1.0.10 or newer in their compatible release series. The release dependency
graph SHALL resolve rustls-webpki to at least 0.103.16 in its compatible series.
The existing CA selection and hostname verification settings SHALL remain
unchanged. Upstream rejection of distrusted certificate paths SHALL apply.

#### Scenario: Release dependency audit
- **WHEN** the release dependency graph is audited
- **THEN** its resolved TLS versions are outside the affected ranges of RUSTSEC-2026-0346, RUSTSEC-2026-0347, RUSTSEC-2026-0348, RUSTSEC-2026-0349, RUSTSEC-2026-0381 and RUSTSEC-2026-0382

#### Scenario: Distrusted certificate path
- **WHEN** a server certificate path is rejected by the patched verifier or relies solely on a removed bundled trust anchor
- **THEN** PostgreSQL TLS connection establishment fails rather than bypassing validation

### Requirement: Default console to the shared data area
The console SHALL bind conditional separation constants to false by default, matching the gateway shared-area policy. It SHALL use the current metadata after refresh, preserve other session parameters. For false conditional separators it SHALL select the typed empty number, string or date value supported by the compiler.

#### Scenario: Query a conditional separator
- **WHEN** a console query reads a conditionally separated table without an explicitly bound condition
- **THEN** the console compiles the query for the shared data area

#### Scenario: Metadata refresh
- **WHEN** metadata is refreshed and conditional separator constants change
- **THEN** subsequent compilations use the refreshed constants

### Requirement: Name separation constants in console diagnostics
When a console diagnostic identifies a separation condition constant by GUID and the current snapshot has a name for it, the console SHALL display both the name and GUID. It SHALL preserve the original diagnostic when the name is unknown.

#### Scenario: Known condition constant
- **WHEN** a diagnostic identifies a condition whose metadata name is known
- **THEN** the console displays that name alongside its GUID

### Requirement: Use enumeration metadata for default presentations
The default presentation policy SHALL map an enumeration's declared values to
their Russian nonblank synonyms, falling back to their metadata names. It SHALL
use the values belonging to that enumeration only and preserve reference
authorization for queries and deferred lookups.

#### Scenario: Synonym and fallback
- **WHEN** enumeration values have a Russian synonym or no nonblank synonym
- **THEN** their presentations use the synonym or the declared name respectively

#### Scenario: Gateway and console
- **WHEN** the gateway or console presents an enumeration reference
- **THEN** both use the same metadata-derived default presentation policy

### Requirement: Represent interactive console initialization with a startup scene
On a supported interactive REPL with terminal stderr, a launch that is
still initializing SHALL display a branch, sphere, or mountain in an
owned region of stderr. Each interactive launch SHALL choose one motif
with probability 1/3 per motif. The choice SHALL persist until startup
ends. Independent launches MAY choose the same motif. The console SHALL
expose no public option for motif selection or animation timing.

#### Scenario: Stable motif during startup
- **WHEN** initialization changes phase or the viewport shrinks and expands
- **THEN** any full scene uses the originally selected motif and the
  latest actual stage and progress
- **AND** a viewport below the artwork's width or height uses a single
  fitting status line with the active stage and any ratio that fits

### Requirement: Scale and shade procedurally generated scenes
The console SHALL generate the selected motif at the current drawable
resolution with a stable per-launch variation. Artwork SHALL scale with
stderr width and available height. Color terminals SHALL use neutral gray and white shading for surfaces
and reserve green for activity and progress accents. Geometry and status
SHALL remain readable in monochrome.

#### Scenario: Widen a drawing in progress
- **WHEN** a terminal grows from 80 to 120 columns with sufficient height
- **THEN** the drawing is sampled at the larger width with the same motif,
  variation, activity phase and measured work at the same instant
- **AND** shrinking back restores the original pose at that instant

#### Scenario: Change color capability
- **WHEN** a fixed scene is rendered in truecolor, indexed color, basic
  ANSI or with NO_COLOR
- **THEN** the body uses neutral tones, the glint uses the single green accent
  in color, and the monochrome frame contains plain glyphs without color sequences

### Requirement: Separate measured console startup work from timed activity
The active stage SHALL be readable throughout. The console SHALL display
measured processed and total counts, with Config resources and compressed
bytes when space permits. An unmeasured stage SHALL show its name without
a fraction. Only initialization events SHALL advance completed work.
Config completion SHALL describe the Config read only.

#### Scenario: A stage has no known amount of work
- **WHEN** the console is connecting, waiting for Config totals, or
  preparing the line editor with no measured totals
- **THEN** the status names the stage and the visible activity can
  continue while the measured reveal stays fixed

#### Scenario: A measured counter stalls
- **WHEN** two renders occur at different times with unchanged Config
  counters
- **THEN** only the impulse, sphere angle, or sheen can change
- **AND** the stage, displayed counts, and completed branch extent,
  filled-band height, or rock depth stay fixed

#### Scenario: Motifs show distinct measured reveals
- **WHEN** measured Config work advances
- **THEN** the branch opens additional paths from its root while
  retaining open paths, the sphere fills dot bands from below while
  keeping meridians and gaps, or the rock shifts upward within its
  region to reveal lower foundation layers
- **AND** a monochrome frame still distinguishes the three silhouettes

#### Scenario: A sphere label passes the edge
- **WHEN** the sphere turns through consecutive views of the same label
  from the front toward a side edge
- **THEN** its strokes compress toward the contour and then hide
  behind it, while the status counter columns remain fixed

#### Scenario: Config is complete and the editor is still initializing
- **WHEN** Config finishes and metadata resolution, commit, or editor
  preparation is still pending
- **THEN** the visible status follows the real active stage and the
  console has no ready prompt or overall completion indication

### Requirement: Hand off the first interactive prompt as soon as it is usable
The console SHALL stop startup rendering and release its terminal region
as soon as the line editor can accept input. The stationary `open-sdbl`
title, working `\help` hint, and ready prompt SHALL appear once with the
first editable line. The handoff SHALL preserve input queued during
initialization in order and exactly once. The startup renderer SHALL
preserve unrelated terminal output and scrollback.

#### Scenario: Fast startup
- **WHEN** the editor is ready before the first animation paint is due
- **THEN** the console displays the ready prompt immediately, with no
  transient frame or wait for a timer

#### Scenario: Paste a full query before the prompt
- **WHEN** a PTY sends a full bracketed paste of `ВЫБРАТЬ 1;` while
  initialization is still pending, then submits the line
- **THEN** the first editable line contains the complete query exactly
  once, the cursor occupies the normal insertion position, and
  submission executes the query once
- **AND** the scene clears before the editor draws the prompt and prior
  terminal history remains readable

#### Scenario: A warning arrives while the scene is drawn
- **WHEN** a diagnostic warning arrives during a paint
- **THEN** it occupies its own permanent stderr line with any resource
  detail lines below it, and the scene resumes beneath the warning
- **AND** the next redraw preserves the complete warning

#### Scenario: Startup fails before the prompt
- **WHEN** connection, acquisition, or editor initialization has a
  fatal failure during startup
- **THEN** the startup region is released, terminal modes and cursor
  are restored, and the operation and available safe cause stay visible
  in stderr
- **AND** no subsequent frame or ready prompt appears and the process
  exits nonzero

#### Scenario: Ctrl+C before the prompt
- **WHEN** the operator presses Ctrl+C while initialization is pending
- **THEN** the scene stops and the console restores the cursor, input,
  and paste modes, leaves a permanent cancellation line, and exits 130

#### Scenario: Static motion and split streams
- **WHEN** an otherwise interactive console has `TERM=dumb`
- **THEN** startup stage lines are plain and follow work events without
  timed repeats
- **WHEN** stdin or stdout is redirected, CI is set, or stderr is redirected
- **THEN** stderr carries permanent diagnostics as plain lines without
  transient startup frames
- **AND** piping stdin or redirecting stdout retains the bounded
  noninteractive input path and omits the startup banner and prompt

#### Scenario: Monochrome console
- **WHEN** nonempty `NO_COLOR` is set on a terminal that supports motion
- **THEN** the scene uses density and strokes without color, and
  measured status and input handoff work as in the colored console

### Requirement: Brand interactive metadata loading without changing the snapshot
The `metadata` command SHALL sweep one mint glint over the word `metadata`
in terminal stderr during acquisition, with a 320 ms cap. Work and exit
SHALL proceed without waiting for the sweep. Warnings and errors SHALL be
written immediately as permanent stderr lines. Successful snapshot stdout
SHALL remain byte-for-byte compatible.

#### Scenario: Pipe the snapshot while watching the progress
- **WHEN** `metadata` stdout is piped and stderr is a capable color terminal
- **THEN** the branding and intermediate frames appear only on stderr

#### Scenario: Identical snapshot with split streams
- **WHEN** the same deterministic input runs with stdout captured
  separately, first with stderr on a PTY and then with stderr in a file
- **THEN** both successful stdout captures match the pre-change reference
  bytes, including whitespace and the final newline
- **AND** terminal controls or startup decoration on stdout would cause
  a mismatch in the unmodified byte streams

#### Scenario: Diagnostic arrives during the sweep
- **WHEN** an acquisition warning or error arrives before the sweep ends
- **THEN** the diagnostic immediately occupies its own permanent line
  and stays visible after any further progress or exit

#### Scenario: Acquisition completes before the sweep
- **WHEN** successful or failed work finishes before the 320 ms cap
- **THEN** the sweep stops immediately and the command completes with its
  normal outcome without waiting for another frame

#### Scenario: Redirect or disable decorative metadata output
- **WHEN** stderr is redirected or static mode is selected
- **THEN** stderr omits the title and frames while retaining errors and warnings

#### Scenario: Metadata progress without color
- **WHEN** only `NO_COLOR` is nonempty on a capable terminal
- **THEN** the live phase and counters remain readable without the title sweep

### Requirement: Preserve safe PostgreSQL failure information
Local CLI diagnostics for PostgreSQL SHALL retain the operation, SQLSTATE
when the driver supplies it, and a safe description of the cause. Trusted
layout SHALL be rendered as real lines and untrusted fields SHALL be
escaped. Diagnostics SHALL omit passwords, connection strings, raw SQL,
and unchecked server details.

#### Scenario: PostgreSQL cannot read the metadata source
- **WHEN** the DBNames read fails with server SQLSTATE `42P01` for the
  expected `params` relation
- **THEN** stderr names the PostgreSQL DBNames read, shows `42P01` and
  the missing relation, and tells the operator to check that the target
  database is a 1C information base
- **AND** a failed standalone metadata run leaves stdout empty and exits 2

#### Scenario: Recoverable console query error
- **WHEN** PostgreSQL returns a recoverable query error
- **THEN** the console reports the failed operation and any safe
  available cause and SQLSTATE, reports elapsed phase time, rolls back
  the statement transaction, and accepts the next query

#### Scenario: No server error record
- **WHEN** the driver reports a connection or I/O failure without a server
  SQLSTATE
- **THEN** the CLI prints the operation and available safe cause without
  inventing a SQLSTATE or a remedy

### Requirement: Explain the next SDBL batch

Both providers' consoles SHALL accept `\explain [--db-plan]` at an empty
prompt to plan the next complete SDBL batch once, using the active execution
context. Both forms SHALL show the 1C stage graph without executing the
compiled queries or modifying the console's temporary definitions. Only
`--db-plan` SHALL request the native estimated plan. Help and completion
SHALL expose the command and its optional flag.

#### Scenario: Explain and return to normal input
- **WHEN** the user enters `\explain`, a multiline SDBL query with a bound
  parameter, then a second query
- **THEN** the first yields the logical graph using that parameter, access
  restrictions, catalog and available statistics, issues zero EXPLAIN or
  SHOWPLAN requests, and the second query executes normally

#### Scenario: Explain a batch with temporary tables or nested sections
- **WHEN** the explained batch references or changes temporary definitions
  or produces separate nested-section queries
- **THEN** compilation uses an isolated copy of the active definitions,
  reports each generated statement under its own label or reports that
  there is no SQL to plan, and identifies any runtime-only presentation work

#### Scenario: Provider refinement for one batch
- **WHEN** the user enters `\explain --db-plan` and supplies a query, then
  uses plain `\explain` for another query
- **THEN** only the first graph is enriched from PostgreSQL EXPLAIN JSON or
  SQL Server Showplan XML, using the active connection and session limits

#### Scenario: Provider refinement unavailable
- **WHEN** SQL Server denies SHOWPLAN or the provider cannot supply a usable
  plan for a compiled statement
- **THEN** the console prints the logical graph and identifies the unavailable
  refinement and reason

#### Scenario: Unknown option
- **WHEN** a user enters `\explain --unknown`
- **THEN** the console prints the supported syntax and leaves explain mode off

#### Scenario: Error or interruption
- **WHEN** compilation fails, plan permission is denied, input is discarded
  or an in-flight plan request fails or is cancelled
- **THEN** the one-shot mode is cleared, the console reports the outcome and
  accepts further SQL only on a usable session with normal execution restored

#### Scenario: Piped input and plain terminals
- **WHEN** the command is used with piped input or color is disabled
- **THEN** operator edges, estimates, coverage, multi-field filters and
  suggestions remain distinguishable by text, and provider data is escaped
  according to the existing terminal output rules

### Requirement: Collect missing optimizer statistics automatically

Both `\explain` and `\explain --db-plan` SHALL check referenced
physical tables before estimation and attempt to populate missing
statistics used by the logical estimator, under the connected user's
permissions. The console SHALL explain this persistent catalog effect in
help and report maintenance attempts and failures. The submitted query
SHALL never execute in either mode.

#### Scenario: Missing movement or predicate statistics
- **WHEN** a compiled query requires a missing column distribution or
  supported joint distinct count
- **THEN** collect the missing statistics, reload the catalog and use
  the new facts in the same command before any provider plan request.
  Repeating the command with complete statistics performs no maintenance.

#### Scenario: Collection unavailable
- **WHEN** the server refuses maintenance, the catalog is unavailable,
  or an explicit transaction is active
- **THEN** retain available evidence, report the limitation and keep
  unavailable estimates unknown. Do not retry maintenance for the same
  target within one command or elevate privileges.

### Requirement: Inspect generated SQL for a single estimated batch
The local console SHALL support `\explain --db-plan --sql` for one batch, printing escaped generated SQL for every planned statement even when native estimates are unavailable. SQL display SHALL be opt-in. The console SHALL include PostgreSQL physical details and group expressions in native plans.

#### Scenario: Opt-in statement text
- **WHEN** the user explains a generated read with --db-plan --sql
- **THEN** the console prints its SQL and estimated plan without running the read

### Requirement: Inspect relation sizes in the console
At an empty prompt `\dt+` SHALL use the existing `\dt` rows, ordering, six columns and object count, appending `Size`, `Indexes`, `Total`, `Est. rows` and `Stats updated`. Both providers SHALL use PostgreSQL 13 pretty sizes, whole estimated rows and ISO 8601 times (UTC for PostgreSQL, server local for SQL Server). Each invocation SHALL request current measurements for eligible tables. Plain `\dt` SHALL remain metadata-only.

#### Scenario: An indexed table
- **WHEN** a table has 16384 table bytes, 8192 index bytes and an estimate of 75 rows
- **THEN** its additional columns start with `16 kB`, `8192 bytes`, `24 kB` and `75`

#### Scenario: Repeated inspection
- **WHEN** the operator runs `\dt+` twice after a size change between commands
- **THEN** the second command uses fresh catalog measurements against the same resolved inventory without requiring `\refresh` or clearing temporary tables

#### Scenario: Discover the command
- **WHEN** the operator requests completion for `\dt` or reads `\help`
- **THEN** completion offers `\dt+` and help describes the size columns, estimated rows, statistics time and read-only behavior

### Requirement: Preserve the listing when measurements are unavailable
The console SHALL show `—` for each unknown or withheld value and distinguish measured zero. It SHALL withhold global metrics for ambiguous storage, multiple storage branches, data separation, active row restrictions or unproven full-row access under `\as`. Recoverable acquisition failures SHALL produce one escaped warning and preserve the session and listing.

#### Scenario: Unmeasured and empty tables
- **WHEN** one row lacks live storage and another table has measured zero bytes and no statistics date
- **THEN** the first shows five missing values and the second shows `0 bytes` for Size and `—` for Stats updated

#### Scenario: Restricted console
- **WHEN** `\as` selects a user whose access to a table is denied or row-restricted, or a manual `\restrict` applies
- **THEN** that table retains only its ordinary `\dt` information and all five new values are withheld

#### Scenario: A recoverable provider failure
- **WHEN** a provider refuses a measurement query and the session remains usable
- **THEN** the console reports the limitation once, keeps independently obtained facts and accepts the next command without trying maintenance or elevated credentials
