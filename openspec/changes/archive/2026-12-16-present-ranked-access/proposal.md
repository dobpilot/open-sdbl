## Why
Two rankings in one explanation make a smaller prefix match look like a cheaper path.

## What Changes
- **BREAKING** Enrich modeled access findings with prefix evidence and relative cost information.
- Present each modeled path once in cost order with a preference, ratios and reasons.
- Compare unambiguous PostgreSQL source accesses and join strategies in native explain.

## Impact
Offline Rust plan analysis, CLI and unrestricted pgwire explain. No generated SQL or database request changes.
