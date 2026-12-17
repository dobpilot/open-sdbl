# Design

## Context

The client defines common scalar and list inputs. The gateway binds physical bytes and checks metadata visibility. Partition analysis validates samples before opening a connection.

## Goals / Non-Goals

Allow clients to copy a UUID safely while retaining the existing serialized gateway requests. Keep authorization, query text and execution policy unchanged.

## Decisions

Use the dependency-free workspace library in the typed client to reuse the existing GUID parser and 1C byte permutation. Duplicating the permutation risks silent incorrect bindings. Normalize at input as for ISO dates so old gateways can consume the result. Keep the two representations exclusive to avoid guessing byte order. Check reference format with a shared validator wherever parameter names are available.

## Risks / Trade-offs

- Malformed inputs could leak text in errors. Return constant guidance and only bounded identifier names.
- A schema importer may cache the old alternatives. Refresh the schema after updating the MCP binary. Existing hex inputs remain usable after rollback.
