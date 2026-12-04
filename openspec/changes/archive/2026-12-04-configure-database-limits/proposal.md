# Configure database limits from the CLI

## Why

The CLI always opens database sessions with `Limits::default()`. Changing a
limit such as PostgreSQL's two-minute statement timeout currently requires
rebuilding the executable.

## What Changes

- Allow `console`, `repl`, `metadata`, and `serve` to override each of the
  seven `Limits` fields through top-level TOML keys or command-line options.
  Each omitted option uses its current default.
- Validate the same numeric ranges in both invocation forms. Keep file-based
  invocation as `--config PATH` on its own.
- Apply the configured limits to database sessions, including gateway
  startup, client sessions, and metadata refresh on `SIGHUP`.

## Capabilities

### Modified Capabilities

- `cli-configuration` covers the option names, value ranges, and how the
  commands apply the resulting limits.

## Impact

The change affects CLI parsing, help, session setup, gateway refresh, and
operator documentation. The database and gateway packages already accept a
`Limits` value from their caller.
