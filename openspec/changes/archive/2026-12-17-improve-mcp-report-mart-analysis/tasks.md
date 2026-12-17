# Tasks

## 1. P0 — Approval and trace contract

- [x] 1.1 Publish readOnlyHint and equivalent OpenAPI guidance for inspection and estimation. Verify discovery parity and explicit exclusion of query storage and row-capable validation in the connector documentation and schema tests.
- [x] 1.2 Add a sanitized host replay fixture and acceptance guide covering a long Unicode call, shortened history, pending status, changed payload, cancellation, expiration, repeated approval and unknown dispatch outcome. Verify the fixture checker rejects regenerated arguments and duplicate dispatches.
- [x] 1.3 Add out-of-order traces for parallel pages and object descriptions. Verify the checker reconciles requests by tool_call_id, detects mismatched offsets and rejects missing or duplicate IDs.

## 2. P0 — Branch inventory and report correctness

- [x] 2.1 Add a synthetic report and a deliberately broken rewrite. Verify the three expected signed branches, the separate nested union, two measures and the incorrect total from the missing leg with a deterministic fixture.
- [x] 2.2 Expose a pure core inspection API with spans, statement scopes, temporary dependencies, filters, joins, grouping and per-expression lineage. Verify the fixture and conditional signs in unit tests and include a rustdoc example.
- [x] 2.3 Implement parameter inventory and partial DCS evidence. Test balanced optional blocks, comments, strings, repeated and missing inputs, lexical failure, Unicode offsets and size limits.
- [x] 2.4 Expose and document inspect_query over authenticated MCP and POST. Refresh the OpenAPI export and verify identical bounded responses without provider execution or literal disclosure.
- [x] 2.5 Update analyst and mart prompts with complete source paging, signed inventories, dynamic filters, organization scope and missing binding handling. Verify a scripted walkthrough rejects invented revenue, returns and enum membership and labels unverified drafts.

## 3. P0 — Structured report batches

- [x] 3.1 Record placement roles and final output in the logical graph. Test four placements and one result, multiple results and a final placement, preserving text EXPLAIN behavior.
- [x] 3.2 Extend structured pgwire analysis and document roots and statement_roots. Verify final columns, stage dependencies, missing bindings, resource limits and unavailable native estimates in gateway fixtures.
- [x] 3.3 Test isolation and visibility across success, failure and cancellation. Verify denied and scoped intermediate inputs cannot expose restricted statistics or alter session temporary state.
- [x] 3.4 Support independent original and candidate batches in validation. Test matching temporary names, incompatible final schemas, disabled comparison, permission checks and bounded authorized comparison or explicit unsupported outcomes.
- [x] 3.5 Update partition evidence to use the final result and preserve intermediate access evidence. Verify 36 November plans for widths 1 and 7, fixed inputs, response budgets and rejection before connection for missing bindings.
- [x] 3.6 Attribute temporal risks to join fields and transfer legs. Document and test moving event dates, fixed dates, repeated movement predicates, asymmetric legs and uncertain lineage.

## 4. P1 — Metadata and typed inputs

- [x] 4.1 Add compact describe_object pages and document a field-only example. Verify equivalent logical fields and paging, omitted physical detail and unchanged default output.
- [x] 4.2 Add authorized list_enum_values from metadata through pgwire, client, MCP and POST. Document paging and verify three declared members versus two attributes, hidden objects and unknown metadata.
- [x] 4.3 Add bounded typed lists to the shared input decoder and gateway binder. Verify enumeration filters, date formats, scalar compatibility, invalid members, incompatible targets, forbidden contexts and count limits.
- [x] 4.4 Update portable schemas, checked-in OpenAPI and examples for compact metadata, enums and lists. Verify import parity and identical fixed values across explain, validation and partition calls.

## 5. P2 — Immutable query reuse

- [x] 5.1 Implement bounded, authenticated prepare_query storage in the MCP application. Test exact text, unpredictable IDs, collision handling, scope separation, expiry, eviction and restart with controlled clocks and fixtures.
- [x] 5.2 Resolve references before inspection, planning, scheduling and validation. Verify inline parity, one resolution per input, changed permissions, mixed inline and referenced comparisons and uniform query_unavailable errors.
- [x] 5.3 Refresh schemas, deployment notes and example prompts. Verify an imported client can reuse a query without exposing text in logs, retaining business values or carrying approval across operations.

## 6. Mart acceptance and external integration

- [x] 6.1 Document and test the November fixture at day, centre and item grain. Check non-midnight movements, empty mappings with active filters, duplicate delivery matches, separate returns, zero-cost quantities and incorrect centre allocation despite equal totals.
- [x] 6.2 Demonstrate monthly, daily and weekly reconciliation with movement on 15 November and delivery on 16 November. Test atomic replacement twice, disappeared keys, an empty corrected day, rollback, checkpoint and unaffected scopes in an isolated fixture.
- [x] 6.3 Deliver the AI Factory operator checklist and expected trace results for both imports. Verify the local checker distinguishes simulation from external acceptance and reports missing host evidence as pending.

## 7. Repository integration checks

- [x] 7.1 Run `openspec validate improve-mcp-report-mart-analysis --strict` and `openspec validate --all --strict`. Verify both exit successfully.
- [x] 7.2 Run `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`. Verify clean results.
- [x] 7.3 Run `cargo test --workspace` and `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`. Verify both pass.

## External rollout — AI Factory owners

Track the following items in the host deployment record independently of repository completion. Local fixtures alone cannot mark them accepted.

- **P0 · Runtime** — Store and dispatch approved arguments without model replay. Verify one dispatch after two confirmations of an elided payload, zero after cancellation and fresh authorization for changed content.
- **P0 · Connector** — Apply operator-approved read classifications and re-import tools. Verify trusted inspection avoids write prompts while unauthorized access and unapproved comparison remain blocked.
- **P2 · Trace exporter** — Correlate by tool_call_id and preserve pending status across history shortening. Check parallel pages and objects against the sanitized replay fixture in every exported view.
- **End-to-end** — Run the November case in a test connection with known bindings. Record sanitized evidence of the final result, number of approvals, actual tool responses and unresolved limitations.
