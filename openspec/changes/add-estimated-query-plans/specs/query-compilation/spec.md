## ADDED Requirements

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
