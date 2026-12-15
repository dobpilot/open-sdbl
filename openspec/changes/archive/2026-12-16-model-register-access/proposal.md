## Why
A parameterized register lookup can match fewer rows yet require more random reads than a period scan. Compound metadata equalities and monthly keys also interrupt cardinality estimates.

## What Changes
- **BREAKING** Extend Rust stage, evidence and finding types.
- Compare modeled PostgreSQL access and join alternatives independently of native plan selection.
- Estimate reference member pairs and month groups constrained by date ranges.

## Impact
Offline stage analysis, PostgreSQL statistics acquisition, maintenance requirements and CLI and unrestricted pgwire explain output. No change to executed query SQL.
