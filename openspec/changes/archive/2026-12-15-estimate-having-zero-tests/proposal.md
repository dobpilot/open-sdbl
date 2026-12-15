## Why
Logical HAVING filters discard information about zero and NULL frequencies, even for simple sums of numeric fields and weighted amounts.

## What Changes
- **BREAKING** Extend Rust predicate and estimate enums to model SUM and AVG zero comparisons, plus COUNT(*) emptiness tests.
- Report modeled group selectivity and assumptions in both clients. Request input column facts through normal statistics acquisition.

## Impact
Offline graph, plan estimates, collection requirements, CLI and unrestricted pgwire diagnostics. No additional application data queries or change to generated SQL.
