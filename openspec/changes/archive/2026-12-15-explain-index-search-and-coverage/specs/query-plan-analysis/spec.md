## ADDED Requirements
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
