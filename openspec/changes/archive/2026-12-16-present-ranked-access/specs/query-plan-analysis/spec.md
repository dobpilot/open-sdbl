## MODIFIED Requirements
### Requirement: Estimate distinct tuples and derived equijoins
The analyzer SHALL estimate direct multi-column DISTINCT using joint diversity or labeled independent marginals capped by input size. For equijoins to simple subquery projections it SHALL distinguish participating rows from pairs, preserve outer rows and label uniform overlap assumptions. It SHALL NOT reuse base frequencies for transformed populations.

#### Scenario: Several coefficients per article
- **WHEN** article and coefficient are distinct together
- **THEN** do not assume the article alone is unique and cap the key domain by non-null output rows

#### Scenario: Compare prefix matches
- **WHEN** multiple candidates in a branch have comparable estimates
- **THEN** present costed paths first and retain prefix row ordering among uncosted candidates with unknown estimates last

### Requirement: Compare modeled access alternatives
The planner SHALL rank paths per branch using available PostgreSQL page, cache, correlation and CPU statistics. It SHALL show prefix matches, search, coverage, preference, cost ratios where defined and reasons. It SHALL compare independent scans with hash joins, repeated parameterized probes with nested loops and sequential access. Missing costs SHALL preserve row estimates without implying a native choice.

#### Scenario: Correlated date scan
- **WHEN** a correlated period scan has lower modeled cost than multiple article probes
- **THEN** rank it first among these alternatives even when it matches more rows

## ADDED Requirements
### Requirement: Compare preferred access with PostgreSQL
CLI and unrestricted pgwire native explain SHALL compare uniquely matched PostgreSQL scans to a unique modeled preference per source. They SHALL distinguish access and join outcomes, avoid guessing ambiguous joins, and omit comparison where native evidence is unavailable or scoped.

#### Scenario: Outer lookup above a register join
- **WHEN** a register scan participates in the modeled inner join below a separate left lookup
- **THEN** compare the register index and the identified inner join independently and expose no predicate values
