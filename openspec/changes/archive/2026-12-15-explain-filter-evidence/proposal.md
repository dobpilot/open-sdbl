## Why
A filter with a reference path loses its field name and appears to lack statistics even when the comparison itself is unsupported.

## What Changes
- Show per-condition evidence in logical explain output.
- **BREAKING** Extend the Rust predicate and estimate enums for reference equality. Read statistics for resolved lookup targets.

## Impact
Compiler analysis, planner, database statistics acquisition, console and pgwire. No change to executed SQL.
