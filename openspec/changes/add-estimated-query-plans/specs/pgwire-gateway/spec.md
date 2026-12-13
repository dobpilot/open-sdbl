## ADDED Requirements

### Requirement: Explain an authorized SDBL batch through pgwire

The gateway SHALL accept EXPLAIN and EXPLAIN (DB_PLAN) before SDBL in
simple and extended query protocols. It SHALL return a single text column
named QUERY PLAN, one row per line and an EXPLAIN completion tag.
Parsing, describing and binding SHALL NOT issue provider requests.
Execution SHALL use read-only statistics and never execute the user's SQL,
persist statistics, or change temporary definitions. The gateway SHALL
reject ANALYZE and unsupported options.

#### Scenario: An ordinary estimate
- **WHEN** an authenticated client explains a batch with bound parameters
- **THEN** use the normal access, field, session and temporary table context,
  report logical estimates and index advice without native plan requests,
  and preserve unknown estimates.

#### Scenario: An optional provider plan
- **WHEN** DB_PLAN is requested
- **THEN** request estimated plans for generated reads only, retain logical
  output if unavailable and omit raw provider diagnostics and predicate values.
  For row-restricted or separated inputs, withhold global statistics and
  physical details.

#### Scenario: A suspended plan portal
- **WHEN** the client fetches the plan in parts
- **THEN** resume buffered lines without repeating acquisition, applying
  the portal row budget and honoring cancellation.
