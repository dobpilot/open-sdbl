## ADDED Requirements
### Requirement: Estimate aggregate zero tests in HAVING
The analyzer SHALL estimate equality and inequality to numeric zero for SUM and AVG over numeric fields, zero fallbacks and products using non-null and zero frequencies and mean group size. The model SHALL label the independence and no-cancellation assumptions, distinguish NULL from zero, and retain unknown estimates for missing inputs. COUNT(*) emptiness tests SHALL respect scalar and grouped semantics. Unrestricted EXPLAIN SHALL show selectivity without exposing operand values.

#### Scenario: Two weighted sums
- **WHEN** two nonzero aggregate tests share a coefficient under OR or AND
- **THEN** use shared factors only once in the per-row intersection and account for overlap across groups

#### Scenario: Unknown number of groups
- **WHEN** column statistics exist but mean group size is unknown
- **THEN** report the per-row nonzero probability separately, label any nonempty-group model lower bound and preserve unknown group cardinality

#### Scenario: Scalar aggregation of empty input
- **WHEN** an empty source feeds a scalar aggregate
- **THEN** comparisons of SUM or AVG with zero do not pass and COUNT(*) equals zero

#### Scenario: Statistics for a derived coefficient
- **WHEN** a single-table subquery projects a direct field used as a factor
- **THEN** request statistics on that field and the other numeric inputs
