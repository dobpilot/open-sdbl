## Why

The report assistant proposed weekly extraction based on table size and
index order without checking row estimates or the effect of splitting a
join across two different dates. Dataset parameter discovery also stopped
at the first DCS brace.

## What Changes

- Publish estimated input rows and the surviving fraction for simple filter
  stages in structured pgwire plans and the MCP contract.
- Recognize parameter references across DCS blocks during dataset inspection.
- Guide the assistant to verify extract semantics and compare representative
  plans before choosing a partitioning key.

## Capabilities

### New Capabilities

- `report-filter-evidence` — report parameter discovery and filter evidence.

## Impact

Additive JSON fields and improved parameter discovery. No new query execution,
statistics collection, privilege, or change to the core SDBL grammar.
