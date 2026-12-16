# crate-architecture Specification

## Purpose
Define the Cargo workspace boundary that keeps deterministic SDBL and metadata
logic reusable while isolating command-line and database I/O in application
crates.

## Requirements

### Requirement: Separate the reusable library from CLI applications
The repository SHALL expose `open-sdbl` as a library-only Cargo package,
SHALL expose the database layer as a second library-only Cargo package
`open-sdbl-db`, and SHALL place the `open-sdbl` executable in a separate
`open-sdbl-cli` workspace package. Database and network I/O SHALL be owned
by `open-sdbl-db`; process, environment, terminal, and filesystem I/O SHALL
be owned by the CLI package. Neither belongs to the core library.

#### Scenario: Core-only dependency
- **WHEN** another Rust package depends on `open-sdbl`
- **THEN** it receives query-generation and decoding APIs without a binary
  target, async runtime, PostgreSQL client, or TDS client dependency

#### Scenario: Database-layer dependency
- **WHEN** another Rust package depends on `open-sdbl-db`
- **THEN** it can connect to a base, read its metadata, read the rights of
  roles and derive the restrictions of a user without depending on the CLI
  package and without the CLI writing anything to a terminal

#### Scenario: CLI build
- **WHEN** a user builds package `open-sdbl-cli`
- **THEN** Cargo produces an executable named `open-sdbl` containing the `lex`,
  `metadata postgres`, `metadata mssql`, `console postgres`, and `console
  mssql` commands

### Requirement: Keep deterministic metadata work in the core
The I/O-free `open-sdbl` core SHALL generate fixed PostgreSQL and SQL Server
acquisition queries and decode, resolve and compile caller-supplied DBNames,
Config, SchemaStorage, live-catalog records and SDBL. Immutable `QueryCompiler<B>`
SHALL bind a separate backend value to a shared functional core. Former
database-named free functions SHALL NOT be public.

#### Scenario: Per-compilation options
- **WHEN** a caller supplies presentation plans or named parameter values
- **THEN** one `CompileOptions` carries them to `QueryCompiler::compile_with` or
  `Prepared::compile_with`. Existing `compile`, `compile_with_presentations` and
  `Prepared::compile` retain their default-options equivalences.

#### Scenario: Temporary-table state across preparations
- **WHEN** a caller maintains temporary tables
- **THEN** one public `TempTablesManager` holds only compiled text and column
  metadata without I/O. `QueryCompiler::compile_batch` and
  `Prepared::compile_batch` take `&mut`; `QueryCompiler::prepare_with` takes `&`.

#### Scenario: Caller-provided resources
- **WHEN** an application supplies metadata blobs and typed live-catalog rows
- **THEN** the library resolves the metadata without reading environment
  variables, files, sockets, standard streams, or child processes

#### Scenario: PostgreSQL compiler
- **WHEN** an application constructs `QueryCompiler` from a metadata snapshot
  and `PostgresBackend`
- **THEN** the compiler can compile, prepare, and build deferred presentation
  lookups without provider runtime state

#### Scenario: MSSQL compiler
- **WHEN** an application constructs `QueryCompiler` with
  `MsSqlBackend::new(year_offset)` optionally followed by
  `with_dialect_level(level)`
- **THEN** the compiler consistently applies that immutable year offset and
  dialect level to compilation, preparation, and presentation lookup
  operations

#### Scenario: Single public compilation model
- **WHEN** an application compiles or prepares a query for either backend
- **THEN** it uses `QueryCompiler<B>` rather than a parallel set of legacy free
  functions

#### Scenario: Query inspection
- **WHEN** an application prepares a query with `QueryCompiler`
- **THEN** it can inspect the presentation request before supplying plans and
  compiling them

#### Scenario: MSSQL query inspection
- **WHEN** an application prepares a query with `QueryCompiler` bound to
  `MsSqlBackend`
- **THEN** it can inspect the presentation request before supplying plans and
  compiling them

#### Scenario: Compilation options
- **WHEN** an application builds `CompileOptions::new().presentations(&plans).parameters(&params)`
  and calls `compile_with`
- **THEN** the compiler applies both inputs, and calling `compile` on the
  same source without parameters yields the same SQL when the source has no
  parameters

#### Scenario: Batch compilation with a manager
- **WHEN** an application creates `TempTablesManager::new()`, calls
  `compile_batch` on a batch that places a table, and then `compile_batch`
  on a query reading it
- **THEN** the second call succeeds with the definition emitted as a CTE,
  and neither call touches the file system, environment, or network

### Requirement: Keep presentation policy outside the core crate
The core package SHALL define deterministic ID-only presentation requests,
validate structured plans, and generate SQL without adding production
dependencies. `QueryCompiler<B>` and its PostgreSQL/MSSQL backend values SHALL
remain immutable and perform no I/O. Application callback execution, async
coordination, and Moka caching SHALL belong to `open-sdbl-cli`. Both packages
SHALL use Rust Edition 2024 and declare an Edition-compatible MSRV.

#### Scenario: Core dependency graph
- **WHEN** another project builds only `open-sdbl`
- **THEN** no async runtime, PostgreSQL client, MSSQL client, or Moka cache
  dependency is compiled for the core package

#### Scenario: Provider object purity
- **WHEN** a generic compiler method is invoked repeatedly with equal source,
  snapshot, plans, and provider configuration
- **THEN** it produces equal results without mutating the facade or opening a
  connection

#### Scenario: Workspace edition
- **WHEN** Cargo reads either workspace package manifest
- **THEN** the package declares `edition = "2024"` and `rust-version` is at
  least 1.85

### Requirement: Build the CLI application by default
The workspace SHALL select `open-sdbl-cli` as its default Cargo member. A Cargo
build invoked from the repository root without `--package` or `--workspace`
SHALL build the CLI application and its `open-sdbl` library dependency while
preserving explicit library-only and whole-workspace build selection.

#### Scenario: Default release build
- **WHEN** a user runs `cargo build --release` from a clean repository checkout
- **THEN** Cargo produces the `target/release/open-sdbl` executable

#### Scenario: Explicit library-only build
- **WHEN** a user runs `cargo build --release --package open-sdbl`
- **THEN** Cargo builds the dependency-free library without requiring the CLI
  application target

#### Scenario: Explicit whole-workspace build
- **WHEN** a user runs `cargo build --release --workspace`
- **THEN** Cargo builds both workspace packages and produces the CLI executable

### Requirement: Expose one sealed backend abstraction
Query compilation SHALL be reachable through a sealed backend trait
implemented by the PostgreSQL and MSSQL backend values, so applications can
write backend-generic code against `QueryCompiler<B>` and a single generic
prepared-query type, without the crate committing to open extension.

#### Scenario: Backend-generic application code
- **WHEN** an application writes one function generic over the backend
  trait and calls it with the PostgreSQL and the MSSQL backend
- **THEN** both calls compile queries through the same generic API surface

#### Scenario: Sealed extension point
- **WHEN** an external crate attempts to implement the backend trait for
  its own type
- **THEN** the implementation is rejected at compile time

### Requirement: Keep source modules bounded
The query-compilation implementation SHALL be organized into focused
submodules (diagnostics, AST, parser, dialect, metadata resolution, code
generation) rather than one monolithic module, and shared compilation logic
SHALL exist exactly once regardless of how many sources a query joins.

#### Scenario: Single- and multi-source queries share logic
- **WHEN** the same dereference expression is compiled in a single-source
  query and in a JOIN query
- **THEN** both paths execute the same resolution and join-planning code
  and produce consistent SQL

### Requirement: Publish the workspace under MIT with aligned versions
Every package SHALL declare `license = "MIT"`; the repository SHALL ship the MIT
text naming its copyright holder. The two publishable libraries (`open-sdbl` and
`open-sdbl-db`) and `open-sdbl-cli` SHALL share a semantic version identifying the
CLI’s library contract. Publishable packages SHALL include that version alongside
paths to workspace dependencies so registry consumers can use them. The CLI and
fuzz binaries SHALL declare `publish = false`.

#### Scenario: Consistent manifests
- **WHEN** the manifests of the core library, the database library, the CLI,
  and the fuzz workspace are inspected
- **THEN** each declares the MIT license and the three workspace packages
  declare the same version

#### Scenario: Breaking library change
- **WHEN** a release changes the public API of `open-sdbl` incompatibly
- **THEN** the shared version number is raised in every package before the
  release is tagged

#### Scenario: The database library may be published
- **WHEN** the manifest of `open-sdbl-db` is inspected
- **THEN** it declares no `publish = false`, and its dependency on
  `open-sdbl` names the shared version as well as the path, so the package
  can be packaged once `open-sdbl` is in the registry it names

#### Scenario: The application stays unpublished
- **WHEN** `cargo publish -p open-sdbl-cli` is attempted
- **THEN** Cargo refuses, because the application declares `publish = false`

### Requirement: Keep CLI tests aligned with module ownership
Tests for provider, argument, credential, network, output, progress, and
pipeline behavior SHALL live beside the production module that owns that
behavior, while the binary root SHALL retain only orchestration-level tests.

#### Scenario: Locate a CLI behavior test
- **WHEN** a maintainer changes behavior owned by a focused CLI module
- **THEN** its unit tests are discoverable in that module without depending on
  private imports collected by the binary root

### Requirement: Keep the CLI binary root an entry point
The binary root of `open-sdbl-cli` SHALL contain the process entry point
and the module declarations only: parsing the command line, starting the
runtime, and reporting the exit status. Connecting to a database, reading
metadata, running a command and holding shared limits SHALL live in
modules of their own.

No module of the CLI SHALL import an item from the binary root: a shared
constant belongs to the module that owns it, so that the database layer
does not depend on the binary that drives it.

#### Scenario: Locate the session facade
- **WHEN** a maintainer looks for the code that connects to a provider and
  reads its metadata
- **THEN** it is found in the session module, not in the binary root

#### Scenario: Shared limit
- **WHEN** the database layer needs the connection timeout
- **THEN** it imports it from the module that owns the limits, not from
  the crate root

### Requirement: Carry one CLI feature per module
Each `open-sdbl-cli` module SHALL own one feature. The console SHALL separate its
read-execute loop, completion, statement preparation, deferred presentations, meta
commands, table rendering, metadata description and terminal handling. Each
provider SHALL separate session driving, metadata reading and value decoding. Unit
tests SHALL live in `src/tests/`, one file per covered module.

#### Scenario: Change the table rendering
- **WHEN** a maintainer changes how a result table is printed
- **THEN** the change touches the rendering module alone, not the module
  that talks to the database

#### Scenario: Locate the tests of a module
- **WHEN** a maintainer looks for the unit tests of a CLI module
- **THEN** they are found in `src/tests/` under that module's name, and the
  implementation file contains no test code

#### Scenario: Decode a provider value
- **WHEN** a maintainer changes how a provider value becomes a `Cell`
- **THEN** the change touches that provider's decoding module, which needs
  no connection to be read or tested

### Requirement: Publish the release build as CI artifacts
A continuous-integration run SHALL leave its release build behind: an
archive of the commit's sources and the CLI executable built for
`x86_64-pc-windows-msvc`, both published as artifacts of that run and
named after the version the manifests declare.

The source archive SHALL contain what the repository tracks at that
commit, without build output, and SHALL unpack into a directory named
after the version.

#### Scenario: Take the sources of a run
- **WHEN** a maintainer opens a finished CI run
- **THEN** a `.tar.gz` of the sources is attached, unpacking into a
  version-named directory

#### Scenario: Take the Windows executable
- **WHEN** the same run is opened
- **THEN** the CLI executable built for Windows MSVC is attached, so trying
  it needs no local Rust toolchain

### Requirement: Own the database layer in a library package
`open-sdbl-db` SHALL own PostgreSQL and SQL Server connections, read-only
transactions, metadata acquisition/decoding, SOCKS5, result-cell decoding, users,
role rights, restriction expansion and storage, the Standard Subsystems Library
session-parameter cache and the extension index. Items applications need SHALL be
public and documented in English.

#### Scenario: Exhaustive provider handling
- **WHEN** an application matches a public database enum
- **THEN** extensible enums are `#[non_exhaustive]`. The closed two-provider enum
  is exhaustive so adding a provider causes a compile error wherever handling is
  required.

#### Scenario: Read the restrictions of a user
- **WHEN** an application connects with `DatabaseSession::connect`, reads
  the metadata, and asks for the restrictions of a named user
- **THEN** it receives the same expanded restriction texts the console
  shows, without linking the CLI package

#### Scenario: Documented surface
- **WHEN** `cargo doc --workspace --no-deps` runs with `RUSTDOCFLAGS="-D warnings"`
- **THEN** it completes without warnings, so every public item of the
  database package carries documentation

### Requirement: Keep terminal and command-line policy out of the database package
`open-sdbl-db` SHALL return results and resolution reports to the caller, use a
progress trait with no-op defaults, and leave command lines, environment and
password files to the CLI. The CLI SHALL populate plain library connection
descriptions and credential carriers. The existing two stderr `warning:` lines for
skipped Config resources remain the exception to silent library output.

#### Scenario: Acquire metadata without a terminal
- **WHEN** an application acquires metadata through the database package
- **THEN** it receives the snapshot, the storage layout and the resolution
  report as values, and the package prints none of them

#### Scenario: Silent progress
- **WHEN** an application passes a progress reporter that overrides no method
- **THEN** metadata acquisition runs to completion with no progress output

#### Scenario: Credentials supplied by the caller
- **WHEN** the CLI reads `PGPASSWORD`, `MSSQL_PASSWORD`, `SOCKS5_PASSWORD`
  and `~/.pgpass`
- **THEN** it hands the database package a credential value holding the
  secrets in zeroized memory, and the package reads no environment variable
  of its own

### Requirement: Carry the shared limits in one value
The time and size limits the database layer applies — the connection
timeout, the per-call query timeout, the PostgreSQL close timeout and the
Config decoding batch size — SHALL be fields of one public `Limits` value
whose `Default` implementation yields the values the console used before
the extraction. A session SHALL apply the limits it was opened with.

#### Scenario: Default limits
- **WHEN** the CLI opens a session without naming limits
- **THEN** the connection timeout is 10 seconds, one server call may run for
  120 seconds, the PostgreSQL driver is given 5 seconds to wind down, and
  Config resources are decoded 256 per round trip

#### Scenario: Caller-chosen limits
- **WHEN** an application opens a session with a shorter query timeout
- **THEN** a server call that exceeds it fails with the timeout error naming
  that duration

### Requirement: Deliver a query result one row at a time
A database session SHALL offer a way to read a result row by row: each row
is decoded on its own and handed to the caller before the next is read
from the server. The caller SHALL be able to answer each row with
"continue" or "stop", and a "stop" SHALL end the read at once.

After a stop the session SHALL NOT read, decode, or allocate the rows that
follow. The row-collecting form of a query SHALL be defined in terms of
this one and SHALL keep the signature and the behaviour it has today.

#### Scenario: Stop after the rows the caller wanted
- **WHEN** a caller reads a result of many rows and stops after the first
  ten
- **THEN** exactly ten rows are decoded, and the source is not read past
  the point the caller stopped at

#### Scenario: Read to the end
- **WHEN** a caller answers "continue" to every row
- **THEN** it sees every row of the result, in the order the server sent
  them

#### Scenario: Failure of a row
- **WHEN** decoding a row fails, or the caller answers with an error
- **THEN** the read ends with that error and the transaction is ended the
  way a failed query ends it

#### Scenario: The collecting form is unchanged
- **WHEN** an application calls the row-collecting query
- **THEN** it receives the same rows, the same errors, and the same
  transaction behaviour as before

### Requirement: End a SQL Server statement by stopping the read
SQL Server is given no server-side execution limit by this crate —
`SET LOCK_TIMEOUT` bounds lock waiting only — so a statement that runs too
long cannot be ended by waiting. Stopping a streaming read on a SQL Server
session SHALL therefore drop the connection that carries the statement
rather than drain it, which ends the statement on the server. The session
SHALL report itself unusable afterwards, so that a caller reconnects
instead of sending on a stream left between protocol messages.

#### Scenario: Stopping ends the statement
- **WHEN** a caller stops a streaming read of a SQL Server result early
- **THEN** the connection carrying the statement is dropped and the
  session reports that it is no longer usable

#### Scenario: PostgreSQL keeps its session
- **WHEN** a caller stops a streaming read of a PostgreSQL result early
- **THEN** the transaction is ended and the session stays usable, because
  the server already bounds the statement by `statement_timeout`

### Requirement: Acquire a whole configuration in one read
One database session operation SHALL return the resolved snapshot, resolution
report, storage layout, all `Config` resources and each extension’s resources. It
SHALL retain the resources resolution decoded in the existing read-only
transaction, using the same `MetadataSource`, acquisition pipeline, part assembly
and decoding. The package root SHALL re-export the operation, result and
acquired-extension type.

#### Scenario: Concurrent changes during acquisition
- **WHEN** a writer commits between statements of the `READ COMMITTED` acquisition
- **THEN** each statement sees commits as of its start. Documentation explains
  that reusing acquired resources avoids a second read after the transaction and
  does not guarantee atomic acquisition or one state of the base.

#### Scenario: Configuration fingerprint coverage
- **WHEN** a caller compares CONFIG_FINGERPRINT across acquisitions
- **THEN** only bare GUID, .1c, .9 and .7 `Config` rows contribute. Documentation
  excludes other `Config` rows, ConfigCAS, _ExtensionsInfo and
  _ExtensionsRestruct. Equal fingerprints do not establish that whole or selected
  acquisitions, extensions or the resolved snapshot stayed unchanged.

#### Scenario: Failure and retained bytes
- **WHEN** a whole-configuration acquisition ends
- **THEN** only complete success returns a result. Any failure takes the
  provider’s existing rollback path and returns the error without partial results.
  The resource type documents compressed, unmodified storage bytes; multiple
  holders, including extensions sharing a resource, share bytes read once.

#### Scenario: Metadata and resources come from one read
- **WHEN** the operation runs against a base
- **THEN** it answers the same snapshot and the same report the metadata
  read answers, together with the resources those were resolved from,
  without reading `Config` a second time

#### Scenario: A base written to during the read
- **WHEN** a consumer needs to know whether the configuration moved while
  it was being read
- **THEN** the documentation explains READ COMMITTED and the limited
  metadata-Config fingerprint boundary, without promising whole-acquisition
  freshness or atomicity

#### Scenario: A resource the metadata read ignores
- **WHEN** the `Config` table carries a resource the acquisition filter
  rejects
- **THEN** the answered resources include it, and the snapshot is
  unchanged by it

#### Scenario: A failure part way through
- **WHEN** reading one resource fails
- **THEN** the transaction is rolled back, the error is answered, and no
  configuration is answered

#### Scenario: Excluded resource or extension changes
- **WHEN** only an ineligible Config resource or extension data changes
- **THEN** the documentation permits CONFIG_FINGERPRINT to remain equal
  and does not claim the whole configuration stayed unchanged

### Requirement: Keep each acquired extension apart
Each extension the operation answers SHALL carry its identity, its name,
whether the base applies it, the order the platform applies it in, and
its own resources. Resources SHALL be attributed to an extension through
that extension's own root index, so that two extensions naming the same
resource keep two entries rather than one shared entry. The answered
order SHALL be the platform's application order, so that a consumer can
apply the active extensions in it.

#### Scenario: Two extensions
- **WHEN** a base carries two extensions
- **THEN** each is answered with its own identity, name, order and
  resource list

#### Scenario: A name both extensions use
- **WHEN** both extensions name a resource identically
- **THEN** each keeps its own entry under that name and neither list
  gains the other's

#### Scenario: An extension the base does not apply
- **WHEN** an extension is present but not active
- **THEN** it is answered with its resources and marked inactive, so that
  a consumer can skip it

#### Scenario: An extension whose record is not understood
- **WHEN** the record of an extension does not carry the applicability
  flag where it was measured
- **THEN** the extension is answered with its activity unknown rather
  than guessed, so that a consumer cannot silently skip one the base
  applies

### Requirement: Bound what a whole-configuration read retains
The limits a session works under SHALL carry a ceiling on how many
`Config` resources a whole-configuration read may retain and on how many
compressed bytes it may hold. The read SHALL check the totals the server
reports against those ceilings before it reads a row, and SHALL check
again as it assembles, because the totals are a statement of their own
and the table may have grown since. Exceeding either SHALL be a typed
error naming the ceiling, not an exhausted process.

#### Scenario: A base larger than the ceiling
- **WHEN** the totals statement reports more resources or more bytes than
  the limits allow
- **THEN** the read fails with a typed error naming the ceiling before it
  reads the first resource row

#### Scenario: A table that grew after the totals
- **WHEN** the rows read exceed the ceiling although the totals did not
- **THEN** the read fails with the same typed error instead of retaining
  them

### Requirement: Keep the metadata read cheap
The existing metadata read SHALL keep its signature, its result and its
cost. It SHALL NOT begin to answer the resources of the configuration and
SHALL NOT be required to hold them: it SHALL keep streaming the filtered
`Config` resources and discarding each after decoding. Sharing the
acquisition pipeline with the whole-configuration read SHALL NOT change
what it reads or what it retains.

#### Scenario: Reading only the metadata
- **WHEN** an application asks for the metadata of a base
- **THEN** the same statements run as before, the whole-table statement
  does not, and no resource is retained after it is decoded

### Requirement: Drive one session from synchronous code
The `open-sdbl-db` root SHALL export `Send` `BlockingDatabaseSession`, owning one
single-threaded Tokio runtime and one connection. Blocking `connect`,
`configuration`, `metadata`, `query`, `query_each` and `close` SHALL drive the
matching `DatabaseSession` methods, without their own statements, provider types
or decoders. Limits, timeouts, diagnostics, poisoning and provider behavior SHALL
match the async session. The type is independent of consumers, languages, session
parameters and the CLI.

#### Scenario: Blocking session lifetime and context
- **WHEN** independent blocking sessions are open
- **THEN** closing one removes its session and leaves the others usable. After
  successful or failed `close`, every operation including `close` returns
  `DbError::SessionClosed`. On a thread already driving Tokio, an operation
  returns `DbError::AsyncContext` without panicking.

#### Scenario: Same answer both ways
- **WHEN** the same artificial provider answers a configuration read, a
  query and a failing query once through the asynchronous path and once
  through the blocking driver
- **THEN** the results are equal and the errors are the same error

#### Scenario: Two sessions
- **WHEN** two blocking sessions are opened and the first is closed
- **THEN** they were two connections, and the second still answers

#### Scenario: A call after close
- **WHEN** any operation, or `close` again, is called after `close`
- **THEN** it answers `DbError::SessionClosed` and does not panic

#### Scenario: Called from asynchronous code
- **WHEN** a blocking operation is called from inside a Tokio runtime
- **THEN** it answers `DbError::AsyncContext` and does not panic

#### Scenario: No second SQL path
- **WHEN** the blocking module is inspected
- **THEN** it names no statement, no provider session and no driver type

### Requirement: Build credentials from owned strings
`Credentials` SHALL accept owned `Option<String>` PostgreSQL, SQL Server and
SOCKS5 secrets; `EnvironmentSecret` SHALL accept one owned `Option<String>`. Both
SHALL move strings into zeroized memory without exposing the zeroizing crate to
callers. `Debug` output and package errors SHALL exclude secrets.
`DatabaseConnection` SHALL carry none.

#### Scenario: A caller without zeroize
- **WHEN** a caller builds credentials from `Some(String)` and `None`
- **THEN** the PostgreSQL secret is present, the absent ones are missing,
  and the caller's code names no type of the zeroizing crate

#### Scenario: A password in a debug print
- **WHEN** credentials holding a password are formatted with `{:?}`
- **THEN** the output names which secrets are present and does not
  contain the password

#### Scenario: A password and a refused connection
- **WHEN** a blocking session connects with a password to a port nothing
  listens on
- **THEN** it answers a connection error whose text and debug form do not
  contain the password

### Requirement: Describe each acquired extension
Each acquired extension SHALL include identity, name, activity, order, resources,
version, root content hash, safe mode, distributed-base use, scope, declared
classes and objects, and complete descriptor headers with adopted-object links.
Both providers SHALL return the same row type and share subsequent processing.
Unreliably decoded optional facts SHALL be `None`.

#### Scenario: Optional extension facts
- **WHEN** the version is absent, safe mode unsupported, distributed-base or scope
  columns absent, or the configuration root missing or unmeasured
- **THEN** the corresponding option is `None`. Adopted-object links come only from
  the object’s own header, never its `ConfigCAS` filename. A nil link stays
  absent; an unmeasured tail leaves belonging and link unknown.

#### Scenario: Complete extension headers
- **WHEN** the caller requests the optional header list
- **THEN** `Some` requires a known catalog, successful bounded inflation and
  parsing of every bare-ID description in the root index, and a header for each
  catalog object from its own named resource. Otherwise the list is `None`.
  Suffixed resources do not affect completeness, and completeness adds no inferred
  data.

#### Scenario: An applied and a not-applied extension
- **WHEN** a base carries one extension it applies and one it does not
- **THEN** both are answered with identity, order, activity `Some(true)`
  and `Some(false)`, and their own content hash

#### Scenario: An adopted catalog
- **WHEN** an extension adopts a catalog of the main configuration by
  identifier
- **THEN** its object list carries that catalog as adopted, with the
  identifier of the main-configuration catalog as its link

#### Scenario: An object of the extension's own
- **WHEN** an extension declares a catalog of its own
- **THEN** that object is answered as own, without a link

#### Scenario: A configuration root that is not understood
- **WHEN** the configuration root resource of an extension does not have
  the measured shape
- **THEN** the extension is answered with no catalog rather than a partial
  one and no object headers, since there is nothing to check them
  against, and everything else as before

#### Scenario: Safe mode
- **WHEN** an extension is read in the measured complete runtime-property record shape
- **THEN** safe mode is the decoded Boolean

#### Scenario: Unsupported safe mode record
- **WHEN** the extension's runtime-property record is truncated or unsupported
- **THEN** safe mode is unknown

#### Scenario: A base without the new columns
- **WHEN** `_ExtensionsInfo` has neither `_ExtensionScope` nor
  `_UsedInDistributedInfoBase`
- **THEN** the extensions are read, with scope and distributed-base use
  unknown

#### Scenario: Every description decoded
- **WHEN** every description resource of an extension decodes and every
  declared object has its header
- **THEN** the object headers are answered, all of them

#### Scenario: A damaged description
- **WHEN** one description resource of an extension does not inflate or
  does not parse
- **THEN** the object headers are unknown, rather than answered without
  that resource's headers

#### Scenario: A declared object without a header
- **WHEN** the catalog declares an object whose own resource carries no
  header for it
- **THEN** the object headers are unknown

#### Scenario: A damaged resource that is no description
- **WHEN** a resource whose name carries a suffix, such as a module, does
  not decode
- **THEN** the object headers are answered as if it were intact

### Requirement: Acquire selected configuration resources
The database crate SHALL let callers select Config resources after inspecting the
`root` and its named configuration descriptor, retaining both. It SHALL decode all
resources required for resolution and discard unselected ones after decoding.
Selected reads SHALL preserve resolved metadata, extension information, rollback
and whole-read per-store retention limits. Whole and metadata-only reads retain
their contracts.

#### Scenario: Consumer selects code and object resources
- **WHEN** the consumer selects names from the configuration descriptor and excludes form assets
- **THEN** the answer includes both bootstrap resources and every selected resource, resolves the same metadata, and retains no excluded form asset

#### Scenario: Selection fails
- **WHEN** a bootstrap resource is absent or the selector rejects it
- **THEN** acquisition fails and rolls back the read-only transaction

### Requirement: Read access through a blocking session
A blocking session SHALL offer user and role-right reads through the existing asynchronous access functions on its owned database session and runtime. It SHALL create no extra connection or independent SQL path.

#### Scenario: Closed or asynchronous context
- **WHEN** an access read is called on a closed blocking session, including inside an asynchronous runtime
- **THEN** it answers `SessionClosed`
- **WHEN** the same read is called on an open blocking session inside an asynchronous runtime
- **THEN** it answers `AsyncContext` and leaves the session open

### Requirement: Answer measured native extension runtime properties
Acquired extensions SHALL carry the native platform hash sum separately from the existing hexadecimal content hash, the decoded safe-mode Boolean, the security profile name and a typed known scope alongside the raw scope code. Known empty profile names SHALL remain distinguishable from unknown profiles. Unknown, truncated or structurally unsupported mode/profile records SHALL return unknown values rather than guessed defaults. Counted profile strings SHALL NOT be treated as extension versions.

#### Scenario: Safe mode is explicitly disabled
- **WHEN** a complete measured record encodes safe mode false and no profile
- **THEN** its mode is false and its known profile name is empty

#### Scenario: A named security profile
- **WHEN** a complete measured record carries a security profile name
- **THEN** the profile string is preserved separately from the mode Boolean and version

#### Scenario: The native generation hash
- **WHEN** a record is in the measured native generation-key shape
- **THEN** the platform hash sum uses the measured Base64 generation key representation, independently of the hex CAS content hash

#### Scenario: The measured InfoBase scope
- **WHEN** the raw scope code is 1
- **THEN** its known scope is InfoBase

#### Scenario: An unmeasured scope
- **WHEN** the raw scope code has not been mapped on the native platform
- **THEN** its raw value remains available and its typed scope is unknown

#### Scenario: A malformed property record
- **WHEN** a mode/profile field or the record's structural walk is incomplete or unsupported
- **THEN** mode and profile are unknown

### Requirement: Distinguish a known runtime version from an unknown record
Acquired extensions SHALL provide an authoritative runtime version separately from legacy partial decoding. A complete measured record with an absent version SHALL return a known empty string. Unsupported or incomplete records SHALL return an unknown value.

#### Scenario: No configured version
- **WHEN** a complete measured record contains the native absent-version marker
- **THEN** its runtime version is known and empty

#### Scenario: Unsupported record
- **WHEN** the runtime record is incomplete or unsupported
- **THEN** its runtime version is unknown even if legacy decoding found a printable field

#### Scenario: Configured version
- **WHEN** a complete measured record carries a version string
- **THEN** that string is preserved as its runtime version

### Requirement: Decode measured legacy extension object headers
Extension object acquisition SHALL recognize version 1 header UUID and name shapes confirmed by native XML export. For a tail with a valid pair count and complete property identifier and tag pairs, belonging SHALL be decoded as Own for `0` and Adopted for `1`. A modified-property identifier SHALL NOT be reported as an adoption target. Existing whole-or-unknown object-list completeness SHALL remain unchanged.

#### Scenario: Native legacy own object
- **WHEN** a descriptor uses the measured version 1 header with an Own tail and either zero property pairs or one complete property pair
- **THEN** its UUID, name and Own belonging are decoded and its target link is absent

#### Scenario: Native legacy adopted object
- **WHEN** a descriptor uses the measured legacy header and Adopted tail
- **THEN** its own UUID, name and Adopted belonging are decoded without an inferred target link

#### Scenario: Unsupported legacy tail
- **WHEN** a recognized legacy identity and name have an unknown belonging code, a mismatched count, or an incomplete or invalid property pair
- **THEN** the identity and name remain available but belonging and target link remain unknown

#### Scenario: Missing own header
- **WHEN** any catalog object still lacks its own decoded header
- **THEN** the acquired object list remains unknown rather than partial

### Requirement: Acquire a measured extension purpose
Acquired extensions SHALL expose an optional typed ConfigurationExtensionPurpose with Patch, Customization and AddOn variants. Purpose SHALL come only from native-measured extension data through the shared acquisition decoder. It SHALL remain independent of extension name, activation, scope and version. Acquisition SHALL remain read-only and SHALL NOT add per-BSL-session reads or external dependencies.

#### Scenario: Three measured purposes
- **WHEN** acquisition reads complete native-measured Patch, Customization or AddOn data
- **THEN** it exposes the corresponding typed purpose on either supported SQL provider

#### Scenario: Unknown or damaged data
- **WHEN** the purpose source is unavailable, unsupported, unknown or malformed
- **THEN** purpose is None and unrelated reliably acquired fields remain available

#### Scenario: Other properties change
- **WHEN** an extension name, activation, scope or version changes without changing purpose
- **THEN** its acquired purpose remains unchanged

#### Scenario: Extension compatibility 8.3.10
- **WHEN** either native-measured configuration header profile carries extension compatibility 8.3.10 and a valid purpose code
- **THEN** acquisition exposes the same typed purpose as the native XML export

### Requirement: Bootstrap configuration without resolving metadata
Asynchronous and blocking database sessions SHALL provide bootstrap acquisition containing storage layout, root and caller-selected configuration descriptor resources, and the raw extension catalog. Bootstrap SHALL NOT read other Config resources, ConfigCAS bodies, DBNames, SchemaStorage or live-table catalogs, and SHALL NOT construct a MetadataSnapshot. Existing selector callbacks SHALL determine the descriptor from root and inspect the descriptor.

#### Scenario: Discover a configuration
- **WHEN** bootstrap succeeds
- **THEN** it returns exactly root, descriptor, layout and extension catalog without a full metadata read

### Requirement: Read explicitly addressed configuration resources
Both session forms SHALL select requested Config names and typed ConfigCAS keys
with SQL predicates before collection, deduplicating in first-request order. Empty
requests SHALL issue no resource query. Missing resources or noncontiguous parts
SHALL fail the whole call. Compressed-byte and resource-count limits SHALL apply
to each collection, including multipart accumulation before assembly.

#### Scenario: Read two resources and then one more
- **WHEN** a session reads two named resources and later another resource
- **THEN** each query addresses only that call's names and reuses the known storage layout

#### Scenario: Missing part or resource
- **WHEN** any requested resource is missing or its part sequence skips a part
- **THEN** the call fails and does not return a shortened result

#### Scenario: Empty or repeated requests
- **WHEN** a request is empty or contains repeated names
- **THEN** empty requests read no resource table and repeated names produce one result per distinct name in request order

#### Scenario: Limits before assembly completes
- **WHEN** incoming parts exceed the configured compressed-byte limit
- **THEN** the read fails before appending those parts to an assembled resource

### Requirement: Preserve session lifecycle for indexed reads
Indexed operations SHALL reuse the owning connection, cache detected layout, use existing read-only transaction cleanup, limits and timeouts, and preserve SQL Server poisoning and blocking closed-session/async-context diagnostics. Reads SHALL NOT promise an atomic snapshot across calls or compute a fingerprint per session.

#### Scenario: Closed blocking session
- **WHEN** an indexed operation is called after close, including inside an asynchronous runtime
- **THEN** it reports SessionClosed before checking asynchronous context

#### Scenario: Repeated addressed reads
- **WHEN** bootstrap is followed by addressed reads
- **THEN** they use the same connection without probing layout again

### Requirement: Acquire reusable physical metadata inputs
Asynchronous and blocking sessions SHALL provide DBNames, SchemaStorage and live catalog discovery with the detected layout without reading Config, ConfigCAS or constructing logical object details. The returned inputs SHALL be reusable by pure resolution without further SQL.

#### Scenario: Repeated hydration
- **WHEN** a caller acquires physical inputs once and resolves two explicitly supplied resource sets
- **THEN** DBNames, SchemaStorage and live catalog are read once and neither resolution performs database I/O

### Requirement: Resolve explicitly supplied resources only
The SDK SHALL build a MetadataSnapshot and ResolutionReport from explicitly supplied Config resources, explicit extension structures and reusable physical inputs. It SHALL reuse existing resource decoders and resolver, project physical inputs to the reached objects and their tables/fields, and SHALL NOT fetch additional Config or ConfigCAS resources. Missing related settings SHALL remain unknown or diagnosed, never guessed defaults. Separator flags SHALL survive projection.

#### Scenario: One reached object
- **WHEN** explicit resources describe one object in a larger physical index
- **THEN** its supported query mappings agree with whole resolution and unrelated logical objects are not materialized

#### Scenario: Missing separator descriptor
- **WHEN** a selected table contains a known separator whose settings resource was not supplied
- **THEN** resolution fails with machine-readable missing descriptor GUIDs before returning a usable snapshot rather than silently disabling separation

#### Scenario: Explicit extension structure
- **WHEN** callers supply extension DBNames, schema and descriptors
- **THEN** the selected metadata preserves their supported physical mappings without acquiring extension bodies

#### Scenario: Missing bound parameter descriptor
- **WHEN** supplied separator settings reference an unacquired parameter descriptor
- **THEN** the helper reports that parameter GUID as a missing dependency rather than substituting a fallback parameter name

### Requirement: Discover resource names and headers without logical detail decoding
Both session forms SHALL provide a bounded deterministic list of physical Config resource names without reading BinaryData. A bounded header decoder SHALL expose measured declaration identities and localized presentation facts without constructing detailed descriptors or attributes. It SHALL reuse established header identity rules and reject malformed data.

#### Scenario: Missing module slot
- **WHEN** a configuration object has no manager or object-module slot in the filename index
- **THEN** discovery does not require an attempted body read to learn that it is absent

#### Scenario: Header discovery
- **WHEN** a supported descriptor contains nested attributes
- **THEN** header discovery returns the same own identity and name as full decoding without materializing the attributes

### Requirement: Preserve identities and access caches during hydration
Objects and fields SHALL retain their GUID-based identities across growing or reordered metadata subsets. A role-only AccessStore SHALL retain loaded users and rights when used with later query snapshots without reset. Prepared query fingerprint checks SHALL remain enforced across snapshot changes.

#### Scenario: Grow a query subset
- **WHEN** one access store is used with two query snapshots whose object order and extent differ
- **THEN** the same GUID has the same object/field identity and the same loaded role right is evaluated without losing cached users or rights

### Requirement: Discover measured generated types and section identities
Bounded Config header discovery SHALL expose supported measured reference/object generated type identities and tabular-section/enum-value GUID/name identities with existing localized synonyms and measured business-process route-point reference types and recognized member GUIDs without constructing detailed attribute descriptors. Unknown forms SHALL remain distinct from measured absence.

#### Scenario: Native header parity
- **WHEN** supported demo, buh or unf descriptors are projected lightly
- **THEN** generated identities and section membership agree with the detailed measured decoder

#### Scenario: Immutable declaration presentations
- **WHEN** a consumer registers immutable enum members and business-process type aliases
- **THEN** lightweight discovery preserves measured own/member synonyms and the measured route-point reference type without decoding attribute details

#### Scenario: Resolve a dependency naming a nested member
- **WHEN** a functional option names an attribute GUID rather than its owner's GUID
- **THEN** header discovery provides the recognized member-to-resource ownership facts with the same identity rule as detailed decoding

### Requirement: Discover direct query metadata references
The SDK SHALL project direct metadata kind/name references from its existing bounded query parser for sources, nested queries, VALUE, TYPE, reference casts and reference tests. It SHALL use existing case folding to deduplicate and SHALL exclude aliases, literals and temporary tables. Constants SHALL retain statically distinguishable referenced names; a star or unresolved ambiguity MAY request all constants. The result SHALL NOT claim a transitive or RLS closure.

#### Scenario: Nested metadata expressions
- **WHEN** a query refers to objects through nested sources and metadata expressions
- **THEN** discovery returns structured deduplicated references without requiring a resolved snapshot

#### Scenario: Constants selection
- **WHEN** constant fields are distinguishable from aliases and other sources
- **THEN** discovery returns only their names; ambiguous references or an actual star explicitly request the whole constants collection

#### Scenario: Malformed input
- **WHEN** input is malformed or exceeds existing parser limits
- **THEN** discovery returns the ordinary positional query diagnostic

### Requirement: Acquire extension physical metadata independently
Async and blocking sessions SHALL expose bounded acquisition of existing extension restructure metadata with cached layout and read-only cleanup, without Config or ConfigCAS acquisition.

#### Scenario: Reuse discovery
- **WHEN** physical extension metadata is acquired independently
- **THEN** only the existing extension restructure reader/decoder is used and the returned structures can be supplied to explicit-resource resolution

### Requirement: Reuse admitted immutable selected resources
A public cache SHALL admit newly reached immutable Config resources under ordinary count/compressed/decoded byte limits, parse each admitted resource once, and retain parsed facts without retaining compressed buffers. Duplicate filenames SHALL be rejected before decoding. Failed admission SHALL preserve existing facts and budgets.

#### Scenario: Resolve after later reachability
- **WHEN** a caller admits a new resource after an earlier successful admission
- **THEN** subsequent resolution uses both resources' parsed facts without decoding the earlier resource or retaining its compressed buffer

#### Scenario: Admission failure
- **WHEN** an admission is duplicate, malformed or over budget
- **THEN** it fails without altering the previously admitted facts or consuming their remaining budget

### Requirement: Preserve strict selected resolution
Cached resolution SHALL use the same finalization, explicit extension handling, strict separator/missing descriptor checks, ordering, stable identities, reports and fingerprints as stateless selected resolution. The existing stateless function SHALL preserve its contract. Prepared-query snapshot validation SHALL remain enforced.

#### Scenario: Native facts parity
- **WHEN** identical native selected resources including separator and extension cases are resolved through either path
- **THEN** snapshot facts, report, fingerprint and prepared-query compatibility agree

### Requirement: Index repeated pure-resolution name lookups equivalently
Per-resolution schema and dependency-owner indexes SHALL preserve the existing identifier equality and source-order precedence. They SHALL NOT change names_equal, serialized formats or metadata interpretation.

#### Scenario: Competing service-table matches
- **WHEN** alias, numbered and extra-dimension candidates match different schema rows
- **THEN** indexed lookup selects the same earliest matching row as the original scan

#### Scenario: Competing dependency owners
- **WHEN** multiple objects share an equivalent physical table name
- **THEN** dependency resolution selects the same first eligible nonservice owner and preserves the original duplicate-table exclusion

### Requirement: Preserve supported settings storage in selected resolution
Selected and cached metadata resolution SHALL retain acquired physical facts for the already supported common and system settings stores, including their required separator field mappings, even without a Config object owner. It SHALL use the same fixed storage identities as existing settings load compilers and SHALL NOT include unrelated ownerless tables.
#### Scenario: Settings load parity
- **WHEN** acquired supported settings tables and required separator descriptors are supplied
- **THEN** selected, cached and whole metadata compile equivalent settings load SQL and enforce equivalent complete scope validation
#### Scenario: Missing separator descriptor
- **WHEN** supported settings storage contains a known separator whose required descriptor is not supplied
- **THEN** strict selected and cached resolution report the missing descriptor GUID without issuing unfiltered settings SQL
#### Scenario: Unrelated table
- **WHEN** an acquired ownerless table is not a supported settings store
- **THEN** selected resolution excludes it unless existing reached-object rules select it
#### Scenario: Snapshot validation
- **WHEN** acquired settings storage changes the selected snapshot facts
- **THEN** the existing snapshot fingerprint and prepared-query validation rules remain enforced

### Requirement: Discover measured defined-type identity in bounded headers
Bounded Config header discovery SHALL expose the generated identity of a defined type recognized by the same measured wrapper rule as full descriptor decoding. Unknown wrapper forms SHALL remain distinct from measured absent GUIDs. Existing object, reference and route-point identities and bounded parsing errors SHALL remain unchanged.

#### Scenario: Native defined-type parity
- **WHEN** a native measured defined-type description is decoded as a header and as a full descriptor
- **THEN** both expose the same defined-type GUID without constructing detailed attribute descriptors in the header path

#### Scenario: Unknown or malformed shape
- **WHEN** the defined-type wrapper is unknown or its owner header does not match the resource
- **THEN** the header does not invent a known defined-type identity and retains existing parse error behavior

#### Scenario: Measured absence representation
- **WHEN** a recognized defined-type wrapper contains a nil generated type GUID
- **THEN** its identity is absent rather than unknown

### Requirement: Borrow original admitted Config facts
ConfigurationMetadataCache SHALL expose parsed_resource(&self, file_name: &str) -> Option<&ParsedConfigResource> borrowing the original immutable parsed facts of a successfully admitted resource by its exact admitted filename. An unadmitted filename SHALL return None. Lookup SHALL perform no parsing, decoding, cloning, SQL or I/O and SHALL index existing facts without retaining another copy of facts or bytes. Admission limits, failed-admission behavior and resolution SHALL remain unchanged.

#### Scenario: Original native facts survive resolution
- **WHEN** a caller admits an existing native Config resource and repeatedly reads it before and after resolution
- **THEN** the borrowed facts equal independent parsing of that resource and reads refer to the same stored facts, regardless of snapshot descriptor transformations

#### Scenario: Exact and absent names
- **WHEN** a caller requests an unadmitted filename, including a differently cased filename
- **THEN** lookup returns None under the existing exact admitted-name policy

#### Scenario: Rejected admission preserves lookup
- **WHEN** a duplicate, malformed or over-budget admission fails
- **THEN** already admitted original facts remain available unchanged and a rejected new filename is absent

### Requirement: Runtime metadata facts without query snapshot finalization
The core SHALL expose immutable runtime-only RuntimeMetadataFacts with normalized
descriptors, resolved objects and values, schema, separator facts, criteria and
roles. Its common_attribute_separation(Guid) SHALL distinguish missing or
ambiguous physical fields, ordinary fields and separators without constructing
query fields. It SHALL expose no query fingerprint or MetadataSnapshot
preparation. MetadataSnapshot::runtime_facts() SHALL borrow the same facts without
cloning.

#### Scenario: Runtime facts agree with full resolution
- **WHEN** the same selected inputs, admitted resources and extensions are resolved as runtime facts and as a complete snapshot
- **THEN** every exposed runtime fact and object identity lookup agrees with the complete snapshot
- **AND** runtime-only resolution does not build ordinary query fields, query indexes, comparison reports or a fingerprint

### Requirement: Strict cached runtime metadata resolution
ConfigurationMetadataCache SHALL expose resolve_runtime using already admitted parsed resources without parsing, decoding, SQL or I/O. It SHALL apply the same extension merging, normalization and strict separator descriptor validation as complete cached resolution. Existing complete resolution, fingerprints, reports and prepared-query snapshot ownership SHALL remain unchanged.

#### Scenario: Growing runtime resources
- **WHEN** immutable resources are admitted incrementally and runtime facts are requested after each growth
- **THEN** facts agree with complete resolution for that accumulated resource set and previously returned results remain unchanged

#### Scenario: Missing separator dependencies
- **WHEN** runtime resolution lacks a required separator or bound parameter descriptor
- **THEN** it returns the same typed missing dependency or unsupported settings error as complete resolution

#### Scenario: Common attribute classification preserves uncertainty
- **WHEN** selected physical facts contain zero, one ordinary, one separator or multiple fields for a common attribute GUID
- **THEN** classification returns None, Some(false), Some(true) or None respectively, matching complete snapshot field lookup

### Requirement: Finalize queries from resolved runtime facts
The core SHALL expose explicit query finalization from immutable RuntimeMetadataFacts without repeating physical selection, extension merging or descriptor normalization. Complete fields, query indices, comparison reports and fingerprints SHALL match ordinary complete resolution for the same inputs. Finalization SHALL preserve the original runtime facts.

#### Scenario: A query follows runtime hydration
- **WHEN** a caller finalizes already resolved runtime facts
- **THEN** the resulting complete snapshot matches ordinary complete resolution and the borrowed runtime facts remain unchanged

#### Scenario: Accumulated resources grow
- **WHEN** new resources are admitted after older runtime facts were published
- **THEN** finalizing older facts preserves their old composition and finalizing new facts reflects the new composition

### Requirement: Strict cache finalization
ConfigurationMetadataCache SHALL expose finalization of caller-selected runtime facts with the same missing and unsupported separator descriptor diagnostics as ordinary cached resolution. It SHALL perform no decoding, SQL or I/O.

#### Scenario: Required bound parameter is missing
- **WHEN** supplied runtime facts lack a required separator parameter descriptor
- **THEN** strict cache finalization returns the same descriptor diagnostic as ordinary cached resolution

### Requirement: Classify native generic reference declarations
The core SHALL expose ReferenceTypeSet with Kind(MetadataKind) and Any, ConfigDeclaredType::reference_type_set(), and ReferenceTypeSet::contains_kind(). Classification SHALL reuse the existing measured generic GUID mapping only for reference-tag declarations. It SHALL preserve raw declarations and qualifiers and SHALL NOT interpret an unrecognized reference as an empty successful type list.

#### Scenario: Native generic families
- **WHEN** the paired native DEMO generic attribute is decoded
- **THEN** its eight known families are classified in source order without rewriting its raw GUIDs

#### Scenario: Unknown or primitive declaration
- **WHEN** a primitive declaration or unrecognized reference GUID is classified
- **THEN** no family is reported and its original declaration remains unchanged

### Requirement: Preserve generic families through normalization
Known generic families SHALL remain classifiable after existing named alias resolution and in runtime facts, complete snapshots and explicit finalization. Classification SHALL NOT expand only the reached subset as if it were a complete family, change SQL/rights semantics, or return successful partial lists for previously unknown normalization states. Membership SHALL use the same reference kinds as existing SQL category handling.

#### Scenario: Named alias includes a family and a qualified primitive
- **WHEN** the alias is resolved
- **THEN** the generic family remains recognizable and primitive qualifiers are preserved in all metadata views

#### Scenario: A lazy snapshot has only one reached catalog
- **WHEN** its attribute declares every catalog reference
- **THEN** the family remains explicit rather than being replaced by that single catalog

### Requirement: Decode measured native session parameter declarations
For the measured native root typed session parameter envelope, metadata acquisition SHALL preserve the complete declared type Pattern in the owning ConfigDescriptor. Raw reference identifiers and primitive qualifiers SHALL remain unchanged. Unknown or incomplete declarations and unrecognized envelopes SHALL remain unknown rather than returning a successful prefix or borrowing another descriptor's Pattern.

#### Scenario: Native UUID session parameter
- **WHEN** the paired native DEMO UUID session parameter resource is decoded
- **THEN** its descriptor contains the raw UUID reference declaration matching the XML and EDT type

#### Scenario: Incomplete or foreign typed envelope
- **WHEN** a Pattern member is unknown or the measured envelope or owner identity does not match
- **THEN** no successful declared type list is published for that envelope

### Requirement: Share compiler semantic policies across source contexts
Source-free and sourced compilation SHALL use shared internal policies for
scalar comparison eligibility and exact logical projection availability. Name
resolution, authorization and dialect rendering SHALL remain explicit and
preserve existing public behavior.

#### Scenario: Equivalent resolved operands
- **WHEN** equivalent resolved scalar kinds appear with and without FROM
- **THEN** the same comparison and projection policies apply, including documented contextual exceptions

### Requirement: Keep native role decoding in the pure core
The pure core SHALL recognize native empty roles via
`parse_role_without_rights(&Guid, &[u8]) -> Option<RoleRights>` with the default
decoded-byte ceiling. Only a complete measured own-role descriptor matching the
supplied non-nil GUID SHALL yield empty rights. Unknown, malformed, borrowed,
mismatched or rights-bearing inputs yield None. Existing rights decoders retain
signatures and behavior.

#### Scenario: Native-role acquisition boundary
- **WHEN** the database crate acquires a candidate empty-role descriptor
- **THEN** it orchestrates acquisition without interpreting native role
  serialization or manufacturing compressed decoder input

#### Scenario: Acquired empty-role resource
- **WHEN** acquisition supplies a measured valid empty-role descriptor
- **THEN** core decoding produces typed empty rights while malformed or unknown formats remain distinguishable

#### Scenario: Descriptor does not prove empty rights
- **WHEN** the descriptor is malformed, has an unsupported shape, promises a rights subobject or names another role
- **THEN** the core returns None and acquisition does not treat the role as successfully loaded

### Requirement: Validate runtime facts through focused internal records
Runtime metadata projection SHALL separate format recognition, validation and
application through focused internal modules and validated records. Existing
public descriptor types, supported formats, fact ordering, diagnostics and
partial-result behavior SHALL remain compatible.

#### Scenario: Malformed family record
- **WHEN** a native record is malformed within a supported fact family
- **THEN** its existing diagnostic and partial-result behavior are preserved without publishing unvalidated facts

### Requirement: Isolate the wire-protocol gateway in its own package
The repository SHALL expose the PostgreSQL wire-protocol gateway as a
library-only workspace package `open-sdbl-pgwire` depending on `open-sdbl`
and `open-sdbl-db`, and the CLI SHALL expose it as the `serve` command.
Neither `open-sdbl` nor `open-sdbl-db` SHALL depend on it.

#### Scenario: Embedding the gateway
- **WHEN** another Rust application depends on `open-sdbl-pgwire`
- **THEN** it can serve SDBL over the PostgreSQL protocol on its own
  listener without depending on the CLI package

#### Scenario: Core stays independent
- **WHEN** a package depends only on `open-sdbl`
- **THEN** it receives no async runtime, TLS, or gateway code

#### Scenario: CLI build includes serve
- **WHEN** a user builds package `open-sdbl-cli`
- **THEN** the `open-sdbl` executable also contains the `serve postgres`
  and `serve mssql` commands

### Requirement: Keep host I/O out of the gateway package
`open-sdbl-pgwire` SHALL own only the listening socket, client connections
and database sessions. It SHALL NOT read environment variables, files or
the command line and SHALL NOT write to a terminal; the caller supplies the
listener, connection description, `Credentials`, `Limits`, parsed TLS
configuration and session parameters.

#### Scenario: Certificates from the caller
- **WHEN** an application starts the gateway with TLS
- **THEN** it passes an already-built rustls server configuration and the
  gateway opens no file

### Requirement: Add no new third-party dependency for the gateway
`open-sdbl-pgwire` SHALL use only third-party production dependencies that
are already in the workspace dependency tree; the protocol codec SHALL be
implemented in the package.

#### Scenario: Dependency tree
- **WHEN** `cargo tree` is compared before and after the change
- **THEN** no new third-party crate appears among production dependencies

### Requirement: Cancel MSSQL acquisition as a connection-owning operation
MSSQL metadata and configuration acquisition SHALL guard its transaction from
the start of BEGIN through completion of COMMIT or verified rollback. Dropping
an unfinished acquisition future SHALL synchronously mark the session unusable
and drop its connection. Successful completion SHALL permit reuse, and cleanup
SHALL preserve the original acquisition error.

#### Scenario: Caller cancels acquisition
- **WHEN** a caller drops the future during begin, reading, decoding or transaction completion
- **THEN** the session is dead and its connection cannot carry subsequent work

#### Scenario: Acquisition finishes normally
- **WHEN** acquisition commits or a failed acquisition completes verified rollback
- **THEN** the cancellation guard does not discard an otherwise usable connection

### Requirement: Connection-bound explicit read-only transactions
Async and blocking sessions SHALL begin, commit, roll back and verify active state
on their owned connection. Non-nested explicit READ COMMITTED transactions SHALL
retain provider read-only safeguards. Queries reuse the transaction without
completing it; outside it legacy automatic transactions apply. Metadata and
configuration acquisition SHALL reject active explicit transactions.

#### Scenario: Transaction cleanup and provider safeguards
- **WHEN** an operation fails in an explicit transaction
- **THEN** the session rolls back or disconnects if cleanup cannot be verified.
  Cancellation, close, Drop and connection loss never imply a usable active
  transaction. Blocking operations retain closed-session and async-context
  diagnostics. SQL Server still requires a read-only login.

#### Scenario: Multiple reads in one transaction
- **WHEN** a session begins an explicit transaction and runs multiple reads
- **THEN** all reads use the same connection and actual transaction until explicit commit or rollback

#### Scenario: Invalid lifecycle and cleanup
- **WHEN** begin is nested, finish is inactive, a query fails or a connection becomes unusable
- **THEN** lifecycle misuse returns an error and failed work rolls back or disconnects without reporting active

#### Scenario: Blocking parity
- **WHEN** blocking callers invoke lifecycle operations
- **THEN** the owned async session executes them under its limits and runtime rules

### Requirement: Isolate estimated plan analysis in a reusable crate

The workspace SHALL expose `open-sdbl-plan` as a library for deterministic
analysis of compiler-resolved stages with caller-supplied statistics, catalog
facts and metadata, plus optional refinement from provider plans.
Database I/O SHALL stay in `open-sdbl-db` and terminal
interaction in `open-sdbl-cli`.
Shared formatting functions in `open-sdbl-plan::labels` SHALL remain independent of terminal and wire I/O.

#### Scenario: Offline caller
- **WHEN** a Rust application supplies resolved stage information, metadata
  and captured statistics and index facts to `open-sdbl-plan`
- **THEN** it can inspect the graph and advice without connecting to a
  database, initializing an async runtime or depending on the CLI

#### Scenario: Core-only caller
- **WHEN** an application depends only on `open-sdbl`
- **THEN** its production dependency tree remains empty

### Requirement: Separate explain maintenance from ordinary reads

The database crate SHALL provide a dedicated statistics collection path.
Ordinary catalog reads, query execution and metadata acquisition SHALL
retain their existing transaction safeguards. No plan analysis in the
core or offline library SHALL initiate I/O.

#### Scenario: Provider-specific collection
- **WHEN** explain requires statistics on resolved physical columns
- **THEN** use quoted catalog identifiers and the current connection
  outside explicit transactions and SHOWPLAN. PostgreSQL uses ANALYZE
  and missing multicolumn ndistinct objects. SQL Server uses targeted
  CREATE STATISTICS or UPDATE STATISTICS. Do not create indexes or
  modify application rows.

### Requirement: Observe explain requests in the test harness

The database crate SHALL expose a test-only request observer through a
non-default feature for CLI development builds. A scoped observer SHALL
distinguish estimated plan requests from ordinary reads on the current
task. The observer SHALL NOT write SQL, plans or credentials to disk.

#### Scenario: An isolated observation
- **WHEN** a CLI test captures an explain command on a live session
- **THEN** it can reject an ordinary read of any compiled statement
  and check the ordered list of native requests before reference execution.
  Release binaries built without the feature contain no observer.

### Requirement: Read relation measurements in batches
`open-sdbl-db` SHALL expose a documented read-only session operation for resolved live tables. It SHALL return independent optional values for main storage, table and index bytes, estimated rows and latest statistics time. It SHALL respect session limits, use bounded set-based catalog reads and avoid application row scans, optimizer maintenance and per-relation round trips.

#### Scenario: Many tables and repeated identities
- **WHEN** a caller requests 1,000 different live tables and one duplicate
- **THEN** each identity occurs once and reads are bounded by the number of batches, with no user query, COUNT(*), ANALYZE, CREATE STATISTICS or UPDATE STATISTICS

#### Scenario: No live targets
- **WHEN** the requested inventory is empty
- **THEN** the result is empty without a database call

### Requirement: Preserve provider measurement semantics
For PostgreSQL the session SHALL read main fork, table including auxiliary storage, and attached indexes separately. For SQL Server it SHALL report used heap or clustered storage including overflow and LOB data as table bytes, and used secondary index storage separately. Main fork bytes SHALL remain unknown on SQL Server. Total bytes SHALL be the checked sum of table and index bytes.

#### Scenario: PostgreSQL table with TOAST and an index
- **WHEN** a stable public table has out-of-line data and a secondary index
- **THEN** the four byte values agree with PostgreSQL `pg_relation_size`, `pg_table_size`, `pg_indexes_size` and `pg_total_relation_size` for that physical relation without folding in child partitions

#### Scenario: SQL Server partitions
- **WHEN** a dbo table has two base partitions using 3 and 5 pages and secondary indexes using 4 pages
- **THEN** table, index and total bytes are 65536, 32768 and 98304, and only base partitions contribute to estimated rows

#### Scenario: Missing evidence
- **WHEN** one component is unavailable or addition exceeds signed 64-bit range
- **THEN** the total is unknown while valid independent measurements, including zero, remain available

### Requirement: Report existing row estimates and statistics dates
The session SHALL retain PostgreSQL nonnegative `reltuples` and the latest available manual or automatic analyze time in UTC. For SQL Server it SHALL retain the approximate heap or clustered row count and latest visible `STATS_DATE` in server local time. Estimates and times SHALL remain unknown independently when unavailable.

#### Scenario: Newly created PostgreSQL table
- **WHEN** the table has zero measured bytes, negative reltuples and no analyze timestamps
- **THEN** its size is zero and both estimate and time are unknown

#### Scenario: Multiple statistics objects
- **WHEN** SQL Server reports two different update times and one absent time
- **THEN** the most recent known time is reported without claiming that all statistics were refreshed then
