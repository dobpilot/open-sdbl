# Design

## Context

See proposal.md for the failure case. The service already provides source pages, typed parameters and estimates. The active changes for MCP, pgwire routing, report sources, filter evidence, availability, portable import and ISO dates contain contracts pending archive. Extend those behaviors without rewriting their deltas. The scenario prompts live in `crates/open-sdbl-mcp/ai-factory-scenarios.md`. This repository has no AI Factory runtime or production connector configuration.

## Goals / Non-Goals

**Goals**

Make a report rewrite auditable from the original dataset through the final result and all partition estimates. Let an operator tell which text was approved, which stage was estimated and what business assumptions remain open.

**Non-Goals**

No report execution during inspection or estimation, arbitrary reference lookup, persistent query repository, automatic authorization, general DCS/BSL interpreter, ETL writer or universal proof of equivalence. The host changes are an integration contract with external acceptance tests.

## Decisions

### 1. Inspect before binding

Use the root library's lexer and query parser to build a pure structural view from caller-supplied text. Keep network access, JSON, clocks and authorization in application crates. Reuse DCS token handling from report source inspection. Splitting on UNION text miscounts nested filters and unions inside temporary producers.

Expose `inspect_query(query, parameter_names?)` with no required values. Record one-based line and column spans, ordered statement and branch IDs scoped by parent, dependency edges and per-projection source fields, aggregation, outer sign and mapping alias. Track join and date predicates, filter placement, time buckets and grouping. Treat arithmetic sign as syntax. Mark unresolved expressions unknown and preserve positions without echoing literals. Report membership context separately from inferred type. Flag partial evidence explicitly for conditional DCS fragments that cannot be parsed safely. Never strip braces and present the result as executable SDBL. Validate nesting, byte and response bounds before publishing a complete inventory.

The client assembles pages by root, path, dataset index and Unicode offset. Check total length, contiguity and next_offset before submitting exact text. Use up to 32768 characters per page within the available context. The example dataset of 15252 characters fits one page. Distinguish the page character limit from the 64 KiB query limit. An oversized query gets a diagnostic, never a silently inspected prefix.

Use the existing authorized description path for compact pages. Read enum member names from acquired configuration metadata through the fixed gateway and typed client, with the same object visibility, offset and 1–100 limit as object discovery. Field counts and physical table rows cannot establish declared membership.

### 2. Carry one final result through the gateway

The compiler builds a root for each placement in `src/query/core/codegen/analysis.rs`. Both structured pgwire and the MCP partition reader expect one output root. Capture statement kind and position while building the graph. Validate the ordered shape of the batch and retain only the final SELECT in structured `roots`. Expose optional `statement_roots` entries with stage ID, statement index, role and temporary dependencies. Preserve all stages for authorization and diagnostics. Blindly selecting the last root would silently accept unrelated result sets.

Keep the existing isolated compilation manager for each input, including both sides of validation. Preserve the 64 KiB source, 512-stage and 1 MiB generated SQL caps and all comparison restrictions. Use provider estimates only for supported generated reads. Leave unavailable estimates unknown. No placement may require executing a report to get a plan. The native output estimate must correspond to the final read. If a batch cannot be safely compared with the existing bounded comparison path, return an explicit unsupported outcome with no execution.

Trace both sides of supported movement-to-event joins through temporary dependencies. Use their date fields and binding identities to refine the lexical shared-window warning. Carry branch references into the result. Unresolved expressions retain a conservative review warning. Compare opposite-signed legs with the same movement lineage for differing predicates. Evidence of matching structure alone cannot certify reconciliation. Preserve the 48-plan cap and 512 KiB comparison evidence budget.

### 3. Bind typed lists and reuse text

Extend the pgwire client input union with a nonrecursive scalar item type. Reuse existing date normalization, reference resolution and core `ParameterValue::List` support. Preserve top-level single-type import schemas. Enforce item count, total size and homogeneous kind including reference target, with no silent coercion. Fixed list values remain unchanged across windows. Key probes retain their existing scalar rules.

Add an authenticated `prepare_query(query)` operation for text only. Return an opaque `query_id` string of the form `@query/<32 lowercase hex digits>` and the lifetime. Accept the whole string in existing required query, original and candidate slots. This keeps imported schemas compatible and reserves a prefix outside valid SDBL. Never expand substrings, accept aliases of aliases or fall back to inline execution on lookup failure. Resolve once per request before scheduling or compiling, then reapply current permissions. A reference does not authorize an operation or solve approval of the initial payload.

Use an instance-local, in-memory cache with a 15-minute absolute lifetime, 128 entries and 8 MiB of text maximum. Evict expired entries first, then oldest entries. Keep exact UTF-8 bytes. Exclude parameter values, plans and approvals. Avoid logging text, bearer credentials or references. Use the existing locked `getrandom` 0.4 line as a direct MCP-only dependency for unpredictable 128-bit IDs, retry collisions and fail closed on entropy failure. No other production dependency is planned.

The current service has one bearer and fixed gateway identity per instance. Bind references to that authenticated scope and configuration generation. A shared bearer cannot distinguish individual people. Deploy separate instances for separate trust domains and use inline requests if process affinity is unavailable. Restart or credential rotation invalidates outstanding IDs.

### 4. Separate host approval from analytical evidence

Publish MCP hints and an OpenAPI operation classification with a documented connector allowlist for importers that ignore hints. Keep prepare_query and row-capable validation outside automatic inspection approval. Preserve gateway comparison policy, explicit compare_rows and existing access checks. The host retains the complete arguments, tool, connection, principal and session in an immutable pending action. Show the user an expandable preview and change indicator. Consume approval atomically before dispatch. Record unknown transport outcomes for reconciliation. Never retry by asking the model to reconstruct approved bytes.

Match parallel calls by tool_call_id in the host trace and exported context, then check returned resource identity and offsets. Keep concise evidence and outstanding work in context. Preserve exact pending operations outside model history. Raising the argument threshold still leaves re-generation vulnerable to unnoticed edits.

### 5. Verify the business result with synthetic fixtures

Use a generic cost register, normal and delivery mappings, two signed measures and synthetic November 2026 timestamps. Derive both transfer legs from the same eligible movement set. Explicitly group raw timestamps by day and check the virtual table period independently. Retain the report's empty-reference mapping when membership filtering is active. Test duplicate deliveries per order, ambiguous mappings and zero-cost quantities before assuming a one-to-one join. Reconcile by organization, day, centre and item as well as overall. Include a negative control with the wrong mapping and a missing leg, plus a case where total equality hides a wrong centre.

Document gross sales cost, separately evidenced returns and net quantities only when posting rules establish them. Use a fixed November event interval and nonoverlapping movement windows. Compare whole month, daily and weekly outputs on known synthetic data. Verify staged replacement twice, then an empty corrected day, interrupted replacement and an unchanged adjacent scope. These are fixture and scenario checks. Production writes remain outside the service.

## Risks / Trade-offs

- Partial DCS and dynamic BSL can hide effective filters → label conditional evidence and request missing variant settings.
- Long plans can exceed existing limits → fail with bounded diagnostics and retain compact evidence where supported.
- Multiple host workers or imports can ignore local state or annotations → expose expiry, keep inline compatibility and test each connector path explicitly.
- Aggregate equality can conceal redistribution errors → require signed per-key checks and keep estimates distinct from data checks.

## Migration Plan

1. Deploy additive gateway and client support first. Check single-query compatibility and new batch fixtures against matching versions.
2. Roll out MCP tools and refreshed OpenAPI, then re-import the connector and update both analyst prompts. Keep inline calls available.
3. Run the synthetic replay and reconciliation suite. Track AI Factory host acceptance separately with sanitized traces. Report external status as pending until verified.
4. To roll back, revert connector policies and prompts, restore the previous MCP release and discard references. Roll back the gateway last. No business data migration is required.
