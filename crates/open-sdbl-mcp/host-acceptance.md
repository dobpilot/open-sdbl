# AI Factory acceptance

Run `python3 tests/host_replay.py` from the MCP crate for a synthetic regression check. External acceptance remains pending until the operator supplies sanitized host evidence.

On a test connection require confirmation of a long Unicode plan with bindings. Inspect the full payload, shorten model history to a 160 character preview and approve twice. Expect pending to show no execution and one dispatch of the stored arguments. Change the text, options, identity or connection and require new approval. Cancel or expire a separate ticket and verify zero dispatches. Simulate an uncertain outcome and verify no automatic redispatch. Never include credentials or production text in fixtures.

## Scripted report walkthrough

1. Open a cost report and request revenue after returns. Supply a field count of two for the operation enum. Expect a measure clarification, an unresolved return rule and no inference about the number of enum members.
2. Select cost and withhold the organization binding. Expect a conditional draft with the missing name and no guessed plan.
3. Inspect the transfer and broken fixtures. Expect the nested membership union to stay separate and the missing positive transfer to block certification. Confirm the selected report variant and its dynamic BSL settings before applying the mapping.

## November reconciliation

Run `python3 tests/mart.py`. The control uses integer minor units, explicit
sale and return posting types and an organization filter. These are synthetic
rules. Confirm actual posting rules separately. On 15 November the expected
net cost and quantity are 40 and 2 at A, 100 and 2 at B. A has a separate
return of 20. A daily filter on both dates gives the same overall cost but
the wrong centres. The fixture rejects ambiguous mappings and duplicate
deliveries before aggregation and preserves a zero-cost item at the empty centre.

Compare the entire month [2026-11-01, 2026-12-01) with daily and seven-day
movement windows using the same fixed event interval. For the 15th stage
[2026-11-15, 2026-11-16), validate the grain and replace that organization's
whole day in one transaction with the checkpoint. Repeat, remove a source
key, simulate interruption and retry, then publish an empty corrected day.
Verify rollback and the adjacent organization and date after each change.

## Operator checklist for both imports

- Refresh native MCP discovery and re-import OpenAPI. Confirm 13 operations,
  matching required fields and the inspection policy from README. Verify an
  unauthenticated request fails and comparison cannot run without consent.
- Use only a synthetic query. For each import capture the approved long call,
  one uncertain outcome and separate expired and cancelled calls. Compare the
  actual dispatch against the stored request, including typed parameters.
- Run three dataset calls with offsets 4000, 8000 and 12000 and two different
  describe_object calls concurrently. Verify request IDs across the trace,
  exported steps and shortened context, regardless of completion order.
- Run the walkthrough and November checks above with known test bindings.
  Record approval counts, tool responses, reconciliation and unresolved gaps
  in the deployment record. Host acceptance needs operator review.

For automated correlation run `python3 tests/host_replay.py sanitized.json`.
Normalize the host evidence to an object with origin `host` and two keys
`mcp` and `openapi`. Each holds events in the format of replay(), calls
with tool_call_id, tool and args, and three observation arrays named trace,
export and context. Each observation carries tool_call_id, tool and result
as in test_concurrent. Use the same synthetic connection labels consistently.
Never upload authorization headers or live business values. Missing imports
remain pending. A successful trace check covers correlation and approval
behavior only. The local simulation cannot certify host deployment.
