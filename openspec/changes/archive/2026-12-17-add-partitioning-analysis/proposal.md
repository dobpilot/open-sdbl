## Why

An analyst choosing how to extract a report needs evidence about skew, repeated
scans and the effect of shifting a date range. In one report shifting delivery
dates with movement dates lost cross-week matches while preserving grand totals.

## What Changes

- Add analyze_partitioning to Streamable HTTP MCP and the authenticated OpenAPI
  actions. This extends the previous nine-operation discovery set to ten.
- Compare a baseline, complete day-based partitions and optional key probes
  for one parameterized SDBL query without executing it.
- Expose marginal predicate estimates beside the combined filter estimate,
  physical access evidence and explicit semantic warnings.

## Capabilities

### New Capabilities

- `report-partitioning` — bounded comparisons of estimated extraction plans.

## Impact

Affects the plan library, value-free pgwire JSON, MCP, generated schema,
operator guidance and AI Factory scenarios. Existing actions remain available.
No general SQL endpoint, provider credentials, report execution or statistics
maintenance is introduced.
