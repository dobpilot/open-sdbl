## ADDED Requirements
### Requirement: Expand unsupported logical filter comparisons
The console and unrestricted pgwire EXPLAIN SHALL preserve field paths, operators, aggregate calls, arithmetic and null fallback functions in unsupported filter comparisons. Display-only predicates SHALL remain unestimated. Diagnostics SHALL replace literals, parameters and metadata values with placeholders and omit raw SQL.

#### Scenario: Two HAVING sums
- **WHEN** a query compares two sums of products with constants under OR
- **THEN** each diagnostic identifies the corresponding fields, function and comparison, retains the unsupported status and hides the constants

#### Scenario: Range and metadata lookup
- **WHEN** WHERE uses BETWEEN and an unestimated comparison to a metadata value
- **THEN** both conditions show their field and operator without exposing bounds or the metadata value
