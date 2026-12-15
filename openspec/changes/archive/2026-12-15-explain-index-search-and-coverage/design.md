## Decisions
Associate WHERE and inner join predicates by source occurrence within one conjunctive branch. Stop at outer joins, derived sources and cardinality boundaries. Match each index in physical key order independently of the ideal suggested key. Allow an initial range even with unrelated equality filters. Retain search-only predicates independently of cardinality evidence.

## Risks
Catalog matches are possible access paths. Provider cost, statistics and actual choice remain separate. Show only unambiguous logical labels and omit values.
