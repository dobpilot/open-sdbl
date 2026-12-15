## MODIFIED Requirements

### Requirement: Explain an authorized SDBL batch through pgwire

Simple and extended protocols SHALL accept EXPLAIN before SDBL with
optional parenthesized DB_PLAN, COLLECT_STATS and SQL flags separated by
commas. Return one text column QUERY PLAN, one row per line and an EXPLAIN
tag. Parse, Describe and Bind SHALL NOT contact the provider. Only
COLLECT_STATS SHALL request maintenance. Never run the user's read or
change temporary definitions. Reject ANALYZE, duplicate and unsupported
options.

#### Scenario: An ordinary estimate
- **WHEN** an authenticated client explains a batch with bound parameters
- **THEN** use the normal access, field, session and temporary table context,
  report logical estimates and index advice without native plan requests,
  and preserve unknown estimates.

#### Scenario: An optional provider plan
- **WHEN** DB_PLAN is requested
- **THEN** request estimated plans for generated reads only, retain logical
  output if unavailable and omit raw provider diagnostics and predicate values from operator details.
  For row-restricted or separated inputs, withhold global statistics and
  physical details.

#### Scenario: A suspended plan portal
- **WHEN** the client fetches the plan in parts
- **THEN** resume buffered lines without repeating acquisition, applying
  the portal row budget and honoring cancellation.

### Requirement: Show value-free operator details in DB_PLAN
For unrestricted PostgreSQL DB_PLAN output the gateway SHALL show available optimizer costs, width, worker count, known join types and strategies, predicate roles and group keys. It SHALL associate scans with uniquely resolved logical stages and show only verified field names for expressions. Unmapped expressions SHALL use placeholders. Operator details SHALL omit SQL, literal values and raw expressions.

#### Scenario: Filter and grouping with constants
- **WHEN** a native plan groups on an expression and filters a mapped column against a literal
- **THEN** the gateway shows the grouping placeholder, filter role and mapped field without disclosing the literal or raw expression

## ADDED Requirements

### Requirement: Opt into generated reads and missing statistics
The gateway SHALL accept SQL and COLLECT_STATS independently in any order, case-insensitively. SQL SHALL show generated main and nested reads including bound values. COLLECT_STATS SHALL use the missing-statistics collector at execution before estimates and summarize maintenance without raw diagnostics. Scoped requests SHALL withhold SQL and skip collection.

#### Scenario: Explicit collection
- **WHEN** an administrative user requests COLLECT_STATS outside a transaction on an unrestricted read
- **THEN** collect only missing statistics and use the refreshed catalog once per execution, including resumed portals

#### Scenario: Shared login protection
- **WHEN** collection would occur for a nonadministrative user or in an explicit transaction
- **THEN** reject with 42501 or 25001 respectively before maintenance

#### Scenario: SQL without a native plan
- **WHEN** SQL alone is requested on unrestricted input
- **THEN** include generated reads even when statistics acquisition is unavailable and do not request native estimates

#### Scenario: Restricted input
- **WHEN** row restrictions or data separation apply
- **THEN** neither SQL text nor maintenance is available and the logical explanation remains available
