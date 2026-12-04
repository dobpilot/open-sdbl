## ADDED Requirements

### Requirement: Override database limits at CLI startup
`console`, `repl`, `metadata`, and `serve` SHALL support the option
mappings below for both providers. Omitted options SHALL use
`Limits::default()`. The CLI SHALL accept `--flag N` and `--flag=N`.
When a flag repeats, the last occurrence SHALL take precedence after all
occurrences pass validation. The file-based form SHALL use
`--config PATH` as the sole argument after the command name.

#### Scenario: Equivalent forms for each limit
- **WHEN** an operator supplies a top-level TOML integer or its
  corresponding CLI flag from the table
- **THEN** the CLI uses that value in the indicated unit and takes any
  omitted values from the listed defaults

| TOML key | CLI flag | Unit | Default |
| --- | --- | --- | ---: |
| `connection_timeout_ms` | `--connection-timeout-ms` | milliseconds | 10000 |
| `query_timeout_ms` | `--query-timeout-ms` | milliseconds | 120000 |
| `postgres_close_timeout_ms` | `--postgres-close-timeout-ms` | milliseconds | 5000 |
| `config_decode_batch_size` | `--config-decode-batch-size` | resources per batch | 256 |
| `config_resource_limit` | `--config-resource-limit` | resources per store during whole-configuration reads | 1000000 |
| `config_retained_byte_limit` | `--config-retained-byte-limit` | compressed bytes per store during whole-configuration reads | 2147483648 |
| `portal_buffer_rows` | `--portal-buffer-rows` | rows per suspended gateway result | 100000 |

#### Scenario: Override the query timeout alone
- **WHEN** an operator supplies `query_timeout_ms = 300000` in TOML or
  `--query-timeout-ms 300000` on the command line
- **THEN** the CLI uses a five-minute query timeout and takes the remaining
  limits from their defaults

### Requirement: Validate database limit values before connecting
Timeouts SHALL be integers from 1 through 2147483647 milliseconds.
Counts and byte values SHALL be positive integers within the signed
64-bit TOML integer range that fit the platform's `usize`. A
space-separated value SHALL immediately follow its flag in the original
command line.
Invalid limit values SHALL produce a scoped usage error identifying the
option before the command connects. If TOML parsing fails first, the
diagnostic SHALL use the normal TOML parse location when available.

#### Scenario: Reject invalid limits before connecting
- **WHEN** an operator supplies a zero, negative, non-integer, or
  overflowing limit through either invocation form, or omits a flag's value
- **THEN** the CLI identifies the option in a usage error, exits with
  status 2, and makes no database connection

#### Scenario: An integer exceeds the TOML integer range
- **WHEN** a TOML file contains a limit above the signed 64-bit integer
  range
- **THEN** the CLI reports a TOML parse error with its location and makes
  no database connection

#### Scenario: A listener flag follows a limit with a missing value
- **WHEN** `serve` receives `--query-timeout-ms` immediately followed by
  `--listen`
- **THEN** the CLI reports a missing or invalid value for
  `--query-timeout-ms` before connecting

### Requirement: Apply the configured limits to database work
Database sessions opened by the CLI and gateway SHALL use the configured
`Limits`. When an operation has a tighter built-in resource cap, the
effective cap SHALL be the lower of the two values.

#### Scenario: Set the PostgreSQL statement timeout for a new session
- **WHEN** `console`, `repl`, `metadata`, or `serve` opens a backing
  PostgreSQL session with a configured query timeout
- **THEN** the startup options set `statement_timeout` to that value in
  milliseconds

#### Scenario: Close a PostgreSQL session
- **WHEN** a CLI command or the gateway closes a backing PostgreSQL session
- **THEN** the PostgreSQL driver has up to the configured
  `postgres_close_timeout_ms` to shut down

#### Scenario: Set the SQL Server client and lock timeouts
- **WHEN** a CLI command opens a backing SQL Server session with a
  configured query timeout
- **THEN** client-side query deadlines and the session's lock wait use
  that duration

#### Scenario: Use the gateway limits after startup
- **WHEN** `serve` starts with custom limits, opens backing sessions for
  clients, or refreshes metadata on `SIGHUP`
- **THEN** each operation uses the limits selected at startup, subject to
  its built-in resource caps

### Requirement: Enforce the configured gateway portal row limit
The gateway SHALL use `portal_buffer_rows` to bound the number of rows
buffered for a suspended portal.

#### Scenario: Enforce a custom suspended portal limit
- **WHEN** a gateway client suspends a portal and the result would require
  buffering more rows than the configured cap
- **THEN** the gateway reports the existing portal buffer limit error
