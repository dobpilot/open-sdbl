## Why
Logical advice loses a period range and considers inner join keys separately from the same access's filters. A noncovering candidate does not identify missing fields.

## What Changes
- **BREAKING** Extend logical predicate and index finding types with search and coverage evidence.
- Show usable prefixes, unmatched ranges and missing columns in unrestricted EXPLAIN and console output.

## Impact
Offline analysis and display. No SQL rewrite, database changes or optimizer choice prediction.
