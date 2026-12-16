## Context

The MCP router feeds both native discovery and OpenAPI. The public input
should guide clients to omit absent options. Missing and null arguments
already deserialize identically for the affected fields.

## Decision

Adjust schema generation for the optional limit and path fields. Keep
numeric bounds, parameter names, required fields and Serde behavior.
Keep nullable result fields, including unknown size and row estimates.

## Verification

Compare all nine tool schemas across both transports. Test discovery
independently of gateway connectivity, and use the existing pgwire fixture
to read report datasets. A deployed AI Factory session requires its own
verification after importing the updated definitions.
