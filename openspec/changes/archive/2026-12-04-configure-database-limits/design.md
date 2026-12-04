# Design

## Input and validation

Extend the existing flat TOML format. Each key maps to the corresponding
long option using the CLI's convention of replacing underscores with
hyphens. The three duration keys use a `_ms` suffix, the retained-size
limit uses bytes, and the remaining inputs count resources or rows.

Reuse TOML-to-argument expansion so both forms use one numeric parser.
Start with `Limits::default()` and replace each specified field. Parse
CLI values in their original order so a missing value cannot be supplied
by an unrelated token left after extracting gateway options.

Use the positive signed 32-bit millisecond range for all three timeouts.
This gives the timeouts a common range and fits PostgreSQL's
`statement_timeout` and SQL Server's `LOCK_TIMEOUT`. Zero has different
effects in the backend settings and the client-side timers. Count and
byte options use positive TOML integers with a checked conversion to
`usize`. [PostgreSQL session setting](https://raw.githubusercontent.com/postgres/postgres/REL_13_STABLE/src/backend/utils/misc/guc.c#L2378-L2387) · [SQL Server lock timeout type](https://learn.microsoft.com/en-us/sql/t-sql/functions/lock-timeout-transact-sql#return-types)

## Use by database commands

Carry the parsed `Limits` with the backing database options. Pass it to
the initial console and metadata sessions. In `serve`, pass it to the
initial state acquisition, the gateway configuration, and the existing
`SIGHUP` refresh path. Refresh reuses the values selected at startup.

Keep the existing enforcement points. PostgreSQL sends
`statement_timeout` as a startup option. SQL Server uses the same
query-timeout value for its client-side timeout and session lock wait.
The PostgreSQL driver close timeout applies to PostgreSQL sessions. The
portal row cap applies when the gateway holds rows for a suspended
result. Gateway operations with tighter resource caps continue to use
the lower of the configured limit and the operation's cap.
