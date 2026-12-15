## Why
A period BETWEEN and a join to a DISTINCT projection currently leave register access paths incomparable even with catalog statistics.

## What Changes
- **BREAKING** Extend logical range, projection, DISTINCT and index evidence in the Rust API.
- Estimate range selectivity, tuple counts and subquery equijoins. Compare known candidate prefix row counts separately from join output.

## Impact
Offline compiler analysis, statistics requests, CLI and unrestricted pgwire EXPLAIN. No execution of the user read, SQL rewrite or new option.
