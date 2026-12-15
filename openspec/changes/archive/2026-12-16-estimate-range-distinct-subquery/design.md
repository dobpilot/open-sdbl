## Decisions
Use inclusive frequent values and interpolate residual histogram buckets. Carry storage-domain bounds separately from display text. Deduplicate projection keys, using existing grouping semantics with joint NDV preferred. Map simple one-table subquery outputs to base columns, cap estimated key diversity by projected rows and label uniform containment. Never reuse complete base frequencies as filtered frequencies. Compare prefix matches for the same branch by participating rows, independent of join multiplicity and provider costs.

## Limits
Skew, correlated columns, post-filter domain changes and missing statistics limit precision. Unknown evidence stays unknown. Derived expressions and unions have no inferred lineage.
