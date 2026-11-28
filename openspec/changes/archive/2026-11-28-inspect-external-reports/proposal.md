## Why

A registered external report is an information-base record whose ERF contains its own metadata and sources. A user investigating a report in UNF has a navigation link and needs to find its BSL, inspect a form or follow a template into a DCS query.

## What Changes

- Add `onec_find_external(link[, filter])` and `onec_show_external(link, path)` to pgwire. Search and read operate on the current ERF of the selected record.
- Address resources by their declared names, using the existing metadata path conventions. Give the form description and its BSL module distinct paths.
- Decode ERF bytes in the library. Resolve the file in the database through the same access rules used for SDBL object reads.

## Capabilities

### Modified Capabilities

- `pgwire-gateway` exposes authorized report discovery, text reads and composition with `onec_dcs_queries`.
- `onec-metadata` decodes the resource tree of a supported 1C external report container.

## Impact

The change affects the Rust metadata decoder, database-backed object reads, pgwire service functions, tests and user documentation. The initial target is ERF reports registered in `Справочник.ДополнительныеОтчетыИОбработки` in UNF.
