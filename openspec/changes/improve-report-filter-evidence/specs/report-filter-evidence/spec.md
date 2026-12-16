## ADDED Requirements

### Requirement: Expose conditional filter estimates
The structured pgwire plan and MCP SHALL describe filter input cardinality
and estimated surviving fraction without executing the report. Existing
output estimates, basis and text explanations SHALL remain available.

#### Scenario: Known positive input
- **WHEN** a single-input filter has visible estimates of 100 input rows and 25 output rows
- **THEN** the stage reports estimated_input_rows 100 and estimated_selectivity 0.25

#### Scenario: Unavailable estimate
- **WHEN** an input is zero, an estimate is unknown or the ratio is outside the unit interval
- **THEN** estimated_selectivity is null
- **AND** a restricted plan exposes no input or output estimates

### Requirement: Inspect DCS parameters without compiling templates
Dataset inspection SHALL collect distinct parameter names across balanced
DCS blocks in first occurrence order using the existing SDBL token rules
and limits. The original source and paging SHALL be preserved.

#### Scenario: Parameters inside and outside blocks
- **WHEN** a query contains parameter references inside DCS braces and after them
- **THEN** both are included and markers in comments and strings are ignored

#### Scenario: Incomplete source
- **WHEN** braces are unbalanced or another lexical error occurs
- **THEN** parameters is null and the source remains available
