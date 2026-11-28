## ADDED Requirements

### Requirement: Inspect the current registered external report under the caller's access rights

Both external inspection functions SHALL resolve the internal navigation link in the connected information base, read the selected report on demand and apply the same object and field permissions, RLS and data separation as SDBL to every required read. The client SHALL only need the catalog link to identify the package.

#### Scenario: Row is absent or hidden
- **WHEN** the report record is absent or filtered by row access or data separation
- **THEN** discovery returns zero rows and the scalar read returns SQL NULL

#### Scenario: File access is denied
- **WHEN** required object or field read permission is denied or cannot be established
- **THEN** both functions return SQLSTATE `42501` without disclosing paths or content

#### Scenario: Replace a registered report
- **WHEN** a committed update replaces the ERF and the update is visible to the caller
- **THEN** the next discovery or read uses the replacement without a gateway restart or metadata refresh

#### Scenario: Bound an inline storage value
- **WHEN** the authorized catalog row contains an inline report larger than the gateway byte limit
- **THEN** both functions return SQLSTATE `54000` and the database projection bounds the bytes sent to the gateway

### Requirement: Discover external report resource paths

`SELECT * FROM onec_find_external(link[, filter])` SHALL return a single `metadata_path text` column. An omitted filter SHALL list the report root and its declared form and template paths, including binary templates, and the module paths of forms with a module. A text filter SHALL match a case-insensitive substring of the full path.

#### Scenario: Discover one report's templates
- **WHEN** the selected ERF declares the template `ОсновнаяСхемаКомпоновкиДанных` and the client filters by `макеты`
- **THEN** the result includes `ВнешнийОтчет.<ReportName>.Макеты.ОсновнаяСхемаКомпоновкиДанных` and only matching paths belonging to that ERF

#### Scenario: Discover a form with a description only
- **WHEN** the report declares a form with an XML description and no BSL module
- **THEN** discovery lists the form, the form path returns its XML, and opening its absent `.Модуль.bsl` path returns `42704`

### Requirement: Read external report source by logical path

`SELECT onec_show_external(link, path)` SHALL return one `text` value for the exact logical path within the selected ERF. For a visible report the gateway SHALL distinguish an absent path (`42704`), an ambiguous path (`42725`) and a binary or unsupported representation (`0A000`).

#### Scenario: Read object BSL
- **WHEN** the path is `ВнешнийОтчет.<ReportName>` and the report contains a textual object module
- **THEN** the result is its BSL source

#### Scenario: Inspect a custom form
- **WHEN** the client opens `ВнешнийОтчет.<ReportName>.Формы.<FormName>` with an available XML description
- **THEN** the result is the form description XML
- **WHEN** the description is unsupported but the form has a decodable module
- **THEN** opening the form returns `0A000` identifying the available `.Модуль.bsl` path and reading that path returns the BSL module

#### Scenario: Extract an external report query
- **WHEN** the selected path identifies a supported DCS template
- **THEN** the result is the original schema XML stream and `onec_dcs_queries(onec_show_external(link, path))` returns its query datasets

#### Scenario: Discover a binary template and attempt to open it
- **WHEN** discovery lists a binary template and the client reads that path
- **THEN** the scalar call returns `0A000`

### Requirement: Serve external inspection through both query protocols

The gateway SHALL support Simple Query and Extended Query for both functions, including bound text arguments and portal row limits under the existing inspection protocol semantics.

#### Scenario: Bind the report and search text
- **WHEN** a client binds two text parameters to `SELECT * FROM onec_find_external($1, $2)`
- **THEN** the result has the same column and matching paths as the literal Simple Query call
