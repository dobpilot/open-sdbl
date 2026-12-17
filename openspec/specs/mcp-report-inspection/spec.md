# mcp-report-inspection Specification

## Purpose

Give analysts bounded evidence about report structure and metadata before they bind parameters or estimate a plan.

## Requirements

### Requirement: Inspect statement and branch structure
Authenticated MCP and POST /api/inspect_query SHALL accept inline SDBL up to 64 KiB without requiring parameter values or executing the report. They SHALL return ordered statements, temporary producers and consumers, nested set scopes, branch positions, sources, join keys and kinds, filters, time predicates, grouping and projected field origins. Evidence SHALL include source spans and distinguish conditional or unknown expressions.

#### Scenario: Signed transfer split across text pages
- **WHEN** a complete query contains two mapping tables, a nested union in a filter and three final UNION ALL branches
- **THEN** the final scope contains exactly three branches in source order and the filter union has its own scope
- **AND** cost and quantity each show positive turnover under the normal mapping, negative raw sums under the normal mapping and positive raw sums under the delivery mapping
- **AND** both transfer branches identify their movement and delivery date predicates and join keys

#### Scenario: Ambiguous expressions
- **WHEN** a branch negates quantity but uses a conditional sign for cost
- **THEN** quantity has a negative syntactic sign and cost has unknown sign
- **AND** the response makes no claim about returns, actual data signs or equivalence

### Requirement: Distinguish structural evidence from compilation
Inspection SHALL report completeness, distinct parameter names in first-use order, occurrence positions, scalar or membership contexts and missing or unused names relative to optional supplied parameter names. It SHALL preserve DCS conditional boundaries, ignore comments and string contents, and withhold unsupported conclusions. Responses SHALL omit source bodies, literal values, raw provider errors and rows.

#### Scenario: Conditional template
- **WHEN** balanced DCS clauses contain parameters and optional joins
- **THEN** the result marks conditional evidence, includes parameters inside and outside clauses and identifies unresolved structure as partial
- **AND** a missing parameter is identified without guessing its value or claiming successful compilation

#### Scenario: Damaged or oversized source
- **WHEN** lexical errors or unmatched braces prevent safe inspection
- **THEN** the diagnostic identifies the failure position without presenting a complete inventory
- **AND** requests beyond the source limit are rejected before analysis

### Requirement: Discover fields and enum members economically
Both transports SHALL support optional `compact=true` on describe_object and authenticated `list_enum_values` with name, offset and limit. They SHALL respect gateway visibility and stable paging. Enum member names SHALL come from visible metadata in declaration order. Unknown membership SHALL remain distinguishable from an empty collection.

#### Scenario: Compact field page
- **WHEN** the same object page is read in compact and default modes
- **THEN** compact output retains logical names, types, reference targets or uncertainty, and paging while omitting physical columns and indexes
- **AND** default output remains compatible with existing clients

#### Scenario: Enumeration has two attributes and three members
- **WHEN** list_enum_values reads the enumeration with limit two
- **THEN** two pages yield three declared names and total three regardless of attribute count
- **AND** absent metadata is labeled unavailable and hidden objects disclose no names or counts
