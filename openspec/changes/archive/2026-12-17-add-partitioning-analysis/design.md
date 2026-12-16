## Context

The gateway already owns all metadata, visibility and provider plan collection.
The previous portable import change described nine tools at that point in time.
This change extends the same router and argument contract.

## Decisions

- Run bounded sequential onec_explain_query calls over one concrete pgwire
  client. Preserve the existing request deadline, response limit and checks.
  The MCP service never gets database connections or a second SQL parser.
- Use jiff civil dates with default features disabled in the application only.
  It is already locked in the workspace and handles leap days and month
  boundaries without time zones. Compare one to 31 days, up to three distinct
  widths, up to eight optional key probes and 48 plans including baseline.
  Use relative day offsets and sample ordinals in outputs. A switch disables
  the key filter for baseline and date windows. All input is bound as typed
  parameters, with no text interpolation.
- Reuse the planner's field estimates and redacted identifiers. Retain the
  joint stage basis, including assumptions. Summarize authorized native paths
  and count repeated table scans as a proxy for work. Do not equate output,
  estimated scan row visits, bytes on disk and elapsed time.
- Use the lexer and authorized stage operations to identify risks conservatively.
  Do not rewrite DCS, prove equivalence, or execute a plan. The client supplies
  a single compilable query. Require review of cross-window matches, grouping,
  key coverage, and time boundaries. Missing estimates remain null.

## Risks and rollback

Sequential calls can time out on complex reports. Narrow the date range or
compare fewer widths. No implicit sampling, plan cache or global state.
Comparisons do not guarantee a consistent statistics snapshot. An older gateway
may lack marginal evidence. Refresh client discovery after upgrades. Revert
to the previous application and schema to roll back.
