## Why

1C 8.3.27.1989 with SHA-1 enabled can emit H1,H2,0, which currently fails before digest verification.

## What Changes

Accept normalized ID 0 only with an empty salt using the existing SHA-1 verifier. Retain all source, digest and standard authentication checks.

## Impact

Affects access-rights and pgwire-gateway. No storage migration or new dependencies.
