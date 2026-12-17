# Proposal

## Why

An agent lost a signed transfer branch while adapting a 1C report and repeatedly regenerated a long query after approval. The resulting draft could erase an entire order from monthly totals, and no plan reached the user.

## What Changes

- Expose `inspect_query` for bounded structural inspection before binding. Inventory statements, temporary dependencies, result branches, signs, mappings, time predicates, grouping and missing inputs, including partial evidence for DCS templates.
- Support one final report backed by temporary placements in structured EXPLAIN, validation and partition comparisons. Preserve limits, access controls and the separate consent required for row comparison.
- Add typed list bindings, compact object descriptions, paged enumeration members and optional immutable query references shared across analysis tools.
- Publish read-only classifications and update agent guidance, examples and regression fixtures for grain, returns, redistribution, monthly windows and atomic daily replacement.
- Specify AI Factory integration acceptance for stored approvals, pending status, concise context and correct parallel trace correlation. Track host deployment separately from repository work.

## Capabilities

### New Capabilities

- `mcp-report-inspection` covers structural evidence, compact metadata and enumeration discovery.
- `mcp-analysis-inputs` covers typed lists and reusable query references.
- `ai-factory-report-workflow` covers tool classification, confirmation handling, trace fidelity and report-to-mart acceptance.

### Modified Capabilities

- `pgwire-gateway` gains structured analysis of multi-statement reports with one final result.
- `report-partitioning` gains consistent planning and risk attribution across temporary stages and signed transfers.

## Impact

The Rust core, pgwire gateway and client, MCP and HTTP schemas, examples and AI Factory scenario documentation change. Existing inline calls, default metadata output, date formats and text EXPLAIN remain compatible. The root library stays free of I/O and production dependencies. AI Factory owns the approval engine, connector policy and trace exporter outside this repository. No production report, business data or actual load is required for acceptance.
