# Tasks

## 1. Reference type and relative resources

- [x] 1.1 Share link syntax validation with object lookup and expose `onec_ref_type` as a scalar text call. Test percent-encoded names, malformed links, absent targets and NULL in both protocols. Assert zero target reads and run the existing object lookup tests.
- [x] 1.2 Resolve relative template, form and module paths against the selected ERF. Compare them with discovery's full paths for readable, missing, ambiguous and unsupported resources. Verify a different full root fails and a replacement ERF is read using its own root.
- [x] 1.3 Document the link-type result and the two supported path forms in the existing README inspection examples. Verify that both forms open the same fixture template.

## 2. Conditional inspection

- [x] 2.1 Parse simple CASE in text argument positions and collect positional parameters across all arms. Test nested expressions, non-scalar calls, syntax errors in skipped arms and complexity limits. Confirm that the complete eight-call example in the design prepares successfully.
- [x] 2.2 Evaluate comparisons in order and only evaluate the selected result. Test selector evaluation count, first match, NULL, omitted ELSE, invalid service arguments in skipped calls, selected-branch errors and schema XML larger than the path limit.
- [x] 2.3 Document the complete query and exercise it with fixtures in Simple and Extended Query. Rebind the prepared statement for both report types. Compare datasets and assert that the skipped branch issues zero backing reads. Cover absent or RLS-hidden rows, denied field access and portal limits.

## 3. Integration checks

- [x] 3.1 Check the query against the measured UNF variant from the design. Confirm the dataset name and sales-register query, then compare a configuration variant from the same base with its explicit metadata lookup chain.
- [x] 3.2 Run workspace formatting, Clippy with warnings denied, workspace tests, rustdoc with warnings denied and strict OpenSpec validation. Record the results.

The opt-in `report_variants_live_unf` test passed against local PostgreSQL
UNF using fixture authentication and roles in the test gateway. The
external variant returned `НаборДанных1` with the sales turnover query.
The configuration variant returned the same datasets as the explicit
metadata lookup chain.

Workspace formatting, Clippy and rustdoc passed with the configured
warning checks. The core tests and doctests passed. The CLI, database
and pgwire suites passed on rerun with local sockets available.
`openspec validate --changes --strict` passed for both active changes.
Repository-wide strict validation reported the existing long requirement
warnings in six base specifications.

## 4. Review corrections for 0.10.5

- [x] 4.1 Reuse an authorized reference step within a statement execution and test changes between executions.
- [x] 4.2 Give optional discovery filters the same null semantics for literals, parameters and CASE.
- [x] 4.3 Reject zero bytes in bound text across all CASE operands and test the protocol diagnostic.
- [x] 4.4 Check the workspace and document the verified behavior in the README.

Both report branches passed the local UNF check with fixture-authenticated roles. The pgwire client tests also exercised a variant whose target changes immediately after the first projection, nullable discovery filters, and the PostgreSQL encoding diagnostic at Bind.
