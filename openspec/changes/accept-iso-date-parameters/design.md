## Context

The same tagged input is used for query parameters and partition key samples.
1C dates have whole-second precision and no time zone.

## Goals / Non-Goals

Support local ISO values from agents without changing the existing Rust enum,
outgoing gateway messages or partition window fields. Avoid implicit clock shifts.

## Decisions

Decode only the date variant in the shared request crate. Reuse Jiff civil
dates with default features disabled, already used in MCP for partition windows,
to validate the calendar and clock without a time zone database. Require an
exact canonical spelling. Keep serialization derived from numeric fields.
Publish a separate strict alternative for ISO dates in the shared input schema.

## Risks / Trade-offs

The request crate also links Jiff in standalone gateway builds. Client-side
schema caches require a new import. A schema pattern checks layout while the
decoder checks calendar validity. Test both transports against a fixture gateway.
