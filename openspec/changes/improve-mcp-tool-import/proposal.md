## Why

The five tools missing from a reported AI Factory session are exactly the
ones with a nullable top-level argument type. A client expecting one type
per input would keep the other four tools. We can avoid this incompatibility
without changing how requests are handled.

## What Changes

- Advertise optional pagination limits and resource paths by omission from
  the required list, with one concrete type per argument.
- Keep native discovery, HTTP discovery and the offline export consistent.
- Document verification of the deployed tool list and a direct dataset read.

## Capabilities

### New Capabilities

- `mcp-tool-import` — portable tool argument schemas for discovery clients.

## Impact

Regenerate the import file and refresh saved tool definitions. Existing
callers can still send explicit nulls. Gateway requests and response fields
are unchanged.
