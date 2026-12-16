# Spec Delta

## ADDED Requirements

### Requirement: Serve verbose psql table listings from memory
The virtual catalog SHALL support the SQL issued by psql 13 and 18 for `\dt+` and `\dt+ pattern`. It SHALL preserve the matching `\dt` inventory, order and visibility, existing comments and the verbose client projection. Size SHALL be the formatted table bytes excluding attached indexes. Unknown sizes SHALL be SQL NULL.

#### Scenario: Verbose listing by schema
- **WHEN** a client runs `\dt+ Справочник.*` and an eligible table has 16384 table bytes and 8192 index bytes
- **THEN** the table shows `16 kB` in Size with its description and matching tabular sections have their own rows

#### Scenario: Plain and verbose listings
- **WHEN** a client runs `\dt` and `\dt+` against the same snapshot
- **THEN** both list the same visible tables, the plain projection is unchanged and the provider receives no statement

### Requirement: Resolve size functions against virtual relations
For a virtual OID or resolved regclass, `pg_relation_size`, `pg_table_size`, `pg_indexes_size` and `pg_total_relation_size` SHALL return main fork, table, index and combined bytes respectively as bigint in Simple and Extended Query. Support the one-argument forms and explicit `'main'` for `pg_relation_size`. `pg_size_pretty(bigint)` SHALL return PostgreSQL 13 text. NULL inputs and unavailable measurements SHALL yield NULL.

#### Scenario: Distinct storage measures
- **WHEN** a client selects the four functions on a relation with main 8192, table 16384 and indexes 8192 bytes using `c.oid` or a qualified quoted name cast to regclass
- **THEN** results are 8192, 16384, 8192 and 24576 with type OID 20, including eight-byte big-endian results when binary output is requested

#### Scenario: Pretty sizes
- **WHEN** a client formats 0, 10239, 10240, 10752 and NULL
- **THEN** results are `0 bytes`, `10239 bytes`, `10 kB`, `11 kB` and NULL with type OID 25

#### Scenario: Unsupported overloads
- **WHEN** a client requests a non-main fork or supplies an unsupported argument count
- **THEN** it receives `0A000` for an unsupported fork or `42883` for a wrong arity, without contacting the provider

### Requirement: Associate statistics with unambiguous logical storage
The catalog SHALL expose estimated rows through `pg_class.reltuples` with its existing type and unknown marker -1. `pg_catalog.open_sdbl_stats_updated(oid)` SHALL return the latest statistics update as ISO 8601 text or NULL. Measurements SHALL cover one verified owner or section table only. Synthetic views, built-ins and ambiguous or multiple storage branches SHALL have unknown measurements.

#### Scenario: A section has separate storage
- **WHEN** an owner and a tabular section have different measured tables
- **THEN** each OID returns only its own sizes, estimated rows and statistics time, with no section bytes added to the owner

#### Scenario: A table spans multiple extension branches
- **WHEN** a relation uses both the canonical storage and an extension variant
- **THEN** it remains discoverable with NULL sizes and statistics time and an unknown row estimate

#### Scenario: Known time and missing estimate
- **WHEN** a relation has a recorded update time but no usable row estimate
- **THEN** the timestamp remains available with a UTC suffix for PostgreSQL or without an offset for SQL Server and reltuples remains -1

### Requirement: Authorize global measurements separately from listing
The catalog SHALL expose measurements only when full-row access is proven and no data separation applies. This rule SHALL cover pg_class, every size and statistics function and derived expressions. A role override SHALL NOT bypass data separation. Denied objects SHALL remain absent. Numeric OIDs outside the authorized inventory SHALL yield the same NULL function results as unknown OIDs.

#### Scenario: Restricted but visible
- **WHEN** a visible relation has a row restriction, a separator or unproven scope
- **THEN** it remains listed with permitted columns, reltuples is -1 and its sizes and statistics time are NULL, including through joins and prepared calls

#### Scenario: Different users share one state
- **WHEN** one connection can measure a table and another cannot read it but supplies its known numeric OID
- **THEN** the first connection receives its measurements and the second gets NULL, no pg_class row and the usual missing-relation error for a named regclass cast
