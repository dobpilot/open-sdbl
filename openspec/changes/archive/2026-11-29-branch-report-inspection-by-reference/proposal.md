# Proposal

## Why

A user who copies a UNF report variant link wants to read its queries. The variant's report reference can lead either to a configuration metadata identifier or to a registered external report whose internal name the user does not know.

## What Changes

- Expose the type carried by an internal navigation link through `onec_ref_type(link)`.
- Accept a lazy, simple SQL `CASE` expression as a text argument to pgwire inspection calls. The caller supplies the catalog names, attribute paths and expressions for each branch.
- Accept report-relative template, form and form-module paths in `onec_show_external`, alongside the full paths returned by discovery.

## Capabilities

### Modified Capabilities

- `pgwire-gateway` supports conditional inspection and relative reads of named ERF resources.

## Impact

The change affects the pgwire inspection parser, bind and execution paths, navigation-link handling, external resource lookup, protocol tests and the README examples. It uses the existing core ERF decoder and database authorization paths.
