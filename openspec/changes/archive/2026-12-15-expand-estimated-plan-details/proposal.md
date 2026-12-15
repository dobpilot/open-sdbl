## Why

A large estimate on a grouped query is hard to diagnose without join types, grouping keys, row width, costs and the link from physical accesses to 1C sources.

## What Changes

Decode optional PostgreSQL optimizer details, enrich the gateway with value-free mappings and add explicit local console SQL output for one estimated batch.

## Impact

Extends the public physical Operator model. External Rust struct literals that specify all fields must add the new details or use Default. No new provider requests, dependencies or execution modes.
