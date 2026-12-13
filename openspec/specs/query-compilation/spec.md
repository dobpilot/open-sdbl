# query-compilation Specification

## Purpose
Define bounded and deterministic compilation of 1C SDBL into PostgreSQL and
MSSQL SQL, with backend-correct output and machine-readable failures for
syntax, metadata resolution, and unsupported operations.

## Requirements

### Requirement: Bound query parsing work
The query compiler SHALL enforce a fixed nesting-depth limit while parsing
SDBL and SHALL report exceeding it as a positional diagnostic. No source
text, regardless of size or nesting, may abort the process.

#### Scenario: Deeply nested parentheses
- **WHEN** a query contains thousands of nested parentheses or chained unary
  operators
- **THEN** compilation returns a depth-limit diagnostic pointing at the
  source position where the limit was exceeded

### Requirement: Expose machine-readable diagnostic kinds
Every query diagnostic SHALL carry a machine-readable kind alongside its
message, and diagnostics wrapping lexical or metadata lookup failures SHALL
expose the underlying error through the standard error-source chain.

#### Scenario: Distinguishing failure classes
- **WHEN** compilation fails because a field is unknown and, separately,
  because a metadata object name is ambiguous
- **THEN** the two diagnostics expose distinct kinds without requiring
  message-text comparison

### Requirement: Report accurate diagnostic positions
Diagnostics raised while resolving metadata during compilation SHALL point
at the source token that triggered resolution rather than a fabricated
start-of-query position.

#### Scenario: Unknown metadata object
- **WHEN** the FROM clause names a metadata object that does not exist
- **THEN** the diagnostic's line and column locate that object name in the
  query source

#### Scenario: Unexpected end of query
- **WHEN** parsing fails because a required token is absent at end of input
- **THEN** the diagnostic offset, line, and column identify the actual end of
  the supplied source rather than the start of the query

### Requirement: Quote identifiers per SQL dialect
Generated SQL SHALL quote every identifier with the target dialect's
canonical quoting: double quotes with doubling for PostgreSQL and square
brackets with `]]` escaping for MSSQL, independent of session settings such
as `QUOTED_IDENTIFIER`.

#### Scenario: MSSQL identifier quoting
- **WHEN** a query is compiled for the MSSQL backend
- **THEN** every table, column, and alias identifier in the generated T-SQL
  uses bracket quoting

### Requirement: Reuse joins deterministically
Reference dereferencing and reference presentation SHALL share one join
deduplication key covering the source scope, source field, join target, and
reference type guard, so a join carrying a type guard is never silently
reused for an access requiring different guard semantics.

#### Scenario: Dereference and presentation of one multi-target field
- **WHEN** a query both dereferences and requests the presentation of the
  same multi-target reference field
- **THEN** the generated SQL joins each target with its own correctly
  guarded join and column references resolve against the matching join

### Requirement: Emit unique result column labels
Result labels SHALL be unique per statement and fit the dialect limit: UTF-8 bytes
for PostgreSQL, UTF-16 code units for MSSQL. Truncation SHALL end on a UTF-8
character boundary. Column metadata SHALL pair each emitted label with its kind.
Nested statements SHALL allocate independent label sets, permitting reuse of an
outer alias.

#### Scenario: Long colliding aliases
- **WHEN** two projection aliases exceed the dialect identifier limit and
  share a truncated prefix
- **THEN** the generated labels remain distinct and the compiled column list
  reports the emitted labels together with their kinds

#### Scenario: Alias reused across nesting levels
- **WHEN** a nested source projects `Сумма` and the outer query projects the
  derived column under the same alias
- **THEN** both statements emit the label and the compiled column list
  reports it once for the outer statement

### Requirement: Validate MSSQL year offsets at construction
The MSSQL backend SHALL validate its year offset when constructed and SHALL
reject values outside the supported range instead of overflowing during
compilation.

#### Scenario: Extreme offset
- **WHEN** an application constructs an MSSQL backend with an extreme
  integer offset
- **THEN** construction fails with an error and no later compilation can
  overflow date arithmetic

### Requirement: Bind prepared queries to their snapshot
A prepared query SHALL record the identity of the metadata snapshot it
was prepared against and SHALL refuse to compile with a snapshot whose
identity differs, reporting a machine-readable diagnostic instead of
resolving presentation plans against unrelated metadata.

#### Scenario: Compiling with a different snapshot
- **WHEN** a query prepared against one snapshot is compiled with a
  snapshot resolved from different metadata
- **THEN** compilation fails with a snapshot-mismatch diagnostic kind

#### Scenario: Compiling with the original snapshot
- **WHEN** the same snapshot used for preparation is supplied to compile
- **THEN** compilation proceeds normally

### Requirement: Bound total compilation work
Compilation SHALL enforce an overall work budget covering union
branches, projections, and reference resolution, so that a source text
within the parser's syntactic limits cannot consume unbounded CPU
through repetition. Charges SHALL reflect work proportional to the query
and the projected sources; catalog lookups by table name SHALL be indexed
so that the size of the information base does not consume the budget.

#### Scenario: Pathological repetition
- **WHEN** a query multiplies many union branches over sources whose
  field resolution is expensive
- **THEN** compilation either completes promptly or fails fast with a
  typed work-budget diagnostic

#### Scenario: Large information base
- **WHEN** a snapshot contains tens of thousands of live and SchemaStorage
  tables and a query joins two sources with dereferenced presentations
- **THEN** compilation succeeds within the work budget

### Requirement: Compile change-registration sources
The compiler SHALL accept the bilingual change-registration spelling
(`<ВидОбъекта>.<X>.Изменения` / `<ObjectKind>.<X>.Changes`) on a registered
object as a FROM source and generate SQL over that object's
change-registration table, projecting the exchange-plan node reference,
message number, and the object's key columns, for both supported
dialects.

#### Scenario: Selecting registered changes
- **WHEN** a query selects the changes of an object registered with an
  exchange plan
- **THEN** both dialects produce SQL over that object's
  change-registration table with node and key columns resolvable by
  name

### Requirement: Compile calculation-kind dependency sources
The compiler SHALL expose leading, base, and displaced calculation-kind
tables as tabular-section-like sources of their chart of calculation
kinds on both dialects.

#### Scenario: Leading calculation kinds
- **WHEN** a query selects from the leading-calculation-kinds table of a
  chart of calculation kinds
- **THEN** the generated SQL reads the dependency table joined to its
  owner keys

### Requirement: Compile extension-added attributes as ordinary fields
Attributes added by configuration extensions SHALL be usable wherever
base attributes are: projection, filtering, ordering, and dereference,
compiling to the extension's physical columns without dedicated syntax.

#### Scenario: Filtering by an extension attribute
- **WHEN** a query filters on an attribute that exists only in an
  extension
- **THEN** compilation succeeds on both dialects and references the
  extension table's column

### Requirement: Diagnose resolve-only service sources
Service tables resolved as metadata but without query support SHALL
produce a machine-readable diagnostic when used as a FROM source, not
silent failure or invalid SQL.

#### Scenario: Unsupported service source
- **WHEN** a query names a resolve-only service table as its source
- **THEN** compilation fails with a typed unsupported-feature diagnostic
  naming the table

### Requirement: Expose structured output column kinds
Every compiled output SHALL pair its emitted label with a structured `ColumnKind`
derived from the resolved live catalog and SchemaStorage without database round
trips. Each physical member of a queryable field SHALL expose that same kind. The
public `TypeValue` codec SHALL encode and decode the five-byte platform
representation (`_TYPE` tag then big-endian `RTRef` table number) and name the
type through a snapshot.

#### Scenario: Output kind detail
- **WHEN** a caller inspects an output column
- **THEN** references carry resolved target object IDs and a runtime-typed flag;
  binary and string carry optional length, number optional precision and scale.
  Other kinds distinguish boolean, date-time, UUID, literal `NULL`, literal
  `НЕОПРЕДЕЛЕНО`, type value and unknown catalog type with its raw name.

#### Scenario: Numeric catalog column
- **WHEN** a projected column is declared as `numeric(10,2)` on PostgreSQL or
  MSSQL
- **THEN** the compiled column kind is a number with precision 10 and scale 2

#### Scenario: Reference field
- **WHEN** a projected field is a SchemaStorage reference to one catalog
- **THEN** the compiled column kind is a reference whose targets contain that
  catalog's object ID and whose runtime-typed flag is false

#### Scenario: Unknown catalog type
- **WHEN** a projected column has a catalog type the compiler does not
  classify
- **THEN** the compiled column kind is unknown and carries the raw type name

#### Scenario: Type value column
- **WHEN** a projected column is `ТИПЗНАЧЕНИЯ(Т.Объект)`
- **THEN** the compiled column kind is `Type`, and `TypeValue::decode` turns
  the five bytes `0x08` + `RTRef` into the referenced object

### Requirement: Emit native-typed projections
SQL SHALL project physical columns, scalar expressions and aggregates in native
types. Permitted conversions are MSSQL `_YearOffset` correction to logical dates
and a PostgreSQL text cast for 1C `mchar`/`mvarchar` with undocumented binary wire
format. Presentation functions MAY convert arguments to text for their string
result.

#### Scenario: Extension strings in projections
- **WHEN** an outer or nested PostgreSQL statement projects an `mchar`/`mvarchar`
  column or a computed `String` expression whose operands may carry that type
- **THEN** the projection casts it to text, avoiding another cast if the
  expression already ends with one

#### Scenario: Native reference projection
- **WHEN** a query projects a catalog `Ссылка`
- **THEN** generated SQL selects the physical reference column without a hex
  or text conversion

#### Scenario: MSSQL date with year offset
- **WHEN** a date column is projected for MSSQL with a non-zero year offset
- **THEN** generated SQL wraps it in `DATEADD(year, -offset, …)` and emits no
  `CONVERT`

#### Scenario: PostgreSQL 1C string type
- **WHEN** a `mvarchar` column is projected for PostgreSQL
- **THEN** generated SQL casts it to `text`

#### Scenario: PostgreSQL character expression
- **WHEN** a query projects `ЕСТЬNULL(Т.Наименование, "нет")`,
  `ВЫБОР … ТОГДА Т.Наименование … КОНЕЦ`, or `МАКСИМУМ(Т.Наименование)`
  over such a column
- **THEN** generated SQL casts that expression to `text`, and the driver
  decodes the value

### Requirement: Project every reference as one column
A reference field SHALL occupy exactly one output column. Without an `RTRef`
member the column SHALL be the 16-byte `RRRef` value. With an `RTRef` member
the column SHALL be the binary concatenation of the 4-byte big-endian
`RTRef` and the 16-byte `RRRef`, and its kind SHALL be marked runtime-typed.
Other members of a compound field SHALL remain separate columns.

#### Scenario: Multi-type reference projection
- **WHEN** a query projects a field whose physical members are `_RTRef` and
  `_RRRef`
- **THEN** generated SQL emits one column concatenating both members and the
  compiled column kind is a runtime-typed reference

#### Scenario: Compound value members
- **WHEN** a compound field also stores `_S` and `_N` members
- **THEN** those members are projected as separate string and number columns

### Requirement: Diagnose UNION kind mismatches
Incompatible UNION kinds at the same position SHALL fail before execution with an
unsupported-feature diagnostic at the union token. `NULL` and unknown catalog
types match any kind; type parameters, including length and precision, are
ignored. Branch references differing in width or targets SHALL widen to one
equal-width runtime-typed payload with the union of targets. For equal field
counts but different SQL column counts, the diagnostic SHALL name the first field
of differing width.

#### Scenario: Reference joined with string
- **WHEN** the first branch projects a reference and the second projects a
  string in the same position
- **THEN** compilation fails with an unsupported-feature diagnostic at the
  union keyword

#### Scenario: NULL branch
- **WHEN** one branch projects `NULL` where the other projects a number
- **THEN** compilation succeeds and the column kind is number

#### Scenario: Fixed and runtime-typed reference branches
- **WHEN** one branch projects a catalog `Ссылка` and the other projects a
  runtime-typed `Регистратор`
- **THEN** the catalog branch is rendered as `RTRef ‖ RRRef` with the
  catalog's type number and the merged column kind is a runtime-typed
  reference containing the catalog among its targets

#### Scenario: Width mismatch names the field
- **WHEN** a branch renders a field over fewer SQL columns than the first
  branch does
- **THEN** the diagnostic names that field and both widths

### Requirement: Render SQL for the selected MSSQL dialect level
The MSSQL backend value SHALL carry a dialect level (`Sql2008` or `Sql2012`,
defaulting to `Sql2012`) that every compilation, preparation, and
presentation-lookup path honours. On `Sql2008` generated T-SQL SHALL use
only functions available on SQL Server 2008, emulating newer functions with
equivalent arithmetic, and SHALL produce the same logical values as on
`Sql2012`. Statements that never needed newer functions SHALL be identical
across levels.

#### Scenario: Beginning of period on SQL Server 2008
- **WHEN** `НАЧАЛОПЕРИОДА(Дата, МЕСЯЦ)` is compiled with the `Sql2008` level
- **THEN** generated SQL uses `DATEADD`/`DATEDIFF` from a `datetime2` base
  and contains no `DATETIME2FROMPARTS`

#### Scenario: Level parity
- **WHEN** a query without `НАЧАЛОПЕРИОДА` is compiled on both levels
- **THEN** the generated SQL is identical

#### Scenario: Default level
- **WHEN** an application constructs `MsSqlBackend::new(year_offset)` without
  choosing a level
- **THEN** the backend reports `Sql2012` and generates the same SQL as before
  levels existed

### Requirement: Emit PostgreSQL SQL for a stated minimum server
Generated PostgreSQL SQL SHALL target PostgreSQL 13 or newer — the
releases the vendor ships with the platform — so that one stateless
backend serves every supported server. Constructs newer than that
minimum SHALL NOT be generated.

#### Scenario: Balance anchor aggregate
- **WHEN** an accumulation-register balance query is compiled
- **THEN** the anchor period uses `MAX(CASE WHEN … END)` rather than
  `FILTER (WHERE …)`

#### Scenario: Full join of two sources
- **WHEN** a branch joins two sources with `ПОЛНОЕ СОЕДИНЕНИЕ`
- **THEN** generated SQL contains a native `FULL JOIN`, which every
  targeted server plans directly

### Requirement: Diagnose parameter binding failures
The compiler SHALL report a `Parameter` diagnostic kind when a referenced
parameter has no supplied value, when a supplied parameter is never
referenced by the source, when a list value appears outside an `В`/`IN`
operand, or when a list contains a nested list. Missing-value and misplaced
diagnostics SHALL be positioned at the offending token; the unused-parameter
diagnostic MAY be unpositioned. Preparation SHALL NOT require parameter
values.

#### Scenario: Missing value
- **WHEN** the source references `&Период` and the options carry no
  parameter of that name in any letter case
- **THEN** compilation fails with a `Parameter` diagnostic located at the
  `&Период` token

#### Scenario: Unused value
- **WHEN** the options carry a parameter the source never references
- **THEN** compilation fails with a `Parameter` diagnostic naming it

#### Scenario: Preparation without values
- **WHEN** a parameterized source is prepared
- **THEN** preparation succeeds and the presentation request is collected

### Requirement: Diagnose temporary-table failures
`QueryDiagnosticKind` SHALL include a `TemporaryTable` variant reported
with the offending token for an unknown, hidden, or duplicate temporary
table name, an `ДОБАВИТЬ` structure mismatch, an index field outside the
selection list, a `TempTablesManager` bound to another dialect or holding
its maximum of 256 definitions, and a batch that returns no rows when
compiled through an entry point that must return SQL. Callers matching the
non-exhaustive enum SHALL keep their fallback arm.

#### Scenario: Unknown temporary table
- **WHEN** a statement reads `ИЗ ВТ` and no visible definition named `ВТ`
  exists
- **THEN** the diagnostic kind is `TemporaryTable` and its position is the
  `ВТ` token

#### Scenario: Duplicate definition
- **WHEN** a batch places `ВТ` twice without dropping it in between
- **THEN** the diagnostic kind is `TemporaryTable` at the second name token

### Requirement: Accept the allowed keyword in statement position
The first top-level branch SHALL accept `РАЗРЕШЕННЫЕ`/`ALLOWED` directly after
`ВЫБРАТЬ`, before `РАЗЛИЧНЫЕ`/`DISTINCT` and `ПЕРВЫЕ`/`TOP`. It applies to all
nested queries and union branches of that statement. In a later branch or nested
query it SHALL produce `Syntax` at the keyword. Other batch statements without the
keyword read unrestricted.

#### Scenario: Keyword order
- **WHEN** a statement starts with `ВЫБРАТЬ РАЗРЕШЕННЫЕ РАЗЛИЧНЫЕ ПЕРВЫЕ 10`
- **THEN** the statement compiles with distinct rows and a row limit

#### Scenario: Keyword in a nested query
- **WHEN** a source is `(ВЫБРАТЬ РАЗРЕШЕННЫЕ … ) КАК В`
- **THEN** compilation fails with a `Syntax` diagnostic at the keyword

### Requirement: Request access restrictions for allowed statements
Preparation SHALL collect a `RestrictionRequest` listing every metadata
object, together with the tabular-section name when the source is a
tabular section, that statements carrying the keyword read through
`ИЗ`, joins, nested queries, `В (ВЫБРАТЬ …)` subqueries, and virtual
tables, deduplicated and in stable order. Temporary tables and derived
sources SHALL NOT appear. The request SHALL be empty for a batch without
the keyword.

#### Scenario: Joined sources
- **WHEN** `ВЫБРАТЬ РАЗРЕШЕННЫЕ …` joins a catalog with a document tabular
  section
- **THEN** the request lists the catalog and the document with its section
  name, once each

#### Scenario: Statement without the keyword
- **WHEN** a batch reads tables only through statements without the keyword
- **THEN** the request is empty

### Requirement: Apply access restrictions as source-level conjunctions
`CompileOptions::restrictions` SHALL supply `AccessRestriction` values with target
object, optional section name and SDBL condition. In a statement with the keyword,
restricted plain FROM and join sources SHALL use the same derived-table wrapper.
Virtual sources SHALL conjoin restrictions with their own predicates. An
unrestricted target or statement without the keyword SHALL keep its SQL.
Restrictions SHALL remain separate from user predicates.

#### Scenario: Plain restriction wrapper
- **WHEN** a plain source has a matching restriction
- **THEN** the derived table aliased `__restricted` projects every physical
  column. The condition compiles as `ГДЕ` over `ИЗ <target>`, with unqualified
  fields, one-hop `LEFT JOIN` dereferences inside the wrapper, nested `В (ВЫБРАТЬ
  …)` and session-only parameters. Sources of the restriction’s nested queries are
  unrestricted.

#### Scenario: Virtual-table restriction vocabulary
- **WHEN** a restriction applies to a slice, balance or turnover source
- **THEN** only direct fields supported by that virtual table’s own condition are
  accepted

#### Scenario: Restricted catalog in a join
- **WHEN** a restricted catalog is the right side of a `ЛЕВОЕ СОЕДИНЕНИЕ`
- **THEN** the join reads `(SELECT … FROM <table> AS "__restricted" WHERE
  <condition>) AS <alias>` and the query's `ГДЕ` stays unchanged

#### Scenario: Dereference inside a restriction
- **WHEN** the restriction text is `Владелец.Ответственный = &Пользователь`
- **THEN** the derived table left-joins the owner target and compares its
  attribute with the session parameter value

#### Scenario: Restricted balance source
- **WHEN** an accumulation-register `Остатки` source has a restriction on a
  dimension
- **THEN** the condition is conjoined to the totals and movement predicates

#### Scenario: Unrestricted target
- **WHEN** the application supplies no restriction for a requested target
- **THEN** the generated SQL is identical to the SQL without the keyword

### Requirement: Resolve session parameters
`CompileOptions::session` SHALL supply `SessionParameters`, a set of named
values unique by case-insensitive name. `&Имя` in a query SHALL resolve to
the query parameter of that name when supplied and to the session
parameter otherwise; a session parameter that no query or restriction
references SHALL NOT be an error. Restriction text SHALL see session
parameters only.

#### Scenario: Session fallback
- **WHEN** the query references `&ТекущийПользователь` and only the session
  parameters carry it
- **THEN** the session value is inlined

#### Scenario: Query value wins
- **WHEN** both the query parameters and the session parameters carry `&Орг`
- **THEN** the query value is inlined

### Requirement: Diagnose restriction failures
The compiler SHALL report a `Restriction` diagnostic kind when a
restriction's text fails to lex, parse, resolve, or generate, positioned
inside the restriction text and naming the target in the message; when a
supplied restriction matches no target read by a statement with the
keyword; and when two restrictions name the same target. Preparation SHALL
NOT require restrictions.

#### Scenario: Unknown field in the restriction
- **WHEN** the restriction text names a field the target does not have
- **THEN** compilation fails with a `Restriction` diagnostic whose position
  is the field token inside the restriction text

#### Scenario: Unused restriction
- **WHEN** a restriction names an object no statement with the keyword
  reads
- **THEN** compilation fails with a `Restriction` diagnostic naming it

### Requirement: Resolve data separator values from session parameters
Bound compilation SHALL resolve global conditional separation first under the
global-condition rules for missing, false or unsupported states. With no global
binding or a true condition, it SHALL resolve the bound use flag before the value,
using session parameters only. Unread tables require no parameters. Preparation
SHALL collect restriction requests without values and without failing on separator
state.

#### Scenario: Bound use flag
- **WHEN** a table read needs a separator whose bound use parameter is unset
- **THEN** the structural missing-session-parameter diagnostic names the use
  parameter at the first source token reading a table with its column. A false
  Independent flag rejects the table before execution even with a supplied value,
  without unrestricted SQL or a value request.

#### Scenario: Resolving the separator value
- **WHEN** the use flag is true
- **THEN** use the configured value binding or, absent one, the common-attribute
  name. A missing Independent value retains the structural
  missing-session-parameter diagnostic. A false IndependentAndShared use flag
  disables its predicates without requiring a value; with no bound use flag a
  missing IndependentAndShared value retains its typed empty predicate.

#### Scenario: Disabled independent separator
- **WHEN** a read table has an Independent separator with a false use parameter
- **THEN** compilation rejects the table without SQL execution and without a missing-value request

#### Scenario: Lazy use then value
- **WHEN** a read table has an Independent separator with both bound parameters missing
- **THEN** the first diagnostic requests the use parameter, and a retry with true requests the value parameter

#### Scenario: Unused table
- **WHEN** another table lacking the separator column is read
- **THEN** the missing bound use and value parameters cause no diagnostic

#### Scenario: Preparation
- **WHEN** preparation processes a separated source without parameter values
- **THEN** it collects existing requests and does not execute SQL or report missing separator parameters

#### Scenario: Session value
- **WHEN** the bound use flag is true and the value parameter is 7
- **THEN** every read table with that separator is filtered by its column equal to 7

#### Scenario: Shared default
- **WHEN** no use parameter is bound and no value is supplied for IndependentAndShared
- **THEN** its existing typed empty-value predicate remains applicable

#### Scenario: Disabled separator
- **WHEN** a bound Independent use flag is false
- **THEN** the table is rejected rather than read without a predicate

#### Scenario: Independent separator without a value
- **WHEN** the use flag is true and the bound Independent value is unset
- **THEN** compilation exposes its missing session parameter name structurally

#### Scenario: Disabled shared separator
- **WHEN** a read table has an IndependentAndShared separator with a false use flag
- **THEN** no separator predicate is emitted and no value parameter is required

### Requirement: Filter every separated table by its separator
The compiler SHALL conjoin `<alias>."_Fld<N>" = <value>` for each declared
separator column on every physical table read, including each extension `UNION
ALL` branch declaring it. Temporary tables and derived sources SHALL receive no
filter. Tables without the column and snapshots without separators SHALL produce
SQL byte-identical to compilation without this rule.

#### Scenario: Physical reads requiring separation
- **WHEN** compilation reads main tables, tabular sections, change-registration or
  calculation-kind tables, dereference or presentation joins,
  slice/balance/turnover bases, constants, nested sources including `В (ВЫБРАТЬ
  …)`, or restriction bodies
- **THEN** each physical read applies its declared separator predicates

#### Scenario: Separator placement across joins
- **WHEN** a query uses joins
- **THEN** `ВНУТРЕННЕЕ` and `ЛЕВОЕ` sources put their predicate in their own `ON`,
  as do dereference and presentation joins. The first source and right-joined
  sources use the next null-extending right join’s `ON` or otherwise `WHERE`. Each
  direction of full-join emulation filters the null-extended side in `ON` and the
  preserved side in `WHERE`.

#### Scenario: Reference filter seeks the primary key
- **WHEN** `ВЫБРАТЬ … ИЗ Справочник.Номенклатура ГДЕ Ссылка = &Ссылка`
  compiles on a separated base
- **THEN** the `WHERE` reads `"_Fld<N>" = <value> AND "_IDRRef" = <id>`

#### Scenario: Left join and dereference
- **WHEN** a catalog is joined with `ЛЕВОЕ СОЕДИНЕНИЕ` and a field of the
  left side is dereferenced
- **THEN** the left side is filtered in `WHERE`, and the joined table and
  the dereference join each carry the predicate in their `ON`

#### Scenario: Full join
- **WHEN** two separated tables are joined with `ПОЛНОЕ СОЕДИНЕНИЕ`
- **THEN** both `LEFT JOIN` directions of the emulation filter the joined
  side in `ON` and the base side in `WHERE`, so no row of another area
  survives as an unmatched row

#### Scenario: Extension branch without the column
- **WHEN** an object's `X1` extension table does not declare the
  separator column
- **THEN** only the base branch of the `UNION ALL` carries the predicate

#### Scenario: Base without separators
- **WHEN** the snapshot has no separator fields
- **THEN** the generated SQL is unchanged

### Requirement: Compile the constants table source
`Константы`/`Constants` SHALL expose each constant with a live `_Const<N>` table
by name, typed as in its single-constant source, without standard fields. The
derived source SHALL read only referenced constants (`*` selects all), produce
exactly one row and use a one-row stand-in if none are referenced. Each branch
SHALL apply separators. A referenced constant with a disabled separator SHALL
yield `UnsupportedFeature` at the source naming the constant. `Константа.Имя`
keeps its rendering.

#### Scenario: Combining constant columns
- **WHEN** the source reads multiple constants
- **THEN** one `SELECT` per constant projects its physical columns and `CAST(NULL
  AS <catalog type>)` for other constants’ columns; `UNION ALL` combines them and
  `MAX` per column without `GROUP BY` yields the single row

#### Scenario: Two constants
- **WHEN** `ВЫБРАТЬ К.А, К.Б ИЗ Константы КАК К` compiles
- **THEN** the source is `(SELECT MAX(u."_Fld<A>") …, MAX(u."_Fld<B>") …
  FROM (SELECT t."_Fld<A>", CAST(NULL AS <type of B>) FROM "_Const<A>" AS
  t UNION ALL SELECT CAST(NULL AS <type of A>), t."_Fld<B>" FROM
  "_Const<B>" AS t) AS u) AS "К"` and constants the statement does not
  reference are absent

#### Scenario: Unwritten constant
- **WHEN** a referenced constant's table has no rows
- **THEN** the query still returns one row with `NULL` in that column

#### Scenario: Reference constant dereference
- **WHEN** `ВЫБРАТЬ Константы.Организация.Наименование ИЗ Константы`
  compiles
- **THEN** the derived table projects the `RRef` and `_TYPE` columns and
  the dereference renders as a `LEFT JOIN` on them

#### Scenario: Disabled separator
- **WHEN** a referenced constant table declares a separator column and the
  separator is disabled for the statement
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic naming
  the constant

### Requirement: Compare a composite field with a value
Multi-member fields SHALL support `=`, `<>` and `В (…)`. Each predicate SHALL test
the value’s `_TYPE` tag and corresponding member. A reference also tests `RTRef`;
a single-reference-type field without `RTRef` synthesizes it from the
discriminator. An impossible type SHALL compare false; an unbound parameter SHALL
render as a comparison with `NULL`.

#### Scenario: Reference value
- **WHEN** `ГДЕ Т.Объект = &Ссылка` compares a composite field with a
  bound catalog reference
- **THEN** only rows holding that reference answer, as on the platform

#### Scenario: Value of another stored type
- **WHEN** the same field is compared with a string
- **THEN** only rows holding that string answer

#### Scenario: List of values
- **WHEN** `ГДЕ Т.Объект В (НЕОПРЕДЕЛЕНО, ЗНАЧЕНИЕ(…), "текст")` is
  compiled
- **THEN** the predicate is the disjunction of the member comparisons of
  the listed values

#### Scenario: Value of an impossible type
- **WHEN** a composite field that holds no number is compared with one
- **THEN** the comparison answers no rows instead of reporting a
  diagnostic

### Requirement: Precedence of the negation operator
`НЕ` / `NOT` SHALL bind looser than every comparison and tighter than `И`,
so that it negates the comparison, `ПОДОБНО`, `В`, `В ИЕРАРХИИ`, `ССЫЛКА`
or `ЕСТЬ NULL` written to its right, and groups before a conjunction. The
unary sign operators keep binding to the operand next to them.

#### Scenario: Negated comparison
- **WHEN** `ГДЕ НЕ Т.Цена = 10` is compiled
- **THEN** the predicate negates the comparison, answering every row whose
  price differs from ten, as the platform does

#### Scenario: Negation before a conjunction
- **WHEN** `ГДЕ НЕ Т.Цена > 10 И Т.Цена < 30` is compiled
- **THEN** the negation covers only the first comparison

### Requirement: Joins nested inside a join source
A join source SHALL accept further joins written before its own `ПО`, so
that the conditions close in reverse order, and the group SHALL compile as
the flat chain of the same joins with the outer one first. Where that
rewrite would change the result — an outer `ЛЕВОЕ`, `ПРАВОЕ` or `ПОЛНОЕ`
join containing a join that is not `ЛЕВОЕ` — the compiler SHALL report an
unsupported-feature diagnostic instead.

#### Scenario: Group of left joins
- **WHEN** `A ЛЕВОЕ СОЕДИНЕНИЕ B ЛЕВОЕ СОЕДИНЕНИЕ C ПО <B‑C> ПО <A‑B>` is
  compiled
- **THEN** the SQL joins B on the second condition and C on the first,
  answering what the platform answers

#### Scenario: Inner join inside a left join
- **WHEN** the nested join is `ВНУТРЕННЕЕ`
- **THEN** the compiler reports that the grouping is not supported

### Requirement: Nesting budget fits a small stack
The parser SHALL report `TooDeep` before a nested expression can exhaust
the stack of a small thread, and the budget SHALL be 64 nesting levels.

#### Scenario: Deeply nested functions
- **WHEN** a query nests a date function far beyond the budget
- **THEN** the compiler reports that the nesting depth exceeds the limit
  of 64 instead of aborting the process

### Requirement: Simple form of ВЫБОР
`ВЫБОР <выражение> КОГДА <значение> ТОГДА …` SHALL compile every
alternative as the comparison of the subject with the value of that
alternative, using the same rules as a comparison written in `ГДЕ`, so
that references, composite fields and type values answer alike. A subject
that is `NULL` SHALL match no alternative.

#### Scenario: Alternatives of a simple ВЫБОР
- **WHEN** `ВЫБОР Т.Цена КОГДА 10 ТОГДА "десять" ИНАЧЕ "прочее" КОНЕЦ` is
  compiled
- **THEN** rows whose price is ten answer the first value and every other
  row answers the alternative, as on the platform

#### Scenario: Type value as the subject
- **WHEN** the subject is `ТИПЗНАЧЕНИЯ(поле)` and an alternative is
  `ТИП(Справочник.X)`
- **THEN** the alternative matches the rows holding a reference to that
  catalog

### Requirement: Tabular sections of every kind that has them
A tabular-section source SHALL be accepted for every object kind that
stores tabular sections — catalogs, documents, charts of characteristic
types, charts of accounts, charts of calculation types, business
processes, tasks and exchange plans — and refused for the kinds that have
none.

#### Scenario: Tabular section of a business process
- **WHEN** `ИЗ БизнесПроцесс.X.ТабличнаяЧасть КАК Т` is compiled
- **THEN** the source resolves to the tabular-section table of that
  business process

### Requirement: Metadata names spelled like keywords
The kind, object and value names of `ЗНАЧЕНИЕ(…)` SHALL accept a name
that the lexer reads as a keyword, because nothing but a name may appear
in those positions.

#### Scenario: Enumeration value named like a keyword
- **WHEN** `ЗНАЧЕНИЕ(Перечисление.X.НеОпределено)` is compiled
- **THEN** the value resolves like any other predefined value

### Requirement: Read a document journal
`ЖурналДокументов.<Имя>` / `DocumentJournal.<Name>` SHALL be a source. Its
standard fields SHALL be `Ссылка` — the reference of the registered
document, stored as one column for a journal of a single document kind and
as the `RTRef ‖ RRRef` pair otherwise — together with `Тип`, which answers
the type value of that reference, and `Дата`, `Номер`, `ПометкаУдаления`
and `Проведен`. The journal's own columns SHALL answer under their
metadata names.

#### Scenario: Projection of a journal
- **WHEN** `ВЫБРАТЬ Ж.Ссылка, Ж.Дата, Ж.Номер, Ж.Клиент ИЗ
  ЖурналДокументов.ЖурналПродаж КАК Ж` is compiled
- **THEN** each field reads its column of the journal table

#### Scenario: Type of the registered document
- **WHEN** `Ж.Тип` is read
- **THEN** it answers the type value of the journal's reference, which
  compares with `ТИП(Документ.X)`

#### Scenario: Dereference through the journal reference
- **WHEN** `Ж.Ссылка.Дата` is read from a journal of a single document kind
- **THEN** the document is joined and its field answers

### Requirement: Standard fields of business processes and tasks
A business process SHALL expose `Completed` / `Завершен`, `Started` /
`Стартован` and `HeadTask` / `ВедущаяЗадача`; a task SHALL expose `Name` /
`Наименование`, `Executed` / `Выполнена`, `BusinessProcess` /
`БизнесПроцесс` and `Point` / `ТочкаМаршрута`, next to the reference,
date, number and deletion mark they already carry.

#### Scenario: Task list
- **WHEN** `ВЫБРАТЬ З.Наименование, З.Выполнена, З.БизнесПроцесс ИЗ
  Задача.X КАК З` is compiled
- **THEN** each name reads its column of the task table

#### Scenario: Business process state
- **WHEN** `ГДЕ Б.Завершен` filters a business process
- **THEN** the predicate reads the `Completed` column

### Requirement: Nested tabular-section projection is named
A field path followed by `.(…)` or `.*` asks for a tabular section as a
nested result inside one column. The compiler SHALL report an
unsupported-feature diagnostic that names that construct, because one SQL
statement returns no nested result.

#### Scenario: Nested column list
- **WHEN** `ВЫБРАТЬ Т.Состав.(Ссылка, НомерСтроки) ИЗ Справочник.X КАК Т`
  is compiled
- **THEN** the diagnostic says the nested tabular-section result is not
  supported and points at the construct

#### Scenario: Nested wildcard
- **WHEN** the projection is `Т.Состав.*`
- **THEN** the same diagnostic is reported

### Requirement: Read a filter criterion
`КритерийОтбора.<Имя>(<значение>)`/`FilterCriterion` SHALL return every object
whose listed content field holds the value. `UNION ALL` combines one `SELECT` per
field, projecting a single `Ссылка` as `RTRef ‖ RRRef`. It SHALL dereference,
group and join as a derived-source reference. Reference values compare by 16-byte
identifier; a criterion without a live content field SHALL be refused.

#### Scenario: Objects found by a criterion
- **WHEN** `ВЫБРАТЬ К.Ссылка ИЗ КритерийОтбора.X(&Значение) КАК К` is
  compiled
- **THEN** the relation unites one selection per content field, each
  filtered by the value

#### Scenario: Dereference of the found object
- **WHEN** `К.Ссылка.Наименование` is read
- **THEN** each target is joined under its own type guard, as for any
  payload reference

### Requirement: Correlated subquery of a predicate
Predicate subqueries SHALL resolve enclosing source qualifiers to the outer alias
and filter by the current outer row. A local source shadows an outer qualifier of
the same name. Unqualified names SHALL resolve only against local sources. Derived
sources SHALL continue to reject outer qualifiers.

#### Scenario: Existence check
- **WHEN** `ГДЕ Т.Код В (ВЫБРАТЬ Л.Код ИЗ Справочник.X КАК Л ГДЕ
  Л.Дата = Т.Дата)` is compiled
- **THEN** the subquery compares with the outer alias, as on the platform

#### Scenario: Derived source stays uncorrelated
- **WHEN** an outer qualifier is used inside `ИЗ (ВЫБРАТЬ …) КАК Д`
- **THEN** the compiler reports an unknown field

#### Scenario: Inner source hides the outer one
- **WHEN** `ИЗ Справочник.X КАК Т ГДЕ Т.Код В (ВЫБРАТЬ Т.Код ИЗ Справочник.Y КАК Т ГДЕ Т.Дата > &Д)`
  is compiled
- **THEN** every `Т` inside the subquery is the subquery's own source

### Requirement: Order of an enumeration value
`Порядок` / `Order` SHALL name the `EnumOrder` column, which the platform
answers as the zero-based declaration order of the value.

#### Scenario: Ordering by the declaration order
- **WHEN** `ВЫБРАТЬ П.Порядок ИЗ Перечисление.X КАК П` is compiled
- **THEN** the column answers 0, 1, 2 … in declaration order

### Requirement: Presentation of a source
`Источник.Представление` SHALL present the reference of that source,
deferred to the application exactly as `ПРЕДСТАВЛЕНИЕССЫЛКИ` of its
reference field is. A source whose rows carry no reference SHALL be
refused with a diagnostic naming it.

#### Scenario: Presentation of a catalog source
- **WHEN** `ВЫБРАТЬ Т.Представление ИЗ Справочник.X КАК Т` is compiled
- **THEN** the column is requested as a presentation of that catalog's
  reference

### Requirement: Alternatives of different types
Projected `ВЫБОР` or `ЕСТЬNULL` with differently typed alternatives SHALL emit the
platform composite representation: per-row `_TYPE`, one column per alternative
type and the reference payload when used. Each branch fills its own member and
writes typed zeroes to the rest. Member labels SHALL use the projection label and
ordinary composite-field suffixes.

#### Scenario: Comparing mixed ВЫБОР alternatives
- **WHEN** `ВЫБОР` is compared with a value
- **THEN** an alternative of another kind renders as `NULL` and cannot satisfy the
  comparison. Comparison with `NULL` or an unbound parameter uses the first typed
  alternative as the reference kind. For a mismatched alternative `<>` returns
  `NULL`, unlike the platform’s true.

#### Scenario: String and reference alternatives
- **WHEN** `ВЫБОР КОГДА … ТОГДА "дорого" ИНАЧЕ Т.Клиент КОНЕЦ КАК Смесь`
  is projected
- **THEN** the result carries `Смесь` with the reference payload,
  `Смесь_S` with the string and `Смесь_TYPE` with the discriminator

#### Scenario: Alternatives of two primitive types
- **WHEN** the alternatives are a number and a string
- **THEN** only the number, string and discriminator members are projected

#### Scenario: Reference and boolean alternatives compared
- **WHEN** `ГДЕ ВЫБОР КОГДА Д.Проведен ТОГДА Д.Организация ИНАЧЕ ЛОЖЬ КОНЕЦ = &Организация`
  is compiled
- **THEN** the `CASE` keeps the reference alternative and renders `ЛОЖЬ`
  as `NULL`, compared with the parameter

### Requirement: An alias hides the object name
A source that declares an alias SHALL be addressed by that alias alone.
The object name SHALL qualify only a source written without an alias,
which the platform does not accept at all and the compiler keeps as a
convenience.

#### Scenario: The same catalog read twice
- **WHEN** one statement reads a catalog under an alias and a nested
  statement reads it under another
- **THEN** each qualifier names exactly one source

### Requirement: A tabular section named as a field
A name that resolves to no field but names a tabular section of the source
SHALL report that a tabular section as a nested result of the selection is
not supported.

#### Scenario: Tabular section in the selection list
- **WHEN** `ВЫБРАТЬ Т.Состав ИЗ Справочник.X КАК Т` is compiled
- **THEN** the diagnostic names the nested result instead of an unknown
  field

### Requirement: Periodicity of ОстаткиИОбороты
`ОстаткиИОбороты` SHALL accept a calendar periodicity, group the
movements of the interval into those periods and expose `Период`, which is
what the platform answers where no balance column is read. A period
completion method SHALL be accepted only together with a periodicity, as
both methods answer the same rows there. A balance column of a periodic
table SHALL be refused, because its value is a running sum over the
periods before it, which the platform accumulates outside SQL.

#### Scenario: Turnovers by month
- **WHEN** `ВЫБРАТЬ О.Период, О.КоличествоОборот ИЗ
  РегистрНакопления.X.ОстаткиИОбороты(, , Месяц, ) КАК О` is compiled
- **THEN** the relation groups the movements by month and answers one row
  per month with movements

#### Scenario: Balance of a periodic table
- **WHEN** the statement reads `КоличествоНачальныйОстаток` of a periodic
  table
- **THEN** the compiler reports that a periodic table answers no balance
  column

### Requirement: Condition without a source
A statement without a source SHALL accept `ГДЕ` and render it as a
`WHERE` clause with no `FROM`, which is what the platform answers: a false
condition yields no row and a true one yields the single row of the
projection.

#### Scenario: Constant row filtered away
- **WHEN** `ВЫБРАТЬ 1 КАК Т ГДЕ ЛОЖЬ` is compiled and executed
- **THEN** no row is answered

### Requirement: Value type of a chart of characteristic types
`ТипЗначения` / `ValueType` SHALL name the `Type` column of a chart of
characteristic types.

#### Scenario: Projecting the value type
- **WHEN** `ВЫБРАТЬ П.ТипЗначения ИЗ ПланВидовХарактеристик.X КАК П` is
  compiled
- **THEN** the column reads the chart's `Type` column

### Requirement: Narrow an expression to a metadata type
`ВЫРАЗИТЬ(<выражение> КАК <Вид>.<Объект>)` SHALL narrow a computed value:
a reference of that type keeps its value, a runtime-typed payload is
narrowed by its type prefix and answers `NULL` for another type, and a
value that is `NULL` whatever its type narrows to `NULL` of the named
type. Every other kind SHALL be refused, as the platform refuses it.

#### Scenario: Alternatives narrowed to their type
- **WHEN** `ВЫРАЗИТЬ(ВЫБОР … ТОГДА Т.Клиент ИНАЧЕ ЗНАЧЕНИЕ(…) КОНЕЦ КАК
  Справочник.Клиенты)` is compiled
- **THEN** the value is kept as a reference of that catalog

#### Scenario: Value that cannot hold the type
- **WHEN** a number is narrowed to a catalog
- **THEN** the compiler refuses it, as the platform does

### Requirement: A projection that reads no field
A projection that reads no field of a source is a constant of the row set:
it SHALL be accepted in a grouped statement without appearing among the
grouping keys, and beside an aggregate in a statement without
`СГРУППИРОВАТЬ ПО`.

#### Scenario: Label beside an aggregate
- **WHEN** `ВЫБРАТЬ "Все" КАК Метка, СУММА(Т.Цена) КАК Сумма ИЗ … КАК Т`
  is compiled
- **THEN** it compiles and answers one row, as on the platform

### Requirement: String concatenation
`+` over strings SHALL compile as concatenation on both providers. An
operand of another type beside a string SHALL be refused, as the platform
refuses it.

#### Scenario: Two strings
- **WHEN** `Т.Наименование + " ("` is compiled
- **THEN** the operands are concatenated as text

#### Scenario: A number beside a string
- **WHEN** a number is added to a string
- **THEN** the compiler refuses it

### Requirement: The point-in-time standard field
`МоментВремени`/`PointInTime` SHALL resolve to `Дата` and `Ссылка` on documents,
or `Период` and `Регистратор` on register records with a recorder. It SHALL emit
the date first as `<имя>_T` and the reference second as `<имя>`, expanding both
members wherever used as a whole. Sources lacking the pair SHALL report an unknown
field.

#### Scenario: Point in time of a document
- **WHEN** `ВЫБРАТЬ Д.МоментВремени КАК М ИЗ Документ.X КАК Д` is
  compiled
- **THEN** the date column and the reference column of the document are
  both projected, labelled `М_T` and `М`

#### Scenario: Point in time of a register record
- **WHEN** `ВЫБРАТЬ Р.МоментВремени ИЗ РегистрНакопления.X КАК Р` is
  compiled
- **THEN** the period column and the recorder of the record are both
  projected

#### Scenario: Ordering by a point in time
- **WHEN** `УПОРЯДОЧИТЬ ПО Д.МоментВремени` is compiled
- **THEN** the ordering lists the date term before the reference term

#### Scenario: A source without a point in time
- **WHEN** `ВЫБРАТЬ С.МоментВремени ИЗ Справочник.X КАК С` is compiled
- **THEN** the field is reported as unknown

### Requirement: An alias written without `КАК`
A projection SHALL accept an alias written without `КАК`, naming the
output column exactly as the `КАК` form names it, and one word only. A
word that opens the next clause SHALL never be read as such an alias,
neither in a projection nor after a source. After `КАК`, any other word
SHALL be accepted as the alias, a keyword included — `КАК Конец`,
`КАК Порядок` — as the platform accepts it. A wildcard projection SHALL
keep refusing an alias in either form.

#### Scenario: A projection alias without `КАК`
- **WHEN** `ВЫБРАТЬ Т.Поле Имя ИЗ Справочник.X КАК Т` is compiled
- **THEN** the column is named `Имя`

#### Scenario: A clause keyword is not an alias
- **WHEN** `ВЫБРАТЬ 1 КАК Ч ИЗ Справочник.X КАК Т ИТОГИ СУММА(Ч) ПО ОБЩИЕ`
  is compiled
- **THEN** `ИТОГИ` opens the totals clause instead of naming the source

#### Scenario: A keyword after `КАК`
- **WHEN** `ВЫБРАТЬ Т.Дата КАК Конец ИЗ Документ.X КАК Т` is compiled
- **THEN** the column is named `Конец`

#### Scenario: A clause keyword after `КАК`
- **WHEN** `ВЫБРАТЬ Т.Дата КАК ИЗ Документ.X КАК Т` is compiled
- **THEN** the missing alias is diagnosed

#### Scenario: A wildcard keeps refusing an alias
- **WHEN** `ВЫБРАТЬ * Имя ИЗ Справочник.X КАК Т` is compiled
- **THEN** the alias is refused

### Requirement: The order of the selection modifiers
`РАЗРЕШЕННЫЕ`, `РАЗЛИЧНЫЕ` and `ПЕРВЫЕ <n>` SHALL be accepted after
`ВЫБРАТЬ` in any order, each at most once, and SHALL compile to what the
canonical order compiles to. A repeated modifier SHALL be refused.

#### Scenario: Distinct before allowed
- **WHEN** `ВЫБРАТЬ РАЗЛИЧНЫЕ РАЗРЕШЕННЫЕ Т.Поле ИЗ Справочник.X КАК Т`
  is compiled
- **THEN** it compiles to what `РАЗРЕШЕННЫЕ РАЗЛИЧНЫЕ` compiles to

#### Scenario: Top before distinct
- **WHEN** `ВЫБРАТЬ ПЕРВЫЕ 1 РАЗЛИЧНЫЕ Т.Поле ИЗ Справочник.X КАК Т` is
  compiled
- **THEN** it compiles to what `РАЗЛИЧНЫЕ ПЕРВЫЕ 1` compiles to

#### Scenario: A repeated modifier
- **WHEN** `ВЫБРАТЬ РАЗЛИЧНЫЕ РАЗЛИЧНЫЕ Т.Поле ИЗ Справочник.X КАК Т` is
  compiled
- **THEN** the repetition is refused

### Requirement: The name of the movement-type standard field
The `RecordKind` standard field of an accumulation register SHALL also be
named `ВидДвижения` and `RecordType`, the spellings the platform accepts.

#### Scenario: Reading the movement type by its query name
- **WHEN** `ВЫБРАТЬ Р.ВидДвижения ИЗ РегистрНакопления.X КАК Р` is
  compiled
- **THEN** the `RecordKind` column is projected

### Requirement: A logical expression used as a value
A comparison, `И`/`ИЛИ`/`НЕ`, `ЕСТЬ NULL`, `ПОДОБНО`, `МЕЖДУ`, `ССЫЛКА`
and `В` SHALL be accepted wherever a value is expected, answering a
boolean and answering `NULL` when an operand is `NULL`. In a value
position the expression SHALL be rendered in the boolean value form of the
dialect, so that a dialect without boolean values still receives a value;
in a predicate position it SHALL stay a plain predicate.

#### Scenario: LIKE projected as a column
- **WHEN** `ВЫБРАТЬ Т.Наименование ПОДОБНО "%а%" КАК П ИЗ Справочник.X КАК Т`
  is compiled
- **THEN** the column is projected and its kind is boolean

#### Scenario: A comparison projected on SQL Server
- **WHEN** `ВЫБРАТЬ Т.Поле = 1 КАК П ИЗ Справочник.X КАК Т` is compiled
  for SQL Server
- **THEN** the projection is a value expression, not a bare predicate

#### Scenario: The same comparison in a filter
- **WHEN** `ГДЕ Т.Поле = 1` is compiled
- **THEN** the filter stays a plain predicate

### Requirement: A reference pair used as a value
An `RTRef`/`RRRef` pair such as a register recorder or document journal reference
SHALL be accepted wherever a value is expected as a runtime-typed `RTRef ‖ RRRef`
payload. An aggregate over the pair SHALL operate on the payload and keep its kind
without widening; one over a member keeps the member kind. `ТИПЗНАЧЕНИЯ` SHALL
return the reference tag and row table number.

#### Scenario: The type of a recorder
- **WHEN** `ВЫБРАТЬ ТИПЗНАЧЕНИЯ(Р.Регистратор) ИЗ РегистрНакопления.X КАК Р`
  is compiled
- **THEN** the column is the reference tag concatenated with the `RTRef`
  member

#### Scenario: An aggregate over a recorder
- **WHEN** `ВЫБРАТЬ МАКСИМУМ(Р.Регистратор) ИЗ РегистрНакопления.X КАК Р`
  is compiled
- **THEN** the aggregate is taken over the payload of the pair and the
  column kind is the runtime-typed reference

#### Scenario: The aggregate coalesced
- **WHEN** `ВЫБРАТЬ ЕСТЬNULL(МАКСИМУМ(Р.Регистратор), НЕОПРЕДЕЛЕНО) ИЗ РегистрНакопления.X КАК Р`
  is compiled
- **THEN** the `COALESCE` wraps the aggregate as it is

### Requirement: A reference path continuing past a composite hop
A reference path SHALL continue past a hop whose field may point at
several tables: every target SHALL be joined under a guard on the stored
type, the rest of the path SHALL be walked inside that target, and the
branches SHALL be selected by the same type. A target in which the rest of
the path does not resolve SHALL contribute no branch. A hop through a
field that is not a reference at all SHALL keep reporting that.

#### Scenario: Two hops past a composite field
- **WHEN** `ВЫБРАТЬ Д.Составное.Ссылка.Ссылка ИЗ Документ.X КАК Д` is
  compiled
- **THEN** each target of the composite is joined under its type guard and
  the next hop is joined from that target

#### Scenario: A target without the rest of the path
- **WHEN** one target of the composite does not define the next field
- **THEN** that target contributes no branch and the query still compiles

#### Scenario: A hop through a value that is not a reference
- **WHEN** the path continues through a string field
- **THEN** the query is refused, naming the field

### Requirement: A composite subquery of `В (…)`
`В (<подзапрос>)` SHALL compare the members of a single composite subquery value
side by side. A composite operand supplies its own members; a diagnostic names any
it cannot supply. String members compare as text on both sides. A subquery of
separate values retains its diagnostic. A dialect lacking row comparison SHALL
refuse the composite form with the reason.

#### Scenario: Scalar operand of composite membership
- **WHEN** a noncomposite value is compared with a composite subquery
- **THEN** the matching member carries the value, the discriminator its tag and
  other members their typed zeroes. While the value is `NULL` every member stays
  `NULL`.

#### Scenario: A composite value against a composite subquery
- **WHEN** `ГДЕ Т.Составное В (ВЫБРАТЬ Т2.Составное ИЗ Справочник.X КАК Т2)`
  is compiled
- **THEN** the outer side reads its own members rather than one of them

#### Scenario: A string against a composite subquery
- **WHEN** the outer value is a string and the subquery carries a string
  member
- **THEN** both sides compare that member as text

#### Scenario: A reference against a composite subquery
- **WHEN** the outer value is a reference
- **THEN** it is spread over the members the subquery projects

#### Scenario: A subquery of unrelated columns
- **WHEN** the subquery projects two columns that are not the members of
  one value
- **THEN** the query is refused as before

### Requirement: Union branches of different types
A union whose branches carry one value with different shapes SHALL project
that value as a composite: every branch writes the member of its own type,
the zero of every other member and the tag of its own type, and each member
stays `NULL` while the branch value is `NULL`. A branch that already
projects the members SHALL keep their layout and the other branches SHALL
follow it. Columns that are not the members of one value SHALL keep
reporting the mismatch.

#### Scenario: A fixed reference beside a composite one
- **WHEN** a branch projecting a reference of one table is unioned with a
  branch projecting a composite reference
- **THEN** both branches project the members of the composite value

#### Scenario: A string beside a date
- **WHEN** two branches project values of different scalar types
- **THEN** each branch writes its own member, the zero of the other and the
  tag of its own type

### Requirement: Ordering a distinct statement
A statement with `РАЗЛИЧНЫЕ` SHALL order by its projected columns,
addressing them by position, because such a statement keeps only the
values it projects. A projected reference field SHALL be addressed by
the column the projection renders for it, whatever physical members the
reference has. An ordering field the projection does not carry SHALL
be refused with a diagnostic naming the reason.

#### Scenario: Ordering by a projection alias
- **WHEN** `ВЫБРАТЬ РАЗЛИЧНЫЕ Т.Наименование КАК Имя ИЗ Справочник.X КАК Т
  УПОРЯДОЧИТЬ ПО Имя` is compiled
- **THEN** the ordering addresses the projected column by its position

#### Scenario: Ordering by a projected reference of several types
- **WHEN** `ВЫБРАТЬ РАЗЛИЧНЫЕ Р.Регистратор КАК Ссылка ИЗ РегистрНакопления.X КАК Р
  УПОРЯДОЧИТЬ ПО Р.Регистратор` is compiled
- **THEN** the ordering addresses the rendered reference column by its
  position

#### Scenario: Ordering by a field outside the projection
- **WHEN** a distinct statement orders by a field it does not project
- **THEN** the query is refused

### Requirement: Types the server can resolve
SQL SHALL type a known `NULL` wherever it determines an operator, function,
grouping key or recursive anchor. String `+` SHALL report String. Mixed
stored-string/text alternatives SHALL render as text throughout. Comparisons and
joins with another string type SHALL convert that value to the stored type and
leave the stored column untouched. A path continuing beyond a composite hop SHALL
join targets from the alias containing the composite field.

#### Scenario: A date function over a null value
- **WHEN** a date function receives a value known to be `NULL`
- **THEN** the argument states the date type

#### Scenario: Concatenation reports a string
- **WHEN** `Поле + "," + Поле2` is compiled over string fields
- **THEN** the expression reports the string kind

#### Scenario: A grouping key that is null
- **WHEN** a statement groups by a value known to be `NULL`
- **THEN** the key states a type, which SQL requires of a grouping key

#### Scenario: A join between a stored string and a derived one
- **WHEN** a stored string column is joined with a column a derived source
  projects as text
- **THEN** the derived side is brought to the stored type

### Requirement: Presenting an expression
`ПРЕДСТАВЛЕНИЕ` SHALL accept any expression. A value that is not a
reference SHALL be presented as itself. A value that is a reference SHALL
be carried as a deferred presentation column, the way a universal
reference field is, so that the application resolves it.

#### Scenario: Presenting a concatenation
- **WHEN** `ВЫБРАТЬ ПРЕДСТАВЛЕНИЕ(Т.Код + "!") ИЗ Справочник.X КАК Т` is
  compiled
- **THEN** the column carries the concatenated string

#### Scenario: Presenting a reference expression
- **WHEN** the argument is an expression whose value is a reference
- **THEN** the column carries the reference itself and is reported as a
  deferred presentation

### Requirement: A dereference across targets of different types
A dereference whose targets type the field differently SHALL answer one
composite value: every target writes the member of its own type, the zero
of every other member and the tag of its own type, and each member stays
`NULL` while that target's value is `NULL`. The members SHALL be selected
by the stored type, the way the targets themselves are. A value that has no
place in a composite SHALL keep the mismatch diagnostic.

#### Scenario: One target keeps a string where another keeps a reference
- **WHEN** `ВЫБРАТЬ Р.Регистратор.Поле ИЗ РегистрНакопления.X КАК Р` is
  compiled and the recorders type `Поле` differently
- **THEN** the result carries the members of a composite value, the
  discriminator among them

### Requirement: Exercise metadata-dependent paths in compiler fuzzing
The query compiler fuzz fixture SHALL contain enough deterministic metadata to
reach ordinary fields, reference dereferences, and tabular-section sources,
and its workspace SHALL remain buildable in continuous integration.

#### Scenario: Fuzz a metadata-dependent query
- **WHEN** arbitrary source selects a dereferenced field or a tabular section
- **THEN** the fuzz target reaches the corresponding compiler path against its
  fixed snapshot without requiring database I/O

### Requirement: Carry nested results of tabular sections
A compiled query MAY expose one nested result per projected tabular section. Each
SHALL supply its SELECT-only statement, columns, logical label and position, and
both column indices linking its owner key to the main result. A consumer SHALL be
able to plan from this data without parsing SQL. Each nested query SHALL filter by
the main statement’s owner keys and order by owner then line number.

#### Scenario: Owner key absent from the projection
- **WHEN** a nested result needs an owner key the main query does not already
  select
- **THEN** the main statement appends the key as a trailing service column and
  lists every service column so consumers can omit them from display

#### Scenario: Document with a projected section
- **WHEN** `ВЫБРАТЬ Д.Номер, Д.Товары ИЗ Документ.Продажа КАК Д` is
  compiled
- **THEN** the compiled query carries one nested result whose statement
  selects the section's owner reference, line number and attributes, and
  whose link names the owner-key column of each statement

#### Scenario: Named nested columns
- **WHEN** the section is written as `Д.Товары.(НомерСтроки, Товар)`
- **THEN** the nested statement selects exactly those columns plus the
  owner key, as the platform does

#### Scenario: Consumer without the generated SQL
- **WHEN** a consumer plans the query itself
- **THEN** the link tells it which columns join the two results without
  reading the SQL text

### Requirement: Restriction condition in the platform's full form
Restrictions SHALL accept optional `ТекущаяТаблица`, optional `КАК` alias, join
clauses, optional `ГДЕ` and the condition. Both `ТекущаяТаблица` and its alias
qualify restricted fields, including in nested condition queries; unqualified
fields still resolve against the restricted table. Joins SHALL name aliased
metadata tables with `ПО` conditions. Subqueries, parameter or temporary tables,
constants tables and criteria as joined sources SHALL produce `Restriction`
diagnostics.

#### Scenario: Correlated restriction joins
- **WHEN** a full-form restriction includes joins
- **THEN** the compiler emits one correlated predicate with joined tables under
  their aliases and separators, join conditions in `ON` and the restriction
  condition after them. At least one satisfying joined row admits the restricted
  row; outer joins contribute their unmatched row. The restricted table remains a
  plain derived table without join multiplication.

#### Scenario: Correlated key check
- **WHEN** the restriction is `ТекущаяТаблица ГДЕ ИСТИНА В (ВЫБРАТЬ ПЕРВЫЕ 1 ИСТИНА ИЗ Справочник.Y КАК К ГДЕ К.Объект = ТекущаяТаблица.Ссылка)`
- **THEN** the nested query compares with the restricted source's column

#### Scenario: Alias
- **WHEN** the restriction is `ТекущаяТаблица КАК Т ГДЕ Т.Организация = &Орг`
- **THEN** it compiles as `Организация = &Орг` would

#### Scenario: Join
- **WHEN** the restriction is
  `ТекущаяТаблица ЛЕВОЕ СОЕДИНЕНИЕ РегистрСведений.Y КАК К ПО ТекущаяТаблица.Ссылка = К.Объект ГДЕ К.Поле = &Значение`
- **THEN** the derived table of the restricted source carries a predicate
  reading the joined register under the alias `К`, correlated with the
  restricted row, and its rows are not multiplied

#### Scenario: A join reading something that is not a table
- **WHEN** a join clause names a temporary table or a nested query
- **THEN** compilation fails with a `Restriction` diagnostic

### Requirement: Select a restricted compilation mode at preparation
Prepare-time options SHALL select `Statement` (default), restricting statements
with `РАЗРЕШЕННЫЕ`, or `Restricted`, restricting every batch statement regardless
of text. The prepared query SHALL retain and apply the mode on every compilation.
Compile-time values SHALL NOT lower it. Selection SHALL leave source text intact,
without inserting a keyword.

#### Scenario: A query without the keyword is still protected
- **WHEN** a query that does not carry `РАЗРЕШЕННЫЕ` is prepared in
  `Restricted` mode and compiled with a condition for its source
- **THEN** the generated SQL reads the source through the restricted
  derived table

#### Scenario: Compilation cannot lower the mode
- **WHEN** a query prepared in `Restricted` mode is compiled with default
  compile options
- **THEN** compilation fails because the targets have no decision, rather
  than producing an unrestricted read

#### Scenario: The default mode is unchanged
- **WHEN** a query is prepared without naming a mode
- **THEN** it compiles exactly as it did before, with only
  `РАЗРЕШЕННЫЕ` statements restricted

### Requirement: Demand an explicit access decision for every target
In `Restricted` mode each requested target SHALL receive exactly one decision:
allowed, conditionally allowed or denied. Missing decisions SHALL produce
`Restriction` naming the object and applicable section; duplicates also produce
`Restriction`. Denial SHALL render a restricted derived table admitting no rows.
Failure to resolve, compile or apply a decision SHALL NOT allow an unfiltered
read.

#### Scenario: Missing decision
- **WHEN** a batch prepared in `Restricted` mode is compiled with
  decisions for all but one target
- **THEN** compilation fails with a `Restriction` diagnostic naming the
  object of the undecided target

#### Scenario: Explicitly allowed without a filter
- **WHEN** a target is answered with the unrestricted decision
- **THEN** the source compiles without a restricted wrapper and the SQL
  matches the unrestricted compilation of the same source

#### Scenario: Denied target
- **WHEN** a target is answered with the denied decision
- **THEN** the source reads through the restricted derived table whose
  predicate is false, so the statement can return no row of that table

#### Scenario: A broken condition does not widen access
- **WHEN** a supplied condition fails to lex, parse, resolve or generate
- **THEN** compilation fails with a `Restriction` diagnostic and no SQL is
  produced

### Requirement: Cover the implicit reads of a restricted compilation
`Restricted` requests SHALL include explicit FROM, join, nested, union and
virtual-table sources, plus dereference targets, all candidate composite-hop
targets and reference-presentation targets. Each target SHALL appear once across
aliases, with its decision applied at every read. A joined target SHALL use its
restricted derived table so excluded rows contribute no attribute value.

#### Scenario: Dereference of a restricted catalog
- **WHEN** a statement in `Restricted` mode projects
  `Т.Контрагент.Наименование` and the counterparty target is answered with
  a condition
- **THEN** the request lists the counterparty catalog and the generated
  `LEFT JOIN` reads it through the restricted derived table

#### Scenario: Composite reference hop
- **WHEN** the dereferenced field is a composite reference and two of its
  candidate types are read
- **THEN** each candidate type appears in the request and each of its
  joins reads through the restricted derived table

#### Scenario: One target under several aliases
- **WHEN** the same catalog is read as `ИЗ`, as a join, and as a
  dereference target within one statement
- **THEN** the request lists it once and every one of the three reads is
  filtered

### Requirement: Refuse a construct whose restricted read is not implemented
`Restricted` compilation SHALL reject unfilterable base reads before SQL
generation with `UnsupportedFeature` at the construct. These include `В ИЕРАРХИИ`
and `ИТОГИ … ПО … ИЕРАРХИЯ`, filter criteria, the constants source, nested
tabular-section projections and temporary tables defined outside `Restricted`
mode. Deferred reference presentations SHALL remain allowed through independently
filtered lookups.

#### Scenario: Nested section under restrictions
- **WHEN** a restricted query projects a nested tabular section
- **THEN** compilation refuses the projection because its rows would come from a
  second caller-executed query outside this filter

#### Scenario: Hierarchy descent
- **WHEN** a statement in `Restricted` mode uses `В ИЕРАРХИИ`
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic at
  the construct

#### Scenario: Temporary table of the same batch
- **WHEN** a restricted batch places rows into a temporary table and a
  later statement of the same batch reads it
- **THEN** both statements compile, the defining statement filtered

#### Scenario: Temporary table of an unrestricted batch
- **WHEN** a restricted batch reads a temporary table that an earlier
  unrestricted batch defined
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic at
  the source

#### Scenario: A read the caller resolves separately
- **WHEN** a statement in `Restricted` mode projects a nested tabular
  section
- **THEN** compilation fails with an `UnsupportedFeature` diagnostic
  naming the construct

#### Scenario: A universal reference presentation
- **WHEN** a statement in `Restricted` mode presents a reference whose
  targets the compiler defers
- **THEN** the statement compiles and reports the deferred presentation,
  for the application to resolve with a filtered lookup

#### Scenario: Document journal
- **WHEN** a statement in `Restricted` mode reads a document journal
- **THEN** the journal is a target of the request and a decision for it
  filters the read

### Requirement: Keep restriction conditions on the host side of the trust boundary
A restriction condition SHALL be treated as input from the embedding
application, never from the person running the query. The tables a
condition reads through its own nested queries SHALL NOT be filtered
recursively, in `Restricted` mode as in `Statement` mode, and a condition
SHALL see session parameters only. Query text and query parameter values
SHALL NOT reach the compilation path of a condition.

#### Scenario: A condition's own reads stay unfiltered
- **WHEN** a condition of a restricted target reads an access-key register
  through `В (ВЫБРАТЬ …)`
- **THEN** that register is read without a restriction of its own, and is
  not added to the restriction request

#### Scenario: Query parameters stay out of a condition
- **WHEN** a query parameter and a session parameter share a name and the
  condition references it
- **THEN** the condition resolves the session value

### Requirement: Tell which attribute a result column comes from
Every main or nested tabular-section result column projected from metadata SHALL
report its resolved object, applicable section name, field identity and whether it
is one member of a multi-column field. Non-field expressions SHALL have no origin.
Origin SHALL come from the resolved field and survive aliases, provider-limit
truncation and uniqueness suffixes, even if other fields have the same name.

#### Scenario: A field projected under an alias
- **WHEN** a statement projects `Т.ИНН КАК Х`
- **THEN** the column is labelled `Х` and its origin names the catalog and
  the `ИНН` field

#### Scenario: Every field of a source
- **WHEN** a statement projects every field of a source
- **THEN** each column carries the origin of the field it came from

#### Scenario: A tabular section
- **WHEN** a statement projects a field of a tabular section, whether as a
  source or as a nested result
- **THEN** the origin names the owning object, the section, and the field

#### Scenario: A member of a composite field
- **WHEN** a composite field spreads over several result columns
- **THEN** each of them carries the same field origin and is marked as one
  member of several

#### Scenario: Not a field
- **WHEN** a column is an expression, an aggregate, or a literal
- **THEN** it carries no origin

#### Scenario: A truncated or suffixed label
- **WHEN** two columns of one statement would take the same label, or a
  label exceeds the provider's identifier limit
- **THEN** the labels differ or are cut, and both origins still name the
  fields the columns came from

#### Scenario: A dereferenced field
- **WHEN** a statement projects `Т.Контрагент.ИНН`
- **THEN** the origin names the counterparty catalog and its `ИНН` field,
  not the document and its `Контрагент` field

### Requirement: Report where a query reads each field
Preparation SHALL report each batch field read with its owning object, applicable
tabular section and roles: at least projection, `ГДЕ`, join condition, `ИМЕЮЩИЕ`,
grouping, ordering, aggregate argument and computed expression. Each field/role
pair SHALL appear once in stable order. A dereference belongs to the path’s final
object. The prepared query SHALL expose this report without changing generated
SQL.

#### Scenario: A field only in a predicate
- **WHEN** a statement projects one field and filters on another
- **THEN** the second is reported as read by the `ГДЕ` predicate and not
  as a projection

#### Scenario: A field in two roles
- **WHEN** a statement projects a field and also filters on it
- **THEN** the report carries it in both roles

#### Scenario: An aggregate and an expression
- **WHEN** one field is the argument of an aggregate and another is part
  of a computed expression
- **THEN** the two are reported in different roles

#### Scenario: A dereferenced field
- **WHEN** a statement reads `Т.Контрагент.ИНН`
- **THEN** the report names the counterparty catalog and its `ИНН`, not
  the document and its `Контрагент`

#### Scenario: A tabular section
- **WHEN** a statement reads a field of a tabular section
- **THEN** the report names the owning object, the section, and the field

#### Scenario: The SQL is unchanged
- **WHEN** a query is prepared and compiled
- **THEN** the statement is what it was before the report existed

### Requirement: Filter the deferred presentation lookup
Deferred presentation batches SHALL accept decisions and session parameters,
render the target as a filtered source and inherit the prepared query’s
restriction mode. In `RestrictionMode::Restricted` a missing decision SHALL
produce `Restriction` naming the object. Denial SHALL admit no rows, leaving
excluded references without a presentation or error. The entry point without
decisions SHALL retain its signature and document its unfiltered read.

#### Scenario: A filtered lookup
- **WHEN** a lookup is compiled with a condition for its target
- **THEN** it reads the target through the restricted derived table and
  answers presentations only for the rows the condition admits

#### Scenario: A reference the decision excludes
- **WHEN** the target is denied and a lookup is asked for a reference of
  it
- **THEN** the statement returns no row for that reference, so the
  application presents nothing for it

#### Scenario: No decision in the restricted mode
- **WHEN** a lookup is compiled in `Restricted` with no decision for its
  target
- **THEN** compilation fails with a `Restriction` diagnostic naming the
  object

#### Scenario: The unrestricted entry point
- **WHEN** an application calls the lookup that takes no decisions
- **THEN** it compiles the statement it compiled before, unfiltered

### Requirement: Compile using current global separation conditions
Host boolean conditions keyed by constant GUID SHALL be separate from named
session parameters. A missing applicable condition SHALL report its GUID
structurally without naming a missing parameter. False SHALL select the empty
String, Number or Date area without use/value parameters. Unsupported conditional
empty types or named separator settings SHALL fail explicitly. True or absent
global conditions retain existing mode semantics and rights/RLS.

#### Scenario: Missing applicable condition
- **WHEN** a bound compilation reads a table with a conditional separator and no supplied condition
- **THEN** it reports the constant GUID structurally

#### Scenario: False condition
- **WHEN** a supplied condition is false for an Independent or Shared String/Number separator
- **THEN** the predicate selects the empty string or zero and ignores missing use/value parameters

#### Scenario: Condition changes
- **WHEN** the host changes a supplied condition before another compilation
- **THEN** the next compilation uses the new condition

#### Scenario: Preparation and unrelated tables
- **WHEN** the compiler prepares a query or reads a table without the separator
- **THEN** it does not require that condition value

#### Scenario: Unsupported named settings
- **WHEN** an applicable named separator has an unrecognized settings shape
- **THEN** bound compilation refuses the read instead of treating its condition as nil

#### Scenario: False date condition
- **WHEN** a conditional Date separator has a false condition
- **THEN** the predicate selects the empty date 0001-01-01 with the backend year offset applied

### Requirement: Compile measured PostgreSQL scalar string equality
PostgreSQL scalar string equality SHALL preserve case and ignore trailing ASCII spaces. Comparing a string with a Number, Boolean or DateTime SHALL not convert the incompatible operand to a string or fail with a provider cast error. Field authorization and row restrictions SHALL remain enforced.

#### Scenario: Measured catalog string values
- **WHEN** AbC is compared with AbC, abc, or AbC followed by a space
- **THEN** the equality results are true, false, and true respectively

#### Scenario: Incompatible scalar equality
- **WHEN** a non-null string is compared with a Number, Boolean or DateTime
- **THEN** equality is false without an implicit cast

#### Scenario: SQL null
- **WHEN** either operand is SQL NULL
- **THEN** the comparison retains SQL NULL propagation

#### Scenario: Contextual CASE boundary
- **WHEN** a CASE operand requires existing contextual type selection
- **THEN** that existing compilation path remains unchanged

#### Scenario: Provider boundary
- **WHEN** the target is SQL Server or the operator is not equality
- **THEN** this bounded correction does not change that compilation path

### Requirement: List the parameters of a prepared query
`Prepared::parameter_names` SHALL return the distinct names of the `&Имя`
parameters the query text references, in the order of their first
occurrence, compared case-insensitively and spelled as at their first
occurrence. Names inside string literals and comments SHALL NOT be listed.
Session parameters a restriction expands into the query SHALL NOT be
listed. The list SHALL be computed without I/O and SHALL be the same for
both backends.

#### Scenario: Order of first occurrence
- **WHEN** `ВЫБРАТЬ 1 ГДЕ &Б > 0 И &а > 0 И &б < 5` is prepared
- **THEN** the names are `Б`, `а`

#### Scenario: Parameter-like text in a literal
- **WHEN** a query compares a field with the string `"&Имя"` and references
  no parameter
- **THEN** the list is empty

#### Scenario: Temporary-table batch
- **WHEN** a batch references `&Дата` in its first statement and `&Склад`
  in its second
- **THEN** the names are `Дата`, `Склад`

### Requirement: Typed balance temporal parameters
The compiler SHALL accept a date or point-in-time boundary as the period argument of an accumulation Balance table. A point SHALL preserve its date, optional metadata object identity and physical RRRef separately. Boundary inclusion SHALL be explicit; constructing a boundary without a kind SHALL select Including. Raw dates and raw points SHALL remain exclusive cuts. Other positions SHALL explicitly diagnose unsupported temporal values rather than dropping a reference or inclusion.

#### Scenario: Multiple recorders at one second
- **WHEN** three recorders of two acquired document kinds share a date with movements 1, 10 and 100 in measured order
- **THEN** their exclusive point balances SHALL be 0, 1 and 11, and inclusive balances SHALL be 1, 11 and 111

#### Scenario: Empty references in a balance period
- **WHEN** a boundary point has no reference or a typed empty reference
- **THEN** Including SHALL include all movements at its second and Excluding SHALL exclude all of them
- **AND** the public model SHALL preserve the distinction between absent and typed-empty references

#### Scenario: Metadata and policy are not bypassed
- **WHEN** a temporal Balance parameter is compiled
- **THEN** acquired storage type numbers, existing date storage offsets, access decisions, restrictions and separation SHALL remain in force
- **AND** missing or unsupported reference metadata SHALL cause an explicit diagnostic

#### Scenario: Unsupported scalar position
- **WHEN** a temporal boundary is supplied as an ordinary scalar projection or an unimplemented virtual-table argument
- **THEN** compilation SHALL return an explicit diagnostic

### Requirement: Point-in-time logical result recipe
A projected standard PointInTime field SHALL identify its date and typed-reference cells through the existing logical result projection API, retaining the existing physical labels and column types. Consumers SHALL NOT need to infer the grouping from label spelling.

#### Scenario: Document point result
- **WHEN** a document PointInTime field is selected under an alias
- **THEN** one logical result position SHALL identify both physical members and the reference metadata type

### Requirement: Compile a scoped common-settings load
The SDK SHALL compile a read-only PostgreSQL common-settings load for exact user,
object and settings keys and complete explicit string or numeric separator states.
Physical separator/flag pairs SHALL come from live columns and DBNames GUID
mappings. Missing, duplicate, extra, unsupported or ambiguous scope SHALL fail
before execution. Use the existing dialect renderer for every literal and
identifier. Return at most two payload rows so the host can reject ambiguity.

#### Scenario: Common-settings separator state and backend
- **WHEN** the load is compiled
- **THEN** inactive separators match false and their typed empty value; active
  separators match true and their exact typed value. Other backends fail
  explicitly until supported.

#### Scenario: Complete active scope
- **WHEN** every observed separator has one explicit active string state
- **THEN** SQL constrains all key, value and use columns and returns at most two payloads

#### Scenario: Inactive scope
- **WHEN** a separator is explicitly inactive
- **THEN** SQL matches its false use flag and measured empty stored value

#### Scenario: Unknown scope
- **WHEN** a separator state or its physical GUID mapping is missing or ambiguous
- **THEN** compilation fails rather than omitting a predicate

#### Scenario: Literal and backend handling
- **WHEN** a key contains quotes
- **THEN** it is rendered through the existing PostgreSQL literal renderer
- **WHEN** the backend is unsupported
- **THEN** compilation fails explicitly

#### Scenario: Active empty separator value
- **WHEN** a resolved active state contains an empty string
- **THEN** SQL retains a true use flag and the empty value predicate
- **AND** it remains distinct from an inactive state with a false use flag

### Requirement: Canonical globally disabled settings scope
A resolved false global condition SHALL compile to use=true and the typed empty value, independently of any supplied use/value parameters. The scope API SHALL distinguish that state from an inactive separator, which uses false. Unsupported value types SHALL fail before execution.

#### Scenario: Numeric condition is false
- **WHEN** a numeric separator has a resolved false global condition
- **THEN** SQL uses a true flag and numeric zero

#### Scenario: String condition is false
- **WHEN** a string separator has a resolved false global condition
- **THEN** SQL uses a true flag and empty string

#### Scenario: Active numeric value
- **WHEN** the resolved active state contains a number
- **THEN** its SQL literal uses the existing exact decimal renderer
- **AND** a string value supplied for the numeric column is rejected

### Requirement: Compile typed UUID parameters and scalar attributes
On PostgreSQL the compiler SHALL accept a typed UUID parameter and preserve its UUID result kind. An acquired scalar attribute SHALL be classified as UUID only when its single unambiguous declaration is the measured UUID type and its physical representation is one binary column. Missing, ambiguous and compound declarations SHALL NOT cause arbitrary binary values to be reclassified. Raw binary parameters SHALL retain their existing behavior.

#### Scenario: Native equality and result type
- **WHEN** a UUID parameter equals the UUID stored in a declared scalar UUID attribute
- **THEN** the query matches that row and exposes a UUID result, while a different UUID does not match

#### Scenario: Derived UUID values
- **WHEN** a UUID parameter or attribute is projected through a subquery or UNION ALL
- **THEN** its canonical UUID identity and output kind are preserved without applying the storage conversion twice

#### Scenario: Binary and unknown declaration
- **WHEN** a binary field lacks an unambiguous scalar UUID declaration
- **THEN** the field and raw byte parameters retain their binary kind

#### Scenario: Unmeasured provider
- **WHEN** SQL Server compilation reads a newly recognized UUID attribute or binds a typed UUID parameter
- **THEN** it reports an explicit unsupported-feature diagnostic before execution without changing existing UUID(reference) support

### Requirement: Compile measured ordinary balance row authorization
An explicitly enabled Restricted compilation SHALL provide a single-statement execution contract for the measured ordinary PostgreSQL accumulation Balance SELECT forms. It SHALL distinguish forbidden selected balances from an empty permitted result without application SQL parsing. It SHALL preserve selected-principal decisions, separation and current parameter bindings. Unsupported ordinary forms SHALL fail explicitly.

#### Scenario: Permitted balance
- **WHEN** the measured ordinary Balance read selects a balance admitted by its dimension restriction
- **THEN** executing the compiled statement returns its permitted data with no forbidden marker

#### Scenario: Forbidden balance
- **WHEN** the same read selects a balance outside the restriction
- **THEN** the compiled statement returns a structured forbidden marker even if there are no permitted data rows
- **AND** the host must fail before exposing any result

#### Scenario: ALLOWED
- **WHEN** the statement carries ALLOWED
- **THEN** existing filtering remains and excluded balances produce no data

#### Scenario: Explicit manager dimension filter
- **WHEN** the Balance source has the measured equality filter selecting category a or b
- **THEN** the same filter constrains both data and forbidden detection

#### Scenario: Unsupported shape
- **WHEN** the enabled ordinary restricted read uses an unverified join, aggregate, batch, backend or predicate form
- **THEN** compilation fails explicitly without returning executable SQL

### Requirement: Inspect authorization before logical materialization
The compiler SHALL identify the appended forbidden-row service column structurally. Consumers SHALL inspect every row before logical materialization or publication, refuse any true marker, and refuse missing or malformed markers. Both authorization detection and permitted data SHALL execute in a single database statement.

#### Scenario: One snapshot
- **WHEN** a host executes the returned statement in its existing READ ONLY READ COMMITTED transaction
- **THEN** data and authorization detection observe the same statement snapshot

#### Scenario: Witness payload
- **WHEN** a returned row carries the forbidden marker
- **THEN** the host raises an access error without decoding its NULL payload as logical values

### Requirement: Describe logical selected occurrences
Compiled queries SHALL expose an optional complete ordered description of logical selected values for supported projection shapes. Every descriptor SHALL retain the full original logical name and identify final zero-based physical column indices. Repeated selections SHALL retain independent occurrences, without grouping by origin or emitted label. Physical SQL and existing output metadata SHALL remain unchanged.

#### Scenario: Scalar selection
- **WHEN** a supported scalar value is selected
- **THEN** its descriptor identifies exactly its physical output column

#### Scenario: Composite Boolean or String
- **WHEN** one Boolean-or-String value is selected
- **THEN** one descriptor identifies its discriminator and the Boolean and String payload columns with explicit type tags

#### Scenario: Repeated and long aliases
- **WHEN** one field is selected twice with distinct aliases exceeding physical label limits
- **THEN** two ordered descriptors preserve both full aliases and their independent physical indices

### Requirement: Preserve projection through expression and union generation
Available descriptions SHALL retain logical occurrence identity captured before expression members are flattened and SHALL describe the final normalized output of already supported CASE, UNION and derived-source projections. No descriptor SHALL be inferred by parsing emitted SQL, grouping origins, or reconstructing aliases from truncated labels.

#### Scenario: Composite CASE
- **WHEN** a supported CASE has Boolean and String alternatives
- **THEN** its emitted members describe one logical occurrence

#### Scenario: UNION normalization
- **WHEN** supported UNION branches require spreading or widening their values
- **THEN** descriptors use first-branch logical names and final normalized output indices and roles

### Requirement: Refuse incomplete logical recipes
A query whose complete exact mapping is unavailable SHALL expose no logical recipe rather than a partial or guessed description. Unknown or ambiguous tag-to-payload mappings and unimplemented derived, nested, totals or deferred transformations SHALL remain unavailable without changing accepted SQL or existing physical APIs. Service columns SHALL NOT become logical selected values. Cell decoding and runtime values SHALL remain outside the core library.

#### Scenario: Ambiguous discriminator tags
- **WHEN** different emitted payload members share a tag that cannot distinguish their active member
- **THEN** no logical recipe is exposed

#### Scenario: Unimplemented transformed result
- **WHEN** a nested, totals or deferred result cannot yet retain an exact complete recipe
- **THEN** the recipe is unavailable while existing result metadata remains unchanged

### Requirement: Apply scalar equality independently of source and operand shape
The measured PostgreSQL scalar string equality semantics SHALL apply with and
without FROM and with binary expressions as operands. String equality SHALL
ignore trailing ASCII spaces and preserve case; incompatible Number, Boolean
or DateTime operands SHALL produce false with SQL NULL propagation. Existing
contextual CASE selection, non-equality operators and MSSQL behavior SHALL
remain unchanged. Both operands SHALL still undergo authorization and validation.

#### Scenario: Source-free scalar comparison
- **WHEN** a SELECT without FROM compares strings or a string with an incompatible scalar
- **THEN** it uses the same measured equality semantics as a sourced SELECT

#### Scenario: Arithmetic or concatenation operand
- **WHEN** either side of equality is a supported arithmetic or concatenation expression
- **THEN** equality is selected using the complete direct operands and their kinds

### Requirement: Refuse source-free recipes after Undefined information loss
A source-free query SHALL expose no logical projection when a selected typed
scalar expression loses a possible Undefined alternative in SQL. Standalone
Undefined and supported ordinary scalar or SQL NULL projections SHALL retain
their exact recipes. This repair SHALL NOT change their physical SQL.

#### Scenario: Mixed Undefined CASE
- **WHEN** a source-free CASE combines Undefined and a string through SQL NULL
- **THEN** no complete logical recipe is advertised

#### Scenario: Exactly represented scalar
- **WHEN** source-free selections contain ordinary scalars, SQL NULL or standalone Undefined
- **THEN** their complete logical projection remains available

### Requirement: Request explicitly bound enabled Shared values structurally
For IndependentAndShared with explicitly configured use and value parameters, bound compilation SHALL report the existing structural missing-session-parameter diagnostic naming the value parameter when the supplied use is Boolean true and that value is absent from compilation options. Supplying the value SHALL compile its existing typed predicate. This diagnostic protocol SHALL NOT assert that the real host Session value is uninitialized.

#### Scenario: Enabled bound value absent from compiler options
- **WHEN** a read table has Shared with both bindings, true condition or no condition, use=true, and its value absent from compilation options
- **THEN** compilation names that value as a missing session parameter and does not produce an empty-area SQL result

#### Scenario: Host supplies an existing value
- **WHEN** the host retries with its existing String or Number value
- **THEN** compilation uses that value in the separator predicate

### Requirement: Preserve unbound Shared defaults and inactive controls
Shared without a use binding SHALL retain its typed empty-value default. Shared with a use binding but no value binding SHALL retain the common-attribute-name fallback and its existing empty default. A false global condition SHALL select its measured empty area without requesting use/value. Shared use=false SHALL disable its predicate without requesting its value. Preparation and unrelated tables SHALL NOT request separator values. Independent handling SHALL remain unchanged.

#### Scenario: Unbound defaults
- **WHEN** Shared has no use binding, or use=true has no explicit value binding and its fallback name is absent
- **THEN** compilation retains the typed empty default

#### Scenario: Inactive controls
- **WHEN** the global condition is false or Shared use=false
- **THEN** no value diagnostic is requested and the existing empty-area or disabled-predicate behavior is preserved

### Requirement: Compile an independently scoped system-settings load
A read-only PostgreSQL SystemSettings load SHALL use exact user, object and
settings keys and explicit complete string or numeric separator states. It SHALL
validate the acquired table, required columns and scalar types and derive every
separator mapping from DBNames. Missing, duplicate, extra, unsupported or
ambiguous scope SHALL fail before execution. At most two payloads SHALL be
returned. Authorization and user selection remain caller responsibilities.

#### Scenario: System-settings scope semantics
- **WHEN** the caller supplies an inactive state or a globally disabled condition
- **THEN** inactive uses false and a typed empty value; globally disabled uses
  true and a typed empty value. Unsupported backends fail explicitly and
  CommonSettings compilation is unchanged.

#### Scenario: Independent system storage
- **WHEN** system and common tables contain identical keys with different payloads
- **THEN** system load targets only the acquired system table and its complete scope

#### Scenario: Missing or unsupported schema
- **WHEN** a required system table, column, scalar type or scope mapping is missing or unsupported
- **THEN** compilation fails without borrowing CommonSettings schema

#### Scenario: Numeric inactive and disabled condition
- **WHEN** a numeric separator is inactive or globally disabled
- **THEN** the corresponding SQL uses false/zero or true/zero respectively
- **AND** the namespaces remain distinct

#### Scenario: Quoted keys and unsupported backend
- **WHEN** a key contains quotes
- **THEN** the existing literal renderer escapes it
- **WHEN** the backend is not supported
- **THEN** compilation fails explicitly

### Requirement: Name the standard reference in Russian projections
Queryable metadata and wildcard projections SHALL name the standard object
and tabular-section owner reference `Ссылка`, retaining `ID` as a query
alias and canonical storage identity. Custom fields named ID and explicit
result aliases SHALL retain their names. Standard-field rights identities
and physical SQL references SHALL remain unchanged.

#### Scenario: Wildcard reference
- **WHEN** a query or catalog enumerates fields of an object or section
- **THEN** the standard reference is named Ссылка and retains StandardFieldId::Id

#### Scenario: Explicit result alias
- **WHEN** a user selects Ссылка AS ID
- **THEN** the resulting column is named ID

### Requirement: Compile enumeration value presentations
The compiler SHALL accept a structured enumeration presentation mapping of
reference identities to text for an enumeration target. It SHALL generate
PostgreSQL and MSSQL expressions that compare physical 1C reference bytes,
quote presentation text safely and return text. Mapping entries SHALL be
bounded, unique and validated for their enumeration owner.

#### Scenario: Present a typed enumeration reference
- **WHEN** `ПРЕДСТАВЛЕНИЕ` or `ПРЕДСТАВЛЕНИЕССЫЛКИ` presents an enumeration
  reference with a valid plan
- **THEN** generated SQL returns the text mapped to the reference identity

#### Scenario: Deferred lookup
- **WHEN** a deferred reference resolves to an enumeration
- **THEN** its presentation lookup uses the same mapping and preserves the
  lookup's existing authorization and data separation checks

#### Scenario: Source-free enumeration constant
- **WHEN** a source-free SELECT presents `ЗНАЧЕНИЕ` of an enumeration
- **THEN** compilation returns a deferred reference payload whose lookup
  applies the enumeration presentation and its access decision

#### Scenario: Unknown identity or empty reference
- **WHEN** a reference is empty, null or absent from the enumeration mapping
- **THEN** its presentation is empty text

#### Scenario: Invalid mapping
- **WHEN** a mapping contains duplicate, foreign or excessive identities or
  targets an object that is not an enumeration
- **THEN** compilation reports a presentation-plan diagnostic

### Requirement: Expose resolved stages and storage mappings for query analysis

The compiler SHALL expose deterministic analysis inputs identifying SDBL
stages, their inputs, source occurrences, resolved metadata fields, predicate
branches and the storage references generated for each occurrence.

#### Scenario: Self-join of a 1C object
- **WHEN** a query uses the same object under two aliases
- **THEN** the analysis input distinguishes both occurrences and associates
  their predicates and generated storage references with the respective alias

#### Scenario: Virtual table with multiple storage sources
- **WHEN** compilation expands a virtual table into multiple storage reads
- **THEN** the logical stage retains its 1C name and parameters and identifies
  the storage reads it generated

#### Scenario: Final placement returns the count of stored rows
- **WHEN** a batch ends in a placement that returns a scalar count
- **THEN** the compiler exposes that aggregate above the placed rows, including
  when the placed relation is empty, and retains the relation as the input
  to later reads for intermediate placements

#### Scenario: Explicit NULL in a PostgreSQL comparison
- **WHEN** a PostgreSQL ordinary comparison pairs a resolved single-column
  field with a literal NULL or a parameter explicitly bound to NULL
- **THEN** the analysis input distinguishes a known SQL NULL from missing
  value statistics and preserves the operand label without changing SQL

#### Scenario: Bound truth tests
- **WHEN** a predicate tests a bound Boolean parameter or its negation,
  or a PostgreSQL parameter explicitly bound to SQL NULL
- **THEN** preserve the operand label and three-valued result in the
  analysis graph. Keep missing bindings subject to compilation diagnostics.
  Generated SQL stays unchanged.

#### Scenario: Outer lookup against a runtime-typed reference
- **WHEN** a direct join equality compares a compound reference with a
  fixed reference on another source
- **THEN** preserve both logical fields and the identifier and reference
  type columns used by the renderer, independent of operand order.
  Do not assume a comparison of the additional value tag or change SQL.

### Requirement: Preserve limited owner selection in projected tabular sections

A nested section statement SHALL retain the owner query's row limit and
the ordering that determines which owners pass the limit. The outer
section statement SHALL still order by owner and line number.

#### Scenario: Ordered first owner
- **WHEN** a projected section belongs to an ordered TOP 1 selection
- **THEN** the embedded owner query includes the same ordering and
  PostgreSQL LIMIT 1 or SQL Server TOP (1) as the main query.

#### Scenario: Unrestricted ordering
- **WHEN** an ordered owner query has no row limit
- **THEN** omit that ordering within the derived owner table and preserve
  it in the main query.
