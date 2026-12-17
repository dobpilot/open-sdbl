# ai-factory-report-workflow Specification

## Purpose

Define the contract between open-sdbl discovery, the AI Factory host and the report analyst converting a 1C report into a daily mart.

## Requirements

### Requirement: Classify inspection accurately
The service SHALL advertise MCP readOnlyHint and corresponding OpenAPI operation guidance for metadata, source inspection, structural inspection and plan-only tools. The connector SHALL distinguish those actions from query storage and validation capable of comparing rows. Hints SHALL preserve host policy, gateway access and explicit approval for execution.

#### Scenario: Authorized read
- **WHEN** an operator permits inspection without confirmation and imports tools through either interface
- **THEN** report_resources, report_source, report_datasets, metadata discovery, statistics, inspect_query, explain_query and analyze_partitioning can run under that policy without write prompts
- **AND** prepare_query and validate_optimization receive separate policy decisions and no flag bypasses row comparison controls

### Requirement: Execute the approved operation exactly once
The AI Factory host SHALL retain the full immutable operation and arguments for each pending ticket, bound to the requesting identity, session and connection. It SHALL show pending status and an inspectable payload before approval, dispatch the stored call once on valid approval and distinguish confirmed, dispatched, failed and completed outcomes. Context shortening SHALL preserve this behavior.

#### Scenario: Elided long argument
- **WHEN** a query exceeding 2000 characters is hidden from model history and the user approves the ticket twice
- **THEN** one dispatch carries the original query, bindings and options without model regeneration
- **AND** the preview and trace never label a pending request executed

#### Scenario: Changed or cancelled request
- **WHEN** the payload or scope changes, a ticket expires or the user cancels
- **THEN** the previous approval cannot authorize the new request
- **AND** an uncertain dispatch outcome is reported without an automatic second dispatch

### Requirement: Keep parallel evidence attributable
Host traces, exports and model context SHALL correlate requests and observations by tool_call_id. Context summaries SHALL retain evidence references, page identity, unresolved facts and pending state without repeating long drafts. Agent guidance SHALL prohibit regenerating an elided approved payload or looping on confirmation.

#### Scenario: Out-of-order responses
- **WHEN** dataset pages at offsets 4000, 8000 and 12000 complete in reverse order alongside two object descriptions
- **THEN** each view preserves the requested offset or object and its actual response by call ID
- **AND** missing or duplicate IDs are marked unresolved without guessing by position

### Requirement: Establish report semantics before proposing a mart
The published assistant and mart scenarios SHALL require a complete ordered source inventory, evidence per output and branch, reconciliation of signs, mappings, filters and join multiplicity, and explicit unknowns. They SHALL distinguish revenue, cost and returns, inspect dynamic report logic and request missing business bindings before estimation. Estimates alone SHALL never certify equivalence.

#### Scenario: Cost report requested as sales
- **WHEN** the report establishes cost but lacks an evidenced rule for returns or revenue
- **THEN** the agent asks which measure is intended, identifies missing evidence for separate returns and offers only a conditional draft
- **AND** it never classifies negative redistribution as a return or infers all enum values from field counts

#### Scenario: Lost redistribution
- **WHEN** one qualifying movement has cost 100 and quantity 2 under A with exactly one delivery mapped to B
- **THEN** the acceptance case requires net zero under A and 100 and 2 under B for the same day and item
- **AND** a two-branch rewrite subtracting from B fails even if it compiles

### Requirement: Deliver a repeatable daily load plan
The mart scenario SHALL require one row per business day, cost centre and item within a fixed organization, evidence for date boundaries, comparison of monthly and partitioned results and an atomic replacement procedure. It SHALL separate design, estimated plans and observed checks.

#### Scenario: Reload 15 November 2026
- **WHEN** a movement on the 15th has a qualifying delivery on the 16th
- **THEN** both transfer legs retain the November event interval and use the movement day, including non-midnight movements
- **AND** a staged replacement removes vanished keys, retries without duplicates, preserves other dates and scopes, and advances the checkpoint only on commit
