## ADDED Requirements

### Requirement: Read the type encoded in an internal navigation link

The gateway SHALL expose `onec_ref_type(link)` as a scalar text service call. For a syntactically valid internal object link it SHALL return the percent-decoded `Kind.Name` as spelled in the link, independently of metadata or row existence. SQL NULL SHALL yield SQL NULL. Malformed links SHALL yield `22023`. The function itself SHALL perform no database reads.

#### Scenario: Inspect the result of a reference attribute
- **WHEN** an authorized attribute read returns `e1cib/data/Справочник.ДополнительныеОтчетыИОбработки?ref=93fe02d78b8d8e9911f1eb613e006f9e`
- **THEN** wrapping the read in `onec_ref_type` returns `Справочник.ДополнительныеОтчетыИОбработки` without opening the target row

#### Scenario: Distinguish link syntax from row existence
- **WHEN** a valid link for an absent row contains a percent-encoded Cyrillic object name
- **THEN** the function returns its decoded type
- **WHEN** the input is an empty string, an external URL, or has a malformed reference
- **THEN** the function returns `22023`

### Requirement: Select a text service expression with simple CASE

In inspection argument positions the gateway SHALL accept `CASE selector WHEN value THEN result [WHEN value THEN result ...] [ELSE fallback] END` with scalar text operands. It SHALL evaluate the selector once and compare non-NULL text values for exact equality in order. It SHALL evaluate only the first matching result, or the fallback on no match. An omitted fallback yields SQL NULL.

#### Scenario: Inspect an external variant
- **WHEN** the selector reads the external report reference type and its matching result opens `Макеты.ОсновнаяСхемаКомпоновкиДанных`
- **THEN** `onec_dcs_queries` returns the named template's query datasets and the configuration branch performs no attribute or metadata reads

#### Scenario: Inspect a configuration variant
- **WHEN** the selector reads the metadata identifier reference type and its branch resolves the report's assigned main schema through `Отчет.ПолноеИмя`
- **THEN** the client receives that schema's queries, including for a custom template name, without a registered report or ERF storage read

#### Scenario: Null selector and unmatched values
- **WHEN** the selector is SQL NULL or no value matches
- **THEN** the result is the evaluated fallback, or SQL NULL when omitted
- **AND** passing a NULL result into `onec_dcs_queries` returns zero rows

#### Scenario: Preserve the execution boundary
- **WHEN** a later match expression or an unselected result would raise a service error if evaluated
- **THEN** it performs no lookup and raises no execution error after an earlier match
- **WHEN** the selector or selected result encounters a denied read
- **THEN** the statement returns `42501` and does not try another branch

#### Scenario: Prepare once and execute for different reference types
- **WHEN** an Extended Query client prepares conditional inspection with positional parameters, including parameters used only in one arm
- **THEN** the gateway checks syntax and scalar types in every arm, describes all text parameters and the outer result columns, and performs no data reads during preparation
- **WHEN** the client binds and executes it for each reference type
- **THEN** it receives the same rows as the corresponding literal Simple Query, with the existing portal row limits

#### Scenario: Reuse the selected variant reference during one execution
- **WHEN** an authorized attribute read returns a reference and the selected branch reads the same link and field again, including as a path prefix
- **THEN** it uses the previously read reference even if the variant was edited concurrently
- **AND** each new statement execution reads the current reference and checks access again

#### Scenario: Evaluate a nullable discovery filter
- **WHEN** a literal, text parameter, or CASE evaluates to SQL NULL in the optional filter of `onec_find_metadata` or `onec_find_external`
- **THEN** discovery returns the same paths as an omitted filter

#### Scenario: Reject invalid wire text during Bind
- **WHEN** a bound inspection text parameter contains a zero byte, including in a CASE comparison or an unselected arm
- **THEN** Bind returns `22021` before any data read

## MODIFIED Requirements

### Requirement: Read external report source by logical path

`SELECT onec_show_external(link, path)` SHALL return one `text` value for a full logical path or a report-relative path beginning with `Макеты.` or `Формы.`. Both forms SHALL match a complete declared path in the selected ERF case-insensitively. For a visible report the gateway SHALL distinguish an absent path (`42704`), an ambiguous path (`42725`) and a binary or unsupported representation (`0A000`).

#### Scenario: Read object BSL
- **WHEN** the path is `ВнешнийОтчет.<ReportName>` and the report contains a textual object module
- **THEN** the result is its BSL source

#### Scenario: Inspect a custom form
- **WHEN** the client opens `ВнешнийОтчет.<ReportName>.Формы.<FormName>` with an available XML description
- **THEN** the result is the form description XML
- **WHEN** the description is unsupported but the form has a decodable module
- **THEN** opening the form returns `0A000` identifying the available module path and reading that path returns the BSL module

#### Scenario: Extract an external report query
- **WHEN** the selected path identifies a supported DCS template
- **THEN** the result is the original schema XML stream and `onec_dcs_queries(onec_show_external(link, path))` returns its query datasets

#### Scenario: Discover a binary template and attempt to open it
- **WHEN** discovery lists a binary template and the client reads that path
- **THEN** the scalar call returns `0A000`

#### Scenario: Omit the selected report's root
- **WHEN** a client opens a declared template, form or form module using `Макеты.<Name>`, `Формы.<Name>` or `Формы.<Name>.Модуль.bsl`
- **THEN** it receives the same content or diagnostic as for the full path returned by `onec_find_external`
- **WHEN** a client supplies a full path rooted at another report
- **THEN** the visible report returns `42704` even if it has a child with the same name

#### Scenario: Resolve a template by its declared name
- **WHEN** the ERF's main schema is named `СхемаПродаж` and it has no template named `ОсновнаяСхемаКомпоновкиДанных`
- **THEN** `Макеты.СхемаПродаж` opens that schema and `Макеты.ОсновнаяСхемаКомпоновкиДанных` returns `42704`

### Requirement: Compose text service calls
Service calls SHALL accept bounded nested scalar text service calls in
argument positions in both query protocols. Prepared statements SHALL
describe their positional text arguments and outer result type before
execution. A nested SQL NULL SHALL propagate through dependent calls, except that a NULL optional discovery filter SHALL list all paths.

#### Scenario: Load a report variant's main schema
- **WHEN** a client passes the result of the attribute lookup into metadata
  reference resolution and passes that result into `onec_show_metadata`
- **THEN** the gateway returns the configured schema XML in one query

#### Scenario: Null intermediate reference
- **WHEN** a nested lookup used as a required argument returns SQL NULL
- **THEN** its calling function returns SQL NULL without reading its resource
