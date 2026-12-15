## Decisions
Capture only compiler-confirmed direct lookups. For PostgreSQL string equality assume uniform reference keys, estimate the matching target population using normalized string statistics and scale by the non-null join fraction. Keep ambiguous and repeated keys unknown. Withhold values and scoped diagnostics.

## Risks
Reference skew and orphan keys can bias estimates. Label the assumption and keep unknown inputs explicit. Target statistics maintenance uses existing permissions and collection policy.
