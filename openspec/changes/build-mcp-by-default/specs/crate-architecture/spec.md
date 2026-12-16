## MODIFIED Requirements

### Requirement: Build the CLI application by default
The workspace SHALL select `open-sdbl-cli` and `open-sdbl-mcp` as its default
Cargo members. A root build SHALL produce both executables while preserving
explicit package and whole-workspace selection.

#### Scenario: Default debug build
- **WHEN** a user runs `cargo build` from the repository root
- **THEN** Cargo produces `target/debug/open-sdbl` and `target/debug/open-sdbl-mcp`

#### Scenario: Default release build
- **WHEN** a user runs `cargo build --release` from the repository root
- **THEN** Cargo produces `target/release/open-sdbl` and `target/release/open-sdbl-mcp`

#### Scenario: Explicit library-only build
- **WHEN** a user runs `cargo build --release --package open-sdbl`
- **THEN** Cargo builds the dependency-free library without either application

#### Scenario: Explicit application build
- **WHEN** a user selects only `open-sdbl-cli` or `open-sdbl-mcp` with `-p`
- **THEN** Cargo builds the selected application without requiring the other

#### Scenario: Explicit whole-workspace build
- **WHEN** a user runs `cargo build --release --workspace`
- **THEN** Cargo builds all workspace packages including both applications
