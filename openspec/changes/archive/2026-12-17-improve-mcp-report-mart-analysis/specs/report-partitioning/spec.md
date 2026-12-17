## ADDED Requirements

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
