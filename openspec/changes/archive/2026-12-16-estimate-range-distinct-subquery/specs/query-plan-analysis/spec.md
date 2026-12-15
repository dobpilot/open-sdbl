## ADDED Requirements
### Requirement: Estimate inclusive storage ranges
The planner SHALL estimate direct numeric and date BETWEEN using histogram mass and inclusive frequent values without exposing bounds. It SHALL preserve SQL and request relevant column statistics. A fixed reference equality to an unresolved metadata lookup MAY use labeled uniform non-null density.

#### Scenario: Inclusive date interval
- **WHEN** a period interval falls inside a histogram bucket
- **THEN** interpolate by elapsed time, include frequent values at both endpoints once and exclude nulls

### Requirement: Estimate distinct tuples and derived equijoins
The analyzer SHALL estimate direct multi-column DISTINCT using joint diversity or labeled independent marginals capped by input size. For equijoins to simple subquery projections it SHALL distinguish participating rows from pairs, preserve outer rows and label uniform overlap assumptions. It SHALL NOT reuse base frequencies for transformed populations.

#### Scenario: Several coefficients per article
- **WHEN** article and coefficient are distinct together
- **THEN** do not assume the article alone is unique and cap the key domain by non-null output rows

#### Scenario: Compare prefix matches
- **WHEN** multiple candidates in a branch have comparable estimates
- **THEN** order them by expected matching source rows with unknown estimates last and keep the provider choice separate
