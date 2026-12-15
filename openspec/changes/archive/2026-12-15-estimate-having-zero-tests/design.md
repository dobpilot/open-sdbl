## Decisions
Use the estimated aggregate input divided by group count. Assume equal group sizes, independent rows and distinct factors, unchanged base distributions through filters and simple derived projections, and no cancellation. Use numeric point frequencies or the existing residual density for zero. Handle NULL and zero fallback separately. Compute two nonzero sums' union per row using shared factors once. For AND combine the two group probabilities by inclusion-exclusion. Do not treat model output as a constraint.

## Limits
Cancellation, skew, correlation, rounding and projection through DISTINCT can bias estimates. Report the assumptions. Without group size expose only per-row evidence, without required statistics keep unknown. Retain the unsupported path for other aggregate expressions. Keep literal values out of diagnostic lines.
