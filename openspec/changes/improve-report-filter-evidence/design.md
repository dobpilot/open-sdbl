## Approach

Use the existing planner's immediate input and output cardinalities. Limit
the ratio to single-input filter stages. A ratio for aggregates or joins
would mix filtering with grouping or row multiplication. Keep the existing
per-predicate explanations and estimate basis. Withhold the new fields
where estimates are withheld.

For parameter names only, resume the existing SDBL lexer after balanced
DCS braces. Preserve the query verbatim and leave full compilation separate.

## Checks

Test a known filter, unknown and zero cardinalities, access restrictions,
and DCS blocks with comments, quoted strings, and malformed input. Use a
cross-week movement and delivery as a counterexample in the agent guidance.
