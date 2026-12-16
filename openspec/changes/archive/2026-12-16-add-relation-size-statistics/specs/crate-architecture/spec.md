# Spec Delta

## ADDED Requirements

### Requirement: Read relation measurements in batches
`open-sdbl-db` SHALL expose a documented read-only session operation for resolved live tables. It SHALL return independent optional values for main storage, table and index bytes, estimated rows and latest statistics time. It SHALL respect session limits, use bounded set-based catalog reads and avoid application row scans, optimizer maintenance and per-relation round trips.

#### Scenario: Many tables and repeated identities
- **WHEN** a caller requests 1,000 different live tables and one duplicate
- **THEN** each identity occurs once and reads are bounded by the number of batches, with no user query, COUNT(*), ANALYZE, CREATE STATISTICS or UPDATE STATISTICS

#### Scenario: No live targets
- **WHEN** the requested inventory is empty
- **THEN** the result is empty without a database call

### Requirement: Preserve provider measurement semantics
For PostgreSQL the session SHALL read main fork, table including auxiliary storage, and attached indexes separately. For SQL Server it SHALL report used heap or clustered storage including overflow and LOB data as table bytes, and used secondary index storage separately. Main fork bytes SHALL remain unknown on SQL Server. Total bytes SHALL be the checked sum of table and index bytes.

#### Scenario: PostgreSQL table with TOAST and an index
- **WHEN** a stable public table has out-of-line data and a secondary index
- **THEN** the four byte values agree with PostgreSQL `pg_relation_size`, `pg_table_size`, `pg_indexes_size` and `pg_total_relation_size` for that physical relation without folding in child partitions

#### Scenario: SQL Server partitions
- **WHEN** a dbo table has two base partitions using 3 and 5 pages and secondary indexes using 4 pages
- **THEN** table, index and total bytes are 65536, 32768 and 98304, and only base partitions contribute to estimated rows

#### Scenario: Missing evidence
- **WHEN** one component is unavailable or addition exceeds signed 64-bit range
- **THEN** the total is unknown while valid independent measurements, including zero, remain available

### Requirement: Report existing row estimates and statistics dates
The session SHALL retain PostgreSQL nonnegative `reltuples` and the latest available manual or automatic analyze time in UTC. For SQL Server it SHALL retain the approximate heap or clustered row count and latest visible `STATS_DATE` in server local time. Estimates and times SHALL remain unknown independently when unavailable.

#### Scenario: Newly created PostgreSQL table
- **WHEN** the table has zero measured bytes, negative reltuples and no analyze timestamps
- **THEN** its size is zero and both estimate and time are unknown

#### Scenario: Multiple statistics objects
- **WHEN** SQL Server reports two different update times and one absent time
- **THEN** the most recent known time is reported without claiming that all statistics were refreshed then
