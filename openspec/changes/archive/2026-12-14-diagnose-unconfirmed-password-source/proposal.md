## Why

SOURCE_PROFILE_UNCONFIRMED alone cannot distinguish empty password slots from a record layout the decoder rejected. Sensitive logging gives no additional evidence when the stored value is absent.

## What Changes

Retain a fixed diagnostic code at the point of rejection and expose it to opt-in server diagnostics. Support the observed 40-field SHA-1 layout with three optional strings, algorithm 0 and empty salt. Preserve the existing algorithm and primary digest checks.

## Impact

Affects UserData and pgwire server diagnostics. No database or protocol changes.
