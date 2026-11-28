## 1. Establish the input profiles

- [x] 1.1 Resolve the UNF record's payload field or storage chain using logical metadata. Compare the extracted ERF with the supplied file and record the verified layout.
- [x] 1.2 Prepare reproducible fixtures for an object module and DCS template, a report with a declared form and module, and an unsupported binary template. Verify the expected paths and outputs against the source packages.

## 2. Implement inspection

- [x] 2.1 Decode bounded ERF bytes in the core and test declared membership, source extraction, malformed containers and limit handling.
- [x] 2.2 Implement an authorized, on-demand database read. Exercise absent, RLS-hidden, separated and field-denied records and replacement of the stored file.
- [x] 2.3 Add both functions to Simple and Extended Query. Verify bound parameters, result types, filtering, row limits, path diagnostics, separate form and module results, and DCS composition.

## 3. Verify and document

- [x] 3.1 Run the UNF acceptance example against the supplied link and compare the resulting object BSL and schema query with the matching ERF. Exercise form reads on the separate fixture.
- [x] 3.2 Document the SQL calls, resource types, visibility rules and unsupported representations alongside configuration inspection.
- [x] 3.3 Run workspace formatting, Clippy with warnings denied, tests, rustdoc with warnings denied, and strict OpenSpec validation.

The PTY and local socket tests passed when repeated outside the sandbox.
Both active changes pass strict validation. Repository-wide strict
validation reports existing warnings in six base specifications.

## 4. Resolve review findings

- [x] 4.1 Bound the authorized inline storage projection in the database and verify that discovery and text reads return `54000` on overflow.
- [x] 4.2 Only list a form module when the ERF contains BSL. Check that a description-only form returns XML and that its module path returns `42704`.
- [x] 4.3 Replace the ERF on the same catalog link in a single pgwire session and verify the new paths, the changed object BSL and the disappearance of the previous form.
