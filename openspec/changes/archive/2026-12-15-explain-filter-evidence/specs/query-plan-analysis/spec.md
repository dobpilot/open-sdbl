## ADDED Requirements
### Requirement: Explain filter evidence and estimate direct reference code tests
The analyzer SHALL distinguish unsupported comparisons from insufficient evidence for individual filter terms. The console SHALL display this evidence. PostgreSQL equality of a string literal or bound string with a string field through one confirmed direct fixed reference SHALL use source key, target identifier and normalized target value statistics under an explicit uniform join assumption. Missing statistics collection SHALL include these columns, without executing the read.

#### Scenario: Owner code and flag
- **WHEN** a filter combines a resolved owner code comparison with a direct boolean test
- **THEN** estimate both terms independently when all inputs are available and report the affected path when lookup evidence is insufficient

#### Scenario: Unsupported traversal
- **WHEN** a path requires multiple joins
- **THEN** preserve an unsupported diagnostic without guessing its selectivity
