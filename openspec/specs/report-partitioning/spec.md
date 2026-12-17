# report-partitioning Specification

## Purpose

Help an analyst evaluate the workload and correctness risks of alternative
report partitions using existing authorized query plans.

## Requirements

### Requirement: Compare parameterized partitions
The authenticated MCP tool and POST /api/analyze_partitioning SHALL plan one
SDBL query for a complete period and each requested window using identical
business parameters. They SHALL support calendar boundaries and optional
key samples, limit the number of plans before connecting, and return no
business rows, parameter values, generated SQL or raw plans.

#### Scenario: Uneven windows
- **WHEN** a caller requests seven-day windows for 30 days
- **THEN** the service estimates a baseline and five consecutive windows with a final two-day window
- **AND** inclusive ends use the last second of the day and exclusive ends the next midnight

#### Scenario: Key samples
- **WHEN** a caller supplies a key parameter, its enable switch and sample values
- **THEN** each key is planned for the whole period with only the key filter enabled relative to baseline
- **AND** samples are labeled as probes without claims of unique keys or complete coverage

#### Scenario: Invalid request
- **WHEN** dates, parameter bindings, day widths or the bounded plan count are invalid
- **THEN** the service rejects the request before planning or executing any report

### Requirement: Separate estimates and physical access
Structured plans SHALL expose safe marginal estimates for supported predicates
and retain the combined stage estimate and basis. Partition comparisons SHALL
show per-partition cardinality, peak and total estimated output, skew, chosen
access paths and evidence of repeated scan work. Unknown estimates SHALL stay
unknown and restricted plans SHALL disclose no counts or storage hidden by
the gateway.

#### Scenario: Combined filters
- **WHEN** single predicate estimates and a combined estimate exist
- **THEN** the result distinguishes each marginal fraction from the surviving fraction for the combined filter and reports their statistical bases

#### Scenario: Repeated scans
- **WHEN** two partitions each plan a sequential scan of one visible table
- **THEN** the result counts both scan occurrences and estimates repeated table passes when size evidence exists without claiming measured I/O

#### Scenario: Limited access or evidence
- **WHEN** visibility, unavailable statistics or absent native plans prevent a comparison
- **THEN** the result distinguishes missing evidence from zero and makes no unsupported performance or correctness claim

### Requirement: Identify risks before recommending a split
The service SHALL flag shared date parameters, joins, grouping and other
partition-sensitive operations. It SHALL distinguish estimates from proof of
result equivalence and SHALL NOT automatically approve an extraction strategy.

#### Scenario: Movement and delivery have different dates
- **WHEN** one date pair bounds both movement and delivery in a join
- **THEN** the service warns about loss of cross-window matches and recommends keeping the business interval fixed for the related event
- **AND** no match is assumed from equal estimated totals

### Requirement: Compare the final output across temporary stages
Partition analysis SHALL use the same resolved batch and fixed typed inputs in the baseline and every sample. It SHALL use only the final report root for output estimates and retain available intermediate access evidence. It SHALL enforce existing binding, plan and response budgets and preserve unknown or withheld estimates.

#### Scenario: November 2026 calendar strategies
- **WHEN** a bounded fixture with temporary placements is planned from 2026-11-01 to exclusive 2026-12-01 at widths 1 and 7 without key samples
- **THEN** the comparison contains one baseline, 30 daily plans and five weekly plans including a final two-day interval
- **AND** intermediate row counts are excluded from final output totals and the fixed membership list is identical in all plans

#### Scenario: Incomplete bindings
- **WHEN** a fixed delivery interval parameter is omitted
- **THEN** the request fails with invalid_partition_bindings before connecting to the gateway

### Requirement: Attribute cross-window risks to related events
Partition analysis SHALL report the affected statements, branches and time fields when supported predicates bound a movement and joined event by the moving window. It SHALL distinguish repeated movement filters from a second moving event date and label uncertain dependencies for review. It SHALL flag asymmetric transfer filters without claiming to prove business equivalence.

#### Scenario: Both dates move
- **WHEN** the same date pair bounds movement and delivery in a transfer source used by two branches
- **THEN** cross_window_match_loss identifies both date roles and affected branches and recommends a fixed business interval for delivery

#### Scenario: Only movements move
- **WHEN** two matching transfer legs share the movement bounds and both use fixed November delivery parameters
- **THEN** parameter repetition alone does not establish a moving delivery window
- **AND** the response retains checks for join multiplicity, virtual table boundaries, signed branches and regrouping

#### Scenario: Transfer legs diverge
- **WHEN** otherwise matching opposite-signed legs have different delivery date parameters or movement filters
- **THEN** the comparison points to the divergent predicates and requests review before recommending a split
