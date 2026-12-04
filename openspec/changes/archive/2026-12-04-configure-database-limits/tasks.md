## 1. CLI configuration

- [x] 1.1 Parse the seven CLI options and their TOML equivalents through
  the shared connection parser, starting from `Limits::default()`.
- [x] 1.2 Cover both CLI spellings, partial overrides, unchanged
  defaults, repeated options, and equivalent TOML values. Test missing
  values before listener options, invalid numbers, wrong TOML types,
  numeric bounds, and the exclusive `--config PATH` invocation.

## 2. Apply limits

- [x] 2.1 Pass the parsed limits to `console`, `repl`, and `metadata`.
  Pass the same values through `serve` startup, client sessions, and
  `SIGHUP` metadata refresh.
- [x] 2.2 Verify the configured PostgreSQL startup `statement_timeout`,
  SQL Server client and lock timeout values, and the gateway's handling
  of a configured suspended portal row cap.

## 3. Documentation and checks

- [x] 3.1 Document flags, TOML keys, units, defaults, and applicability
  in scoped help and the README. Include file and flag examples for
  setting a five-minute query timeout.
- [x] 3.2 Run `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`,
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`, and
  `openspec validate --all --strict`.

The change passed strict validation. Workspace-wide strict validation
reported existing requirement-length warnings in six specifications.
