## Why

Operators building from the workspace root currently need a second command
to produce the MCP service alongside the CLI and its pgwire gateway.

## What Changes

- Select both application packages by default in debug and release builds.
- Check both executables in CI and document the per-package commands.

## Capabilities

### Modified Capabilities

- `crate-architecture` — extend the default build to include MCP.

## Impact

This supersedes the CLI-only default retained when `add-sdbl-mcp` introduced
the service. The default build now requires the MCP package's Rust 1.88
minimum. Explicit builds of the CLI and core library keep their existing
requirements.
