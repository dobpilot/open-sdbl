## Why
Two unsupported HAVING comparisons currently look identical even when they aggregate different fields.

## What Changes
- Preserve redacted expression structure in filter diagnostics for pgwire and the console.
- **BREAKING** Add a public StagePredicate variant for display-only expressions.

## Impact
Logical analysis and rendering only. Estimates, SQL, collection and access controls remain unchanged.
