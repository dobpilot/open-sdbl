## Context

The CLI and MCP are independent Cargo packages in the same workspace.

## Decision

List both in `workspace.default-members`. This preserves separate application
dependencies and keeps future packages opt-in. Other Cargo commands that use
the default members also select both packages. Use `-p` to select one.

## Verification

Check Cargo's reported binary artifacts for debug and release builds.
Have CI verify both executable paths after the default release build.
