# onec-metadata Specification

## Purpose
Define deterministic, read-only resolution of logical 1C metadata names to the
physical PostgreSQL schema used by an information base.

## Requirements

### Requirement: Decode platform metadata resources
The library SHALL decode raw-DEFLATE `Params` and `Config` resources, accept
UTF-8 data with or without a byte-order mark, and parse the nested 1C
brace-serialized value format without changing string contents. Decoding
SHALL be total: bounded output size, bounded nesting depth, and bounded
per-block decoder work, so no malformed or adversarial resource can abort
the process or exhaust memory. The decoder SHALL accept RFC 1951 dynamic
blocks whose distance tree is empty when the block contains no matches.

#### Scenario: Compressed descriptor with escaped text
- **WHEN** a raw-DEFLATE configuration resource contains a BOM, nested
  lists, and a quoted string with doubled quotes
- **THEN** the library returns the original logical string and value
  hierarchy

#### Scenario: Malformed resource
- **WHEN** compressed data or brace serialization is truncated or malformed
- **THEN** the library returns a diagnostic instead of partial trusted
  metadata

#### Scenario: Pathologically nested serialization
- **WHEN** a decoded resource contains brace nesting beyond the documented
  depth limit
- **THEN** parsing returns a positional diagnostic instead of overflowing
  the stack

#### Scenario: Literal-only dynamic DEFLATE block
- **WHEN** a resource was compressed with a dynamic block declaring an
  empty distance tree and no matches
- **THEN** the library inflates it successfully

### Requirement: Treat DBNames as the authoritative physical-name map
The library SHALL obtain GUID, alias, and numeric database identifiers from
`Params` where `FileName = 'DBNames'`, preserve multiple entries for one GUID,
and SHALL NOT infer a GUID or logical name from a physical table number.

#### Scenario: Main object mapping
- **WHEN** DBNames contains
  `{b56f25d2-72a9-4d80-8998-77ac3097c873,"Reference",2565}`
- **THEN** the resolved main physical table is `_Reference2565`

#### Scenario: Shared field and separator entries
- **WHEN** one GUID has `Fld` and `DataSeparationUse` or
  `DataSeparationHolder` entries
- **THEN** the field number resolves to that GUID and the field is marked as a
  data separator

#### Scenario: Missing authoritative map
- **WHEN** DBNames is absent, empty, compressed incorrectly, or contains no
  valid entries
- **THEN** resolution fails without scanning physical names as a fallback

### Requirement: Resolve supported tabular metadata kinds
The library SHALL map the DBNames aliases `Reference`, `Document`, `Enum`,
`InfoRg`, `AccumRg`, `AccRg`, `CRg`, `Chrc`, `CKinds`, `Acc`, `Const`, `Node`,
`BPr`, `Task`, and `Seq` to their distinct logical kinds and canonical physical
prefixes.

#### Scenario: Ambiguous prefixes
- **WHEN** accounting-register and chart-of-accounts objects are present
- **THEN** `AccRg` resolves to `_AccRg` and `Acc` resolves independently to
  `_Acc`

#### Scenario: Non-tabular descriptor
- **WHEN** a bare-GUID Config descriptor has no recognized tabular DBNames alias
- **THEN** its GUID and human name remain available without inventing a physical
  table

### Requirement: Obtain human names from bare-GUID Config descriptors
The library SHALL resolve metadata names, localized synonyms, and descriptor
markers from descriptors contained in assembled `Config` resources whose
`FileName` is a bare GUID. A resource MAY contain descriptors for its owner
and for nested metadata such as attributes. Resources named `<guid>.<part>`
SHALL NOT be used as the source of metadata names.

#### Scenario: Object and attribute descriptors
- **WHEN** a bare-GUID resource contains a nested descriptor `{1,0,<guid>},"КоррСчет",{2,"ru","Корр. счет"}`
- **THEN** the resolved name is `КоррСчет` and the Russian synonym is `Корр. счет`

#### Scenario: Additional resource slot
- **WHEN** only `<guid>.0` contains a matching string
- **THEN** that string is not accepted as the object's metadata name

### Requirement: Parse the authoritative physical schema
The library SHALL parse plaintext `SchemaStorage.CurrentSchema` for
`SchemaID = 0` into physical tables, columns, declared indexes, column type
tags, and reference targets. The parser SHALL preserve canonical 1C spelling
and SHALL NOT require SQL foreign keys. For an `R` declaration, an explicitly
empty target string SHALL be preserved and SHALL identify a universal
reference whose concrete type is stored in the physical `RTRef` member; it
SHALL remain distinguishable from a missing or malformed target.

#### Scenario: Reference column
- **WHEN** SchemaStorage contains a column definition with
  `{"R",...,"Reference35",...}`
- **THEN** the column exposes `Reference35` as its schema reference target

#### Scenario: Universal reference column
- **WHEN** SchemaStorage contains a valid `R` declaration with an explicitly
  empty target string
- **THEN** the parsed column retains that empty target as the universal-reference
  marker instead of reporting that the target is absent

#### Scenario: Stable schema snapshot
- **WHEN** both SchemaStorage and DBSchema exist
- **THEN** SchemaStorage remains the source used to compare with live indexes

### Requirement: Collapse physical columns into logical fields
The library SHALL collapse the physical suffix groups for references,
enumerations, value storage, and compound values into logical fields, remove a
leading underscore from the logical name, and exclude DBNames data-separation
fields when comparing index keys.

#### Scenario: Reference pair
- **WHEN** `_Fld12_TRef` and `_Fld12_RRRef` occur in one table
- **THEN** they resolve to one logical field named `Fld12`

#### Scenario: Recorder reference pair
- **WHEN** `_RecorderTRef` and `_RecorderRRef` occur in one table
- **THEN** they resolve to one logical field named `Recorder`

#### Scenario: Compound value
- **WHEN** columns share a base and use `_TYPE`, `_L`, `_N`, `_T`, `_S`,
  `_RTRef`, and `_RRRef` suffixes
- **THEN** they resolve to one compound logical field with all physical members

### Requirement: Normalize PostgreSQL catalog identifiers at the boundary
The PostgreSQL adapter SHALL compare lowercase catalog identifiers with
canonical SchemaStorage spelling using longest-token-first recasing and SHALL
leave parsed DBNames, Config, and SchemaStorage text unchanged.

#### Scenario: Longest prefix wins
- **WHEN** PostgreSQL reports `_accrg3942` or `_seqb10`
- **THEN** recasing produces `_AccRg3942` or `_SeqB10`, not `_Accrg3942` or
  `_Seqb10`

#### Scenario: Compound suffixes
- **WHEN** PostgreSQL reports `_fld12_rrref` and `_fld12_type`
- **THEN** recasing produces `_Fld12_RRRef` and `_Fld12_TYPE`

### Requirement: Verify against the live PostgreSQL catalog read-only
The `open-sdbl-cli` package SHALL provide `open-sdbl metadata postgres` and use
`tokio-postgres` to execute fixed SELECT-only queries in one explicit read-only
`READ COMMITTED` transaction. It SHALL detect the storage layout, then read
DBNames, bare-GUID Config descriptors, SchemaStorage, tables, columns, and
indexes and SHALL report resolved and missing physical objects without
extracting, guessing, or printing 1C or PostgreSQL user passwords.

#### Scenario: Resolved information base
- **WHEN** valid connection options identify a PostgreSQL 1C information base
- **THEN** the command prints each resolved GUID, kind, human name, canonical physical name, owner table for fields, and live-catalog status

#### Scenario: PostgreSQL authentication
- **WHEN** PostgreSQL requires a password
- **THEN** the CLI obtains it from `PGPASSWORD`, an explicit `PGPASSFILE`, or the default `.pgpass` file and does not accept or print it as a command-line argument

#### Scenario: Read-only enforcement
- **WHEN** the CLI acquires live metadata
- **THEN** every metadata query executes inside a read-only `READ COMMITTED` transaction and no mutating SQL is executed

#### Scenario: No PostgreSQL subprocess
- **WHEN** the CLI connects to PostgreSQL
- **THEN** it uses the asynchronous driver directly and does not require or spawn the `psql` executable

### Requirement: Provide indexed metadata identity lookup
The resolved metadata snapshot SHALL expose GUID-backed object and attribute
IDs, stable numeric standard-field IDs, and indexed lookup by object GUID,
normalized kind/name, owner/name, and database reference type number. Expected
lookup time SHALL be O(1), excluding normalization and result cloning.
Ambiguity and the absence of a Config GUID for a standard field SHALL be typed
outcomes.

#### Scenario: Object GUID by kind and name
- **WHEN** an application looks up a unique object by supported kind and
  logical name
- **THEN** the snapshot returns its real 16-byte metadata GUID

#### Scenario: Attribute GUID by owner and name
- **WHEN** an application looks up a custom attribute by owner GUID and logical
  name
- **THEN** the snapshot returns the attribute's real 16-byte metadata GUID

#### Scenario: Standard field lookup
- **WHEN** an application looks up `Код`, `Наименование`, or another standard
  field
- **THEN** field lookup returns its numeric standard-field ID and strict
  attribute-GUID lookup reports that the field has no metadata GUID

#### Scenario: Reference type lookup
- **WHEN** a physical RTRef value identifies a DBNames table number
- **THEN** indexed lookup returns the corresponding object GUID without
  guessing from a physical table name

### Requirement: Preserve information-register field purpose
The metadata decoder SHALL classify custom information-register fields as
dimensions, resources, or attributes from the enclosing Config collection GUID
and SHALL expose that purpose on the resolved field. It SHALL NOT infer field
purpose from physical names or index layouts.

#### Scenario: Information-register dimension
- **WHEN** a descriptor is nested in the Config collection identified by
  `13134203-f60b-11d5-a3c7-0050bae0a776`
- **THEN** its resolved custom field is classified as an information-register
  dimension

#### Scenario: Unknown collection
- **WHEN** a descriptor has no recognized information-register collection
  ancestor
- **THEN** its resolved field purpose remains unknown rather than guessed

### Requirement: Preserve accumulation-register field purpose
The metadata decoder SHALL classify custom accumulation-register fields as
dimensions, resources, or attributes from their enclosing Config collection
GUID and expose that purpose on resolved fields. It SHALL NOT infer these roles
from physical names or index layouts.

#### Scenario: Accumulation-register roles
- **WHEN** descriptors occur under the recognized accumulation-register
  dimension, resource, and attribute collection GUIDs
- **THEN** each resolved field carries the corresponding typed purpose

#### Scenario: Unknown accumulation collection
- **WHEN** no recognized collection encloses a descriptor
- **THEN** its purpose remains unknown instead of being guessed

### Requirement: Decode DEFLATE Huffman symbols with bounded lookup cost
The metadata decoder SHALL resolve each fixed or dynamic DEFLATE Huffman symbol
with lookup work bounded by the RFC 1951 maximum code width rather than by the
number of entries in the Huffman tree. Lookup storage SHALL remain bounded by
the 15-bit DEFLATE code limit. The optimization SHALL preserve decoded bytes,
output-size limits, and rejection of empty, oversubscribed, incomplete, or
truncated invalid streams.

#### Scenario: Large compressed Config resource
- **WHEN** a Config resource contains many symbols encoded with a populated
  dynamic Huffman tree
- **THEN** decoding does not scan the tree entries for every output symbol

#### Scenario: Short code at physical input end
- **WHEN** the final valid symbol needs fewer bits than the tree maximum and is
  followed only by DEFLATE byte padding
- **THEN** lookup consumes only the symbol's actual code length and succeeds

#### Scenario: Invalid incomplete-tree prefix
- **WHEN** input bits address an unassigned prefix in an incomplete Huffman tree
- **THEN** decoding returns the existing invalid-Huffman-code diagnostic

### Requirement: Project authoritative DBNames while parsing
The metadata decoder SHALL validate the complete brace-serialized DBNames
resource and collect valid `{GUID,"Alias",Number}` entries in source order
without requiring a complete generic value tree. Memory retained during parsing
SHALL be bounded by accepted entries, decoded input, and nesting depth rather
than by every serialized scalar and list. The public generic value parser SHALL
remain available and compatible.

#### Scenario: Large nested DBNames map
- **WHEN** a DBNames resource contains many nested lists and irrelevant scalar
  values around valid entries
- **THEN** the decoder collects the valid entries without retaining generic
  nodes for the irrelevant values

#### Scenario: Malformed irrelevant branch
- **WHEN** any nested DBNames branch has an unterminated list or string even if
  it could not project to an entry
- **THEN** the complete DBNames resource is rejected with a positional
  diagnostic

#### Scenario: Entry compatibility
- **WHEN** a nested list has exactly the GUID, quoted alias, and positive number
  shape accepted by the existing projection
- **THEN** the streaming projection returns the same canonical entry in the
  same source order

### Requirement: Scan brace serialization without repeated character decoding
After validating UTF-8, the generic metadata value parser SHALL recognize ASCII
structural delimiters and contiguous string spans without repeatedly decoding
each character. It SHALL preserve the public owned `Value` hierarchy, Unicode
text and whitespace, doubled-quote unescaping, byte-position diagnostics, and
malformed-input rejection.

#### Scenario: Long localized string
- **WHEN** a quoted Config value contains long multibyte text and doubled quotes
- **THEN** parsing returns the identical unescaped string without per-character
  structural checks

#### Scenario: Unicode whitespace
- **WHEN** valid non-ASCII whitespace surrounds a serialized value
- **THEN** the parser accepts it with the same semantics as ASCII whitespace

#### Scenario: Malformed UTF-8 or quoting
- **WHEN** input is byte-invalid UTF-8 or a quoted value is unterminated
- **THEN** parsing returns the same class of positional diagnostic

### Requirement: Project Config descriptors while parsing
The metadata decoder SHALL validate each bare-GUID Config resource and project
owner and nested descriptors without retaining a complete generic value tree.
It SHALL preserve descriptor source order, marker, object GUID, name, synonyms,
optional comment, and inherited field purpose. Intermediate retained state
SHALL be bounded by decoded input, output descriptors, nesting depth, a
four-candidate window per active list, and scalar-only lists required by a
matching descriptor.

#### Scenario: Owner and nested descriptors
- **WHEN** one Config resource contains an owner descriptor and nested attribute
  descriptors among unrelated complex branches
- **THEN** streaming projection returns the same descriptors in source order
  without retaining unrelated branches

#### Scenario: Inherited collection purpose
- **WHEN** a recognized register collection contains a nested field descriptor
- **THEN** the field receives the same inherited dimension, resource, or
  attribute purpose as the generic recursive projection

#### Scenario: Descriptor presentation fields
- **WHEN** a matching descriptor has localized synonym pairs and an immediately
  following nonempty comment
- **THEN** both fields are preserved exactly

#### Scenario: Malformed Config branch
- **WHEN** any branch of a bare-GUID Config resource is malformed
- **THEN** parsing fails positionally even when that branch cannot match a
  descriptor

### Requirement: Resolve live metadata from precomputed membership indexes
The metadata resolver SHALL derive SchemaStorage field ownership, live field
presence, and live table identity with lookup structures built in bounded
passes over their respective inputs rather than rescanning all tables and
columns for every DBNames object or field. It SHALL preserve observable
resolution results and source order.

#### Scenario: Schema field ownership
- **WHEN** a canonical `Fld<number>` column or one of its compound members is
  declared by multiple SchemaStorage tables
- **THEN** the resolved field lists each owning table once in SchemaStorage
  source order

#### Scenario: Live compound field presence
- **WHEN** the live catalog contains an exact `_fld<number>` column or a
  compound member separated by `_`
- **THEN** the corresponding resolved field is live after canonical recasing

#### Scenario: Similar numeric prefix
- **WHEN** the catalog contains `_fld123` but DBNames contains only `Fld12`
- **THEN** the resolver does not treat the longer numeric field as a match

#### Scenario: Live table identity
- **WHEN** a DBNames object has a corresponding lowercase PostgreSQL table
- **THEN** object live-state, allowed-length inference, and standard-field
  indexing match the prior case-insensitive resolution

### Requirement: Build an indexed queryable-field catalog
The query layer SHALL provide a snapshot-scoped catalog of queryable fields for
the snapshot's current public object, field, schema, and live-table vectors. A
catalog build SHALL index custom fields by normalized owner table and numeric
DBNames field number rather than rescan all fields for every object. The
snapshot SHALL NOT retain indexes that become stale when callers modify those
public vectors.

#### Scenario: Unique owned custom field
- **WHEN** one owner declares `Fld<number>` and its Config descriptor has a
  human name
- **THEN** catalog projection obtains that name through indexed owner and
  number identity

#### Scenario: Caller-modified snapshot
- **WHEN** a caller changes public fields, schema, or live tables after
  resolution and then rebuilds the catalog
- **THEN** the catalog reflects current vectors and preserves the existing
  source-order first-match semantics

### Requirement: Stream PostgreSQL Config acquisition with bounded decoding
The PostgreSQL adapter SHALL consume bare-GUID Config rows as an asynchronous
stream, assemble multi-part resources in row order, and decode resources
through a bounded set of blocking CPU jobs. Database row delivery and resource
decoding SHALL be able to make progress concurrently. Completed descriptors
SHALL be returned in ascending Config filename order and retain source order
within each resource regardless of PostgreSQL row-delivery order. Decoder or
database errors SHALL abort the read-only transaction. The adapter SHALL NOT
materialize the complete compressed Config row set before decoding.

#### Scenario: Network and decoder overlap
- **WHEN** Config rows continue arriving while earlier resources are being decoded
- **THEN** the bounded pipeline polls database delivery and blocking decoder jobs concurrently up to its configured in-flight limit

#### Scenario: Decoder backpressure
- **WHEN** decoding is slower than row delivery
- **THEN** the adapter retains only the bounded in-flight compressed resources and stops polling additional rows until capacity becomes available

#### Scenario: Stable descriptor order
- **WHEN** PostgreSQL delivers Config resources in an order different from ascending filename order
- **THEN** their descriptors are returned in ascending filename order while retaining descriptor source order within each resource

#### Scenario: CPU isolation
- **WHEN** DBNames, Config, SchemaStorage, or final resolution performs CPU-heavy work
- **THEN** that work runs on Tokio's blocking pool rather than a runtime worker

### Requirement: Query exact Config progress totals read-only
Before streaming Config, the PostgreSQL adapter SHALL obtain exact resource and
compressed-byte totals with a fixed SELECT-only query using the same row
predicate as the Config stream, counting distinct resource names and the bytes
of every part.

#### Scenario: Matching progress denominator
- **WHEN** the Config stream contains bare-GUID resources split into parts
- **THEN** progress totals count each resource once and all of its compressed `BinaryData` bytes

### Requirement: Resolve non-ASCII catalog identifiers without failure
Identifier recasing and live-catalog indexing SHALL accept identifiers
containing non-ASCII characters, passing them through without panicking and
without corrupting their encoding.

#### Scenario: Cyrillic user table in the live catalog
- **WHEN** the live catalog rows include a table or column whose name
  contains Cyrillic characters
- **THEN** metadata resolution completes and the identifier round-trips
  byte-for-byte

### Requirement: Report resolution mismatches
Metadata resolution SHALL return a structured report of mismatches between
DBNames, Config, SchemaStorage, and the live catalog — including missing
descriptors, declared objects without live tables, unknown column type
tags, and duplicate identifiers — instead of silently degrading affected
objects.

#### Scenario: Declared object without a live table
- **WHEN** SchemaStorage declares a table that the live catalog does not
  contain
- **THEN** the snapshot marks the object as not live and the resolution
  report identifies the object and the missing table

### Requirement: Preserve tables with unknown column type tags
When SchemaStorage contains a column whose type tag is not recognized, the
library SHALL keep the table and its recognized columns queryable and SHALL
record the unknown tag in the resolution report rather than dropping the
table. Malformed child counts, entries, and reference declarations SHALL
likewise be isolated and reported without discarding the containing table.

#### Scenario: Novel platform column tag
- **WHEN** one column of a declared table uses a type tag introduced by a
  newer platform version
- **THEN** the table remains declared, its other columns resolve normally,
  and the report names the unknown tag

#### Scenario: Malformed child declaration
- **WHEN** a recognized table contains a nonnumeric child count or a reference
  column without a target
- **THEN** the table remains available and the resolution report identifies
  the malformed declaration

### Requirement: Categorize metadata decoding errors
Metadata decoding errors SHALL expose a machine-readable kind and document
the unit of their offset (bit offset for DEFLATE failures, byte offset for
serialization parsers).

#### Scenario: Distinguishing decode failures
- **WHEN** one input fails DEFLATE decoding and another fails
  brace-serialization parsing
- **THEN** the two errors expose distinct kinds and interpretable offsets
  without message-text comparison

### Requirement: Keep snapshot lookups internally consistent
A resolved metadata snapshot SHALL NOT expose mutable access to the
collections its internal lookup index refers to. Identity-based lookups
SHALL either return the object originally indexed or a typed error —
never a panic and never a different object.

#### Scenario: Snapshot collections are read-only
- **WHEN** an application holds a resolved snapshot
- **THEN** it can read objects, fields, values, and live tables through
  accessors but cannot remove or reorder entries underneath the lookup
  index

#### Scenario: Lookup after resolution
- **WHEN** any identity lookup is performed on a resolved snapshot
- **THEN** the result is the originally resolved entity or a typed
  lookup error

### Requirement: Project every declared inline table kind
The SchemaStorage projection SHALL recognize all inline table kinds
declared by the platform — tabular sections, accounting extra
dimensions, calculation-kind dependency tables, change-registration
tables, and recalculation tables — including their owner linkage and
synthesized owner-reference columns. Inline declarations of an unknown
kind SHALL still be isolated and reported, never silently dropped.

#### Scenario: Extra-dimension declaration
- **WHEN** a chart of accounts declares extra-dimension tables
- **THEN** the projection yields tables linked to their owning chart
  with their key columns intact

#### Scenario: Unknown inline kind
- **WHEN** a declaration uses an inline kind the library does not know
- **THEN** the table is recorded as a schema anomaly and the containing
  object remains resolved

### Requirement: Resolve platform service tables as typed metadata
Metadata resolution SHALL resolve change-registration, recalculation,
calculation-kind dependency, and extra-dimension tables to typed
metadata objects owned by their registered object, chart, or register,
using DBNames as the naming authority.

#### Scenario: Change-registration ownership
- **WHEN** a resolved base contains change-registration tables
- **THEN** each resolves to a typed object linked to the object whose
  changes it registers, with queryable node and key columns

#### Scenario: Service mapping mismatch
- **WHEN** a non-zero service DBNames entry has no matching
  SchemaStorage declaration by alias and number
- **THEN** resolution records a typed finding instead of silently
  dropping the entry

### Requirement: Merge extension declarations into owning objects
Given the extension side of Config and DBNames, resolution SHALL merge
extension-added attributes into the owning object's queryable fields,
mapped to the extension's physical columns, and SHALL record their
extension origin. Extension tables that mirror a declared base object
SHALL count as declared.

#### Scenario: Extension-added attribute
- **WHEN** an extension adds an attribute to a configuration object
- **THEN** the resolved object exposes that attribute as a queryable
  field mapped to the extension table's column

#### Scenario: Extension field-number collision
- **WHEN** an extension maps an existing base `Fld` number to a
  different GUID
- **THEN** the base mapping is retained, the conflicting extension
  field is rejected, and resolution records a typed finding

#### Scenario: Report silence for supported families
- **WHEN** a base with extensions and service tables is resolved with
  extension inputs supplied
- **THEN** the resolution report lists only genuinely unknown tables

### Requirement: Parse reference dumps without spurious findings
Decoding and resolution SHALL be exercised against whole `DBNames` and
`SchemaStorage` dumps captured from reference bases, and SHALL neither
fail nor emit findings that do not correspond to a real mismatch.

#### Scenario: Shared and zero GUID entries
- **WHEN** a real `DBNames` resource contains many entries that share an
  owner GUID and many entries carrying the all-zero GUID
- **THEN** decoding succeeds, the all-zero entries resolve to no object,
  and no duplicate-GUID finding is produced for either group

#### Scenario: Complete column-tag coverage
- **WHEN** a real `SchemaStorage` resource is projected
- **THEN** every declared column type tag is recognized and no
  unknown-column-tag or invalid-declaration finding is produced

#### Scenario: Cross-provider equivalence
- **WHEN** the same logical configuration is resolved from a PostgreSQL
  dump and from an MSSQL dump
- **THEN** shared objects resolve to equivalent canonical names,
  physical names, and field sets

### Requirement: Detect the storage layout before acquisition
Before reading DBNames, the application adapters SHALL determine with one
SELECT-only catalog query that cannot fail whether `Params` and `Config`
carry a `PartNo` column, whether `ConfigCAS` and `_ExtensionsRestruct` exist,
and whether `SchemaStorage` exists. The core SHALL expose the result as a
`StorageLayout` and SHALL select the matching query variant for every
acquisition statement. Absent extension tables SHALL be treated as "no
extensions" without issuing their queries; an absent `SchemaStorage` SHALL
produce a typed error before any further statement.

#### Scenario: Platform 8.2 base
- **WHEN** `Config` has no `PartNo` column and `ConfigCAS` does not exist
- **THEN** DBNames and Config are read with the legacy variants, extension
  readers return empty lists, and metadata resolves normally

#### Scenario: Modern base
- **WHEN** `Params`, `Config`, and `ConfigCAS` carry `PartNo`
- **THEN** the multi-part variants are used and every statement remains
  SELECT-only

#### Scenario: Base without SchemaStorage
- **WHEN** the catalog has no `SchemaStorage` table
- **THEN** acquisition fails with a typed metadata error naming the missing
  table instead of a database error

### Requirement: Assemble multi-part resources
When a file table carries `PartNo`, the adapters SHALL read every part of a
resource ordered by name and part number and SHALL concatenate `BinaryData`
in ascending `PartNo` before decoding. Parts SHALL be numbered contiguously
from zero; a gap or a sequence that does not start at zero SHALL be a data
error naming the resource. Without `PartNo` a resource SHALL be exactly one
row.

#### Scenario: Three-part descriptor
- **WHEN** a bare-GUID Config resource is stored as parts 0, 1, and 2
- **THEN** the decoder receives one compressed payload equal to the
  concatenation of the three parts in order

#### Scenario: Missing part
- **WHEN** a resource has parts 0 and 2 but no part 1
- **THEN** acquisition fails with a data error naming the resource and the
  missing part

### Requirement: Acquire authoritative 1C metadata from Microsoft SQL Server
The application SHALL read DBNames from `Params`, assembled GUID-named Config
resources from `Config`, the current schema from `SchemaStorage`, and live
tables, columns, and ordered index keys from the SQL Server `dbo` catalog using
fixed SELECT-only queries supplied by the core library. Returned resources
SHALL be decoded and resolved by the same deterministic core APIs as PostgreSQL.

#### Scenario: SQL Server DBNames and Config
- **WHEN** `metadata mssql` connects to a supported 1C SQL Server database
- **THEN** it reads binary DBNames and Config resources without converting or
  truncating their bytes

#### Scenario: SQL Server live catalog
- **WHEN** the database contains physical 1C tables and indexes in `dbo`
- **THEN** metadata resolution receives their case-preserved names, normalized
  type declarations, uniqueness flags, and key columns in ordinal order

#### Scenario: Acquisition safety
- **WHEN** all MSSQL metadata query definitions are inspected
- **THEN** every statement is SELECT-only and scoped to the connected database

### Requirement: Read the SQL Server 1C year offset
The MSSQL application provider SHALL read `dbo._YearOffset.Offset`, accept the
1C values 0 and 2000, and pass the value to MSSQL query compilation.

#### Scenario: Offset 2000 infobase
- **WHEN** `_YearOffset.Offset` is 2000
- **THEN** projected physical datetime values are shifted back by 2000 years
  and logical date literals used for database filtering are shifted forward by
  2000 years

### Requirement: Resolve extension attributes from the restructure resource
Given the extension restructure resource
(`_ExtensionsRestruct._restructData`), resolution SHALL map each
extension-added attribute to its physical extension column, expose it as
a queryable field of the owning object with its logical name and
extension origin, and record its type. Malformed restructure records
SHALL be reported, not panicked on, and SHALL NOT drop the surrounding
object.

#### Scenario: Extension attribute becomes queryable
- **WHEN** a base is resolved together with an extension whose
  restructure declares an attribute on an existing object
- **THEN** the owning object exposes that attribute as a queryable field
  mapped to the extension table's physical column, and a query selecting
  it compiles on both dialects instead of failing with a missing-field
  diagnostic

#### Scenario: Wildcard includes extension attributes
- **WHEN** a query selects all fields of an extended object
- **THEN** the compiled projection includes the extension attribute
  columns from the extension table

#### Scenario: Malformed restructure record
- **WHEN** an extension restructure record cannot be interpreted
- **THEN** resolution records a typed finding and the object's remaining
  fields still resolve

### Requirement: Acquire predefined-value metadata

The application adapters SHALL load assembled bare-GUID Config resources,
assembled `<guid>.1c` resources and assembled `<guid>.9` resources. The
core SHALL decode only verified predefined-value rows — `{2, <index>,
<column count>, {"#", <type>, {1, <guid>}}, …}` with the name in the
first string column — and associate every value with the GUID encoded in
its file name and with the resource kind it came from. Resolution SHALL
keep `.9` values for charts of accounts only and `.1c` values for the
other kinds only. Other Config suffixes SHALL remain excluded.

#### Scenario: Catalog predefined values
- **WHEN** `<catalog-guid>.1c` contains verified predefined rows
- **THEN** each exact symbolic name and stable GUID is associated with that
  catalog without reading catalog business rows

#### Scenario: Predefined accounts
- **WHEN** `<chart-guid>.9` contains the rows measured on the UNF chart
  `Управленческий`
- **THEN** each account's symbolic name and GUID is associated with the
  chart, and a `.9` resource of an object that is not a chart of
  accounts yields no value

#### Scenario: Unrelated suffix resource
- **WHEN** a Config file has a suffix other than `.1c` or `.9`
- **THEN** predefined-value decoding returns no values and does not interpret
  the payload as metadata

### Requirement: Resolve predefined values deterministically

The metadata snapshot SHALL index exact normalized predefined names by owning
object. Enumeration child descriptors and catalog `.1c` rows SHALL share the
same lookup contract. Missing and ambiguous values SHALL remain distinct typed
outcomes.

#### Scenario: Enumeration value
- **WHEN** a child descriptor belongs to a resolved enumeration resource
- **THEN** its metadata GUID and name are indexed under that enumeration

#### Scenario: Ambiguous value
- **WHEN** two values normalize to the same name under one owner
- **THEN** lookup reports ambiguity instead of selecting one by source order

### Requirement: Convert metadata GUIDs to 1C storage bytes

The core SHALL convert canonical UUID fields `a-b-c-d-e` to physical 1C byte
order `d + e + c + b + a` without changing byte order inside a field.

#### Scenario: Known enumeration GUID
- **WHEN** GUID `d2f8bde9-fadd-4be8-9022-249e3a1ac4b9` is converted
- **THEN** the bytes are `9022249e3a1ac4b94be8faddd2f8bde9`

### Requirement: Read the live PostgreSQL catalog on servers before 9.4
The PostgreSQL adapter SHALL read `server_version_num` inside the read-only
transaction and SHALL use a catalog statement without `LATERAL` or
`WITH ORDINALITY` when the server is older than 9.4. Both statements SHALL
return the same `(tag, table, name, detail, columns)` rows with index columns
in key order.

#### Scenario: PostgreSQL 9.2
- **WHEN** the server reports `server_version_num` below 90400
- **THEN** the adapter lists tables, columns, and ordered index keys through
  the legacy statement

#### Scenario: Modern server
- **WHEN** the server reports 9.4 or newer
- **THEN** the adapter uses the `LATERAL` statement and the resolved snapshot
  is identical to the legacy statement's result

### Requirement: Decode common-attribute separation settings
The metadata decoder SHALL project, from a bare-GUID Config resource whose
class id is the common-attribute class, the separated-data-use mode
(`Independent` or `IndependentAndShared`), the GUID of the session
parameter bound as the separator value, and the GUID of the session
parameter bound as the use flag. Resolution SHALL attach the settings to
the separator field, translating the GUIDs into the session parameter
names found in their own descriptors, and SHALL expose every separator
field through `MetadataSnapshot::separators`. A separator whose resource
does not match the layout SHALL resolve as `IndependentAndShared` without
bindings and SHALL be reported as a `SeparatorSettingsMissing` finding.

#### Scenario: Bound BSP separator
- **WHEN** the common attribute `ОбластьДанныхОсновныеДанные` references
  the session parameters `ОбластьДанныхЗначение` and
  `ОбластьДанныхИспользование`
- **THEN** its field carries mode `IndependentAndShared`, value parameter
  `ОбластьДанныхЗначение`, and use parameter `ОбластьДанныхИспользование`

#### Scenario: Truncated resource
- **WHEN** a separator's Config resource ends before the binding
  references
- **THEN** resolution succeeds, the field carries no bindings, and the
  report lists a `SeparatorSettingsMissing` finding naming the attribute

### Requirement: Document journals are a resolved kind
`DocumentJournal` SHALL be a resolved metadata kind: its DBNames alias is
`DocumentJournal` and its physical tables carry the `_DocumentJournal`
prefix.

#### Scenario: Journal in DBNames
- **WHEN** DBNames declares an object under the `DocumentJournal` alias
- **THEN** the snapshot resolves it as a document journal bound to its
  `_DocumentJournal<n>` table

### Requirement: Filter criteria are decoded from Config
A Config resource that declares a filter criterion SHALL be decoded into
the criterion's name and the GUIDs of the fields it searches, and the
snapshot SHALL look a criterion up by name.

#### Scenario: Criterion resource
- **WHEN** the Config resource of a filter criterion is parsed
- **THEN** its name and content field GUIDs are available on the snapshot

### Requirement: Reference targets from the Config type description
The Config parser SHALL read, for the object a resource describes, the
reference type other objects name it by, and, for every attribute, the
reference types its type description names. A field whose SchemaStorage
target is unnamed SHALL take its reference targets from that description,
so a dereference reaches the tables the field may hold and no others. When
the description names anything that is not a stored object, the list SHALL
stay empty rather than narrow the field to a part of its targets.

#### Scenario: A composite attribute names its targets
- **WHEN** a Config resource declares an attribute with two reference
  types
- **THEN** both reference types are read into the attribute's descriptor

#### Scenario: Dereferencing a composite field
- **WHEN** a query dereferences a field whose SchemaStorage target is
  unnamed
- **THEN** only the tables its type description names are joined

#### Scenario: A type description beyond the stored objects
- **WHEN** the description names a type that no stored object carries
- **THEN** the field declares no targets and keeps its previous resolution

### Requirement: Reference categories in a type description
A reference type that names a kind rather than one object SHALL resolve to
every object of that kind, and the category of every reference SHALL
resolve to every reference object of the configuration. A description
mixing such a category with named objects SHALL resolve to the union.

#### Scenario: A field typed as any business process
- **WHEN** a field whose type description names the business-process
  category is dereferenced
- **THEN** every business process of the configuration is joined under its
  own type guard

### Requirement: Preserve accounting-register field purpose
The decoder SHALL recognize the accounting-register dimension, resource
and attribute collections of a Config descriptor by their collection
GUIDs (measured on 8.3.27) and SHALL expose the purpose on the resolved
field together with the balance flag of a dimension or resource, read
from the field's collection entry. It SHALL NOT infer the purpose or the
flag from physical column names. A physical `Fld<N>Dt`/`Fld<N>Ct` column
SHALL be attributed to field `N`.

#### Scenario: Balance and non-balance resources
- **WHEN** a register declares the balance resource `Сумма` and the
  non-balance resource `СуммаВал`
- **THEN** both resolve as accounting-register resources, the first with
  the balance flag set and the second without it

#### Scenario: Unknown collection
- **WHEN** a field descriptor sits in a collection the decoder does not
  recognize
- **THEN** its purpose stays unknown rather than guessed

### Requirement: Expose the chart of accounts of a register
The decoder SHALL read the chart of accounts an accounting register is
bound to from the register's class list (the first identifier after
the register's header, measured on 8.3.27) and SHALL expose it on the
resolved object.

#### Scenario: Register bound to a chart
- **WHEN** the UNF register `Управленческий` is resolved
- **THEN** its object carries the identity of `ПланСчетов.Управленческий`

### Requirement: Decode predefined items of charts of characteristic types
The application adapters SHALL also load `<guid>.7` resources, and the
core SHALL decode their verified predefined rows as it decodes `.1c`
and `.9` rows, keeping the values for charts of characteristic types
only (measured on the demo Бухгалтерия предприятия base: the `.7`
suffix of other classes carries other content).

#### Scenario: Kinds of extra dimensions
- **WHEN** `<chart-guid>.7` of `ВидыСубконтоХозрасчетные` is decoded
- **THEN** `Контрагенты` and the other kinds are associated with the
  chart by name and GUID

### Requirement: Resolve the extra-dimension values table
The `AccRgED` DBNames entry of an accounting register SHALL resolve to a
service object owned by the register, with its physical table and
declared columns.

#### Scenario: Owned by the register
- **WHEN** the demo register `Хозрасчетный` is resolved
- **THEN** an `AccountingExtraDimensions` object owned by it names
  `_AccRgED<N>`

### Requirement: Predefined accounts with subaccounts
A row of a predefined-item resource whose element count exceeds the
column count plus the header and trailer — an account with subaccounts
in a `.9` resource — SHALL yield its predefined value like a leaf row,
and the rows nested in its trailer SHALL be read as well.

#### Scenario: Account 50 with subaccounts
- **WHEN** the `.9` resource holds `{2,124,13,{"#",T,{1,G}},{"S","Касса"},…,1,{1,6,{2,125,13,…}}}`
- **THEN** `Касса` and the nested accounts resolve as predefined values

### Requirement: Extra-dimension kind table field names
The standard columns of a chart's extra-dimension kinds table SHALL be
addressable as `ВидСубконто` (`DimKind`) and `ТолькоОбороты`
(`TurnoverOnly`) beside `НомерСтроки`.

#### Scenario: Kinds of an account
- **WHEN** `ВЫБРАТЬ ВС.ВидСубконто, ВС.ТолькоОбороты ИЗ ПланСчетов.Хозрасчетный.ВидыСубконто КАК ВС` is compiled
- **THEN** the columns `_dimkindrref` and `_turnoveronly` are projected

### Requirement: Project the roles collection while parsing
A bare-GUID Config resource SHALL report, in `ParsedConfigResource.roles`,
the role identifiers listed by the roles collection
`09736b02-9cac-4e3f-b4f7-d3e9576ab948` it carries, and an empty list
otherwise; a resource that is not a bare GUID SHALL report none.

#### Scenario: Configuration root
- **WHEN** the root resource carries `{09736b02-…, 2, <guid1>, <guid2>}`
- **THEN** the parsed resource lists exactly those two identifiers

### Requirement: Acquire the rights resources of named roles
The library SHALL provide, for both providers and both storage layouts,
a SELECT statement reading the `<guid>.0` Config resources of a given
list of role identifiers only — `(file name, part, data)` rows ordered by
file name and part — because a base stores tens of thousands of `.0`
resources of other objects. The identifiers are typed `Guid`s, so the
statement text carries no untrusted input.

#### Scenario: Two roles on PostgreSQL
- **WHEN** the statement is built for two identifiers on the modern layout
- **THEN** it reads `config` with `rtrim(filename::text) IN ('<g1>.0', '<g2>.0')`
  ordered by file name and part

### Requirement: Acquire the information-base users
The library SHALL provide, for both providers, a SELECT statement reading
`v8users` — name, description, operating-system login, the show-in-list,
standard-authentication and administrative flags, and `Data` — ordered by
name, with the flags in a form both providers answer alike; a statement
probing whether the table has the `Email` column, answering `1` or `0`;
and a statement reading the same columns with the e-mail after `Data`,
for a base whose table has it.

#### Scenario: PostgreSQL
- **WHEN** the users statement is read on PostgreSQL
- **THEN** it selects from `v8users` ordered by `name`

#### Scenario: E-mail column probed
- **WHEN** the probe answers `1`
- **THEN** the application reads the users with the statement carrying
  the e-mail, and with the other one otherwise

### Requirement: The snapshot carries the roles of the configuration
`MetadataSnapshot` SHALL accept the role identifiers projected from the
configuration root through `attach_roles` and answer them through
`roles`; `RoleCatalog::from_snapshot` SHALL name them from the snapshot's
descriptors. `object_query_name` SHALL spell a metadata object as a
query names it — `Справочник.Номенклатура`, `Документ.Заказ.Товары` for a
tabular section — or answer nothing for a kind a query cannot name.

#### Scenario: Roles attached
- **WHEN** two role identifiers are attached to a snapshot whose
  descriptors name them
- **THEN** the catalog built from the snapshot lists both by name

#### Scenario: Query name of a tabular section
- **WHEN** the object of a tabular section `Товары` of `Документ.Заказ` is
  named
- **THEN** the name is `Документ.Заказ.Товары`

### Requirement: Read a value a column stores
A `ХранилищеЗначения` column carries the stored value itself, or the
reference to the parts the platform keeps apart — a record starting with
`STORHDR`, carrying the sixteen-byte key of the content and its length.
The library SHALL read that reference, SHALL provide, for both providers,
a statement reading the parts of that content from the platform table
`binarydata` in the order of their offsets, and SHALL decode the content —
the column's own bytes, or the concatenated parts — into the serialized
value: a ten-byte header, an optional byte-order mark, and the brace
serialization, raw-deflated when the column compresses it. A column
holding anything else SHALL answer that it is no such reference, without
an error.

#### Scenario: A stored map
- **WHEN** a column holds a `STORHDR` reference and the parts of its
  content spell `{"#",<guid>,{N,{{"S","Ключ"},{"S","Значение"}}…}}`
- **THEN** the value decodes and its entries answer `Ключ` with
  `Значение`

#### Scenario: The value in the column
- **WHEN** the column holds the content itself, as SQL Server keeps it
- **THEN** it is no reference, and the content decodes as it stands

#### Scenario: Not a stored value
- **WHEN** the column is empty or holds other bytes
- **THEN** reading the reference answers none

### Requirement: Read the resources of a configuration extension
The library SHALL read the content-addressed store of the configuration
extensions: `_ExtensionsInfo` names every extension and carries, in
`ExtensionZippedInfo` after a four-byte marker, the twenty-byte key of
its root resource; the store `ConfigCAS` holds every resource under the
lower-case hexadecimal of its key; and the root resource lists the
resources of the extension as pairs of a name and the base64 of the key
of its content. The library SHALL provide, for both providers, a
statement probing whether the base carries `_ExtensionsInfo`, a statement
reading the extensions, and a statement reading the parts of one stored
resource by its key.

The statement reading the extensions SHALL answer, for each extension and
in ascending `_ExtensionOrder`: the reference `_IDRRef` that identifies
it, that order, the name `_ExtName`, and the `_ExtensionZippedInfo`
record.

A resource that carries several records one after another — the root
does — SHALL be parsed into the sequence of its records.

`_ExtensionZippedInfo` SHALL decode into a typed record rather than being
treated as opaque: after the marker and the root key it is a
tag-length-value stream carrying the synonym of the extension as a
UTF-16 string and its version as an ASCII string.

Whether the base applies the extension SHALL be answered only from the
shape it was measured in: a record ending in the terminator, with the
flag three bytes from its end, `0x82` where the base applies the
extension and `0x81` where it does not. A record of any other shape, or
carrying any other value there, SHALL answer that the activity is
**unknown**. Decoding SHALL NOT derive the flag by scanning for
high-bit bytes: a length-bearing tag the decoder does not know carries
payload bytes indistinguishable from flags, and reading one of those as
the flag would report an extension the base applies as inactive.

Decoding SHALL answer `None` only when the record is too short to carry
the marker and the root key. A stream that ends inside a field, or
carries a tag the decoder does not know, SHALL answer the root key and
whatever was decoded before it, with the activity unknown.

#### Scenario: The index of an extension
- **WHEN** the root resource of `_ДемоРасширение` is parsed
- **THEN** it answers 169 resources, among them
  `262144f7-02b6-4906-89fd-297cc72fe383.0` with the key of the rights of
  that role

#### Scenario: A blob that is no extension record
- **WHEN** `ExtensionZippedInfo` is shorter than its marker and key
- **THEN** reading the root key answers none

#### Scenario: The record of an extension
- **WHEN** the `_ExtensionZippedInfo` of `_ДемоРасширение` is decoded
- **THEN** the record answers its root key, its version and its synonym

#### Scenario: A tag the decoder does not know
- **WHEN** the stream carries an unknown length-bearing tag whose payload
  bytes have the high bit set
- **THEN** the activity is unknown, and no payload byte is read as the
  flag

#### Scenario: A field that ends early
- **WHEN** the stream ends inside a string the decoder does know
- **THEN** the root key and what was decoded before it are answered, and
  the activity is unknown

#### Scenario: An extension the base does not apply
- **WHEN** the records of two extensions of one base, alike but for the
  platform applying one and not the other, are decoded
- **THEN** they differ in the root key, in the synonym naming them apart
  and in that one flag, and only the second is read as inactive

#### Scenario: A record carrying nothing after the key
- **WHEN** the record stops right after the root key
- **THEN** the key is answered, the synonym and the version are absent,
  and the activity is unknown

### Requirement: Expose localized synonyms and comments on resolved metadata
Resolution SHALL carry the localized synonyms and the descriptor comment of
a `Config` descriptor onto the metadata object or field it names, in the
source order the descriptor lists them. An object or field with no
descriptor, or one whose descriptor carries neither, SHALL expose an empty
synonym list and no comment rather than failing.

Both SHALL answer a synonym by language code, compared
case-insensitively, with surrounding whitespace trimmed and an empty
result reported as absent. Both SHALL answer a presentation for a
language: the synonym when there is one, otherwise the metadata name. The
snapshot SHALL answer the synonym and the presentation of an object
addressed by its identifier.

#### Scenario: Attribute synonym
- **WHEN** a bare-GUID resource contains `{1,0,<guid>},"КоррСчет",{2,"ru","Корр. счет"}`
- **THEN** the resolved field carries the `ru` synonym `Корр. счет`, and its
  Russian presentation is `Корр. счет` while its name stays `КоррСчет`

#### Scenario: Language without a synonym
- **WHEN** a descriptor carries only a `ru` synonym and the caller asks for
  `en`
- **THEN** the synonym is absent and the presentation falls back to the
  metadata name

#### Scenario: Blank synonym
- **WHEN** a descriptor carries a synonym whose text is empty or whitespace
- **THEN** it is reported as absent and the presentation falls back to the
  metadata name

#### Scenario: Descriptor comment
- **WHEN** a descriptor carries a comment after its synonyms
- **THEN** the resolved object or field carries that comment

#### Scenario: No descriptor
- **WHEN** a physical table resolves without a matching Config descriptor
- **THEN** the object carries no synonym and no comment, and its
  presentation is its metadata name when it has one

### Requirement: Fingerprint a configuration without reading it
Both providers SHALL offer a SELECT-only statement that answers one value
identifying the current content of the `Config` resources of the
configuration. The value SHALL be computed by the server from a hash of
each matched resource, combined in an order the server does not vary, and
SHALL NOT transfer resource content to the client. The statement SHALL
match the same resources the acquisition statements read, on both storage
layouts, and SHALL be listed among the provider's acquisition statements.

Two reads of an unchanged base SHALL answer the same value. A change to
any matched resource SHALL change it, including a rewrite that leaves the
resource the same length.

#### Scenario: Unchanged base
- **WHEN** the statement runs twice against a base nobody wrote to
- **THEN** both runs answer the same value

#### Scenario: Rewritten resource
- **WHEN** one `Config` resource is replaced by different content of the
  same length
- **THEN** the value differs from the one read before the rewrite

#### Scenario: One round trip
- **WHEN** an application asks whether a configuration changed
- **THEN** it runs one statement and reads one row, with no resource
  content on the wire

#### Scenario: Both layouts
- **WHEN** the base stores resources in parts and when it stores each in a
  single row
- **THEN** the statement runs on both and covers the same resources the
  acquisition statements read

### Requirement: Expose the fingerprint of a loaded snapshot
`SnapshotFingerprint` and `MetadataSnapshot::fingerprint` SHALL be public,
so that an application can confirm a reloaded snapshot is the one a
prepared query was compiled against. The value SHALL remain a property of
a loaded snapshot: it says nothing about the base until the base is read,
and it is not the statement above.

#### Scenario: Confirming a reload
- **WHEN** an application reloads metadata and compares the fingerprint
  with the one it held
- **THEN** equal values mean the prepared queries it holds still match
#### Scenario: Snapshot mismatch
- **WHEN** a prepared query is compiled against a snapshot with a
  different fingerprint
- **THEN** compilation fails with the snapshot-mismatch diagnostic, as it
  does today

### Requirement: Acquire every resource of the Config table
Both providers SHALL offer SELECT-only statements reading every row of
the `Config` table as `(name, part, data)`, ordered by name and part, in
a variant for each storage layout: the multi-part variant orders by
`PartNo` and returns it, and the legacy variant reports part zero for the
single row a resource has. The statements SHALL carry no name filter, so
that a resource the acquisition filter rejects — a name that is not a
bare GUID or a GUID with `.1c`, `.9` or `.7` — is read like any other.
Each provider SHALL also offer the matching totals statement counting the
distinct resources and the compressed bytes of every part, and both
statements SHALL be listed among the provider's acquisition statements.

Parts SHALL be assembled by the rule that already governs multi-part
resources: contiguous from zero, concatenated in ascending part order,
and a gap, a repeat or a start after zero SHALL be a data error naming
the resource.

#### Scenario: A resource outside the acquisition filter
- **WHEN** the table carries a resource whose name is not GUID-shaped
- **THEN** the whole-table statement returns it and the filtered
  acquisition statement does not

#### Scenario: A resource stored in parts
- **WHEN** a resource is stored as parts 0, 1 and 2
- **THEN** the whole-table read answers one resource whose bytes are the
  three parts concatenated in order, and answers it once

#### Scenario: A broken part sequence
- **WHEN** a resource has parts 0 and 2, or part 0 twice, or starts at
  part 1
- **THEN** the read fails with a data error naming that resource and the
  part that was expected

#### Scenario: Legacy layout
- **WHEN** the base has no `PartNo` column
- **THEN** the legacy variant reads each resource as one row reported as
  part zero, and the result is the same shape as on a modern base

### Requirement: Name the Config resources metadata resolution decodes
The core SHALL expose one predicate answering whether a `Config` resource
name is one metadata resolution decodes: a bare GUID, or a GUID followed
by `.1c`, `.9` or `.7`. The predicate SHALL match exactly the names the
filtered acquisition statements of both providers select, so that a read
of the whole table and a filtered read decode the same set of resources.

A name the predicate rejects SHALL NOT be handed to the resource decoder,
and SHALL still be counted towards the progress a read reports.

#### Scenario: The shapes the statements match
- **WHEN** the predicate is asked about a bare GUID and about the same
  GUID with `.1c`, `.9` and `.7`
- **THEN** it answers yes to each

#### Scenario: A name no statement matches
- **WHEN** the predicate is asked about `DBNames`, about a GUID with
  another suffix, or about a name that is not a GUID
- **THEN** it answers no

### Requirement: Read what the extensions table records about an extension
The library SHALL provide, for both providers, a statement probing whether
`_ExtensionsInfo` carries `_ExtensionScope` and
`_UsedInDistributedInfoBase`, and a statement reading the extensions that
answers, for each extension and in ascending `_ExtensionOrder`: the
reference `_IDRRef`, that order, the name `_ExtName`, the
`_ExtensionZippedInfo` record, the `_ExtensionScope` code as an integer,
and `_UsedInDistributedInfoBase` as the integer `0` or `1`. For a column
the probe did not find, the statement SHALL answer `NULL` in its place and
SHALL NOT name the column. The statement SHALL be built from fixed
fragments only.

#### Scenario: A current base
- **WHEN** both columns exist
- **THEN** the statement reads them and answers them as integers

#### Scenario: An older base
- **WHEN** neither column exists
- **THEN** the statement names neither and answers `NULL` for both

### Requirement: Decode the catalog of an extension configuration
The library SHALL answer the resource holding an extension's configuration
object from the extension's root index, where a record `{2,<guid>,…}`
names it, and SHALL decode that resource into the configuration's own
identifier and, in stored order, each class with the identifiers of the
objects the extension declares in it. The walk SHALL follow the measured
shape of the configuration root — a count of groups, each group a class
and its optionally versioned inclusion list, each inclusion list a count
of entries, each entry a class, a count and that many identifiers — and
SHALL answer an error for any entry of another shape rather than skip it.
Classes SHALL be answered by identifier; the library SHALL NOT name them.

#### Scenario: The catalog of `Расширение1`
- **WHEN** the configuration root of `Расширение1` of the demo base is
  decoded
- **THEN** catalogs answer `СтавкиНДС` and `Расш1_Справочник1`, roles
  answer `Расш1_ОсновнаяРоль`, and languages answer `Русский`

#### Scenario: A root index without a configuration record
- **WHEN** a root index carries only name/key pairs
- **THEN** no configuration root is answered

#### Scenario: A malformed entry
- **WHEN** an entry's count does not match the identifiers that follow it
- **THEN** decoding answers an error

### Requirement: Decode object headers and their links
The library SHALL return UUID and name for each recognized object header.
Let `<fields>` be `<name>,<synonym>,<comment>` and
`<tail>` be `<belonging>,<n>,(<guid>,<tag>)×n`.
- Version 3: `{3,{1,0,<id>},<fields>,<tail>,<extends>,<x>}`.
- Version 1: `{1,{0,0,<id>},<fields>,<tail>}`.

Belonging SHALL require exactly `n` pairs and use `0` for Own and `1`
for Adopted. Version 1 pairs SHALL contain a GUID and a scalar tag.
Only a version 3 adopted header with a non-nil `<extends>` SHALL yield
a link.

#### Scenario: A version 1 own header
- **WHEN** a version 1 own header has exactly the property pairs it counts, including zero pairs
- **THEN** the library returns Own and no link

#### Scenario: An adopted catalog and its attribute
- **WHEN** the description of `СтавкиНДС` in `Расширение1` is decoded
- **THEN** the catalog is adopted and extends
  `6a386de9-b78e-47cb-a7e8-864b52022b24`, its adopted attribute `Ставка`
  extends `9a871782-6f75-4078-a8f2-a33d9dcb8c7f`, and its own attribute
  `Расш1_Реквизит1` is own with no link

#### Scenario: Adopted by name
- **WHEN** an adopted object carries the nil identifier as `<extends>`
- **THEN** it is answered as adopted with no link

#### Scenario: An unfamiliar tail
- **WHEN** a header's tail is shorter than its pair count says
- **THEN** belonging and link are unknown, and the identifier and name are
  still answered

### Requirement: Acquire catalog standard attribute settings from Config
The library SHALL expose the configured code type, code length and description length on a catalog owner descriptor when the acquired Config layout is recognized. Zero lengths SHALL be preserved as configuration settings and SHALL NOT imply that a corresponding BSL object property is inaccessible. Unknown layouts SHALL remain unknown and SHALL NOT be inferred from SQL columns. Nested custom attributes SHALL NOT inherit their owner settings.

#### Scenario: Numeric code and zero description length
- **WHEN** the acquired catalog descriptor declares numeric Code with length 9 and Description length 0
- **THEN** its standard settings contain Number, 9 and 0

#### Scenario: String code
- **WHEN** a recognized catalog descriptor declares string Code
- **THEN** its standard settings contain String and the acquired lengths

#### Scenario: Unknown layout
- **WHEN** the catalog settings are truncated or contain an unknown code type
- **THEN** standard settings are absent instead of guessed

### Requirement: Acquire catalog default presentation from Config
The library SHALL expose the configured catalog default presentation as AsCode or AsDescription when the acquired owner Config layout and setting are recognized. The setting SHALL NOT be derived from code type or attribute lengths. An unknown setting or layout SHALL remain unknown. Nested custom descriptors SHALL NOT inherit the owner presentation.

#### Scenario: Code presentation
- **WHEN** a recognized catalog owner declares DefaultPresentation AsCode
- **THEN** the acquired descriptor exposes AsCode

#### Scenario: Description presentation
- **WHEN** a recognized catalog owner declares DefaultPresentation AsDescription
- **THEN** the acquired descriptor exposes AsDescription

#### Scenario: Unknown setting
- **WHEN** the acquired catalog default presentation is absent or unrecognized
- **THEN** the descriptor does not invent a presentation from CodeType or lengths

### Requirement: Acquire complete own catalog attribute membership
The library SHALL expose an optional complete list of own catalog attribute GUIDs on the acquired catalog owner descriptor, in configuration order. A recognized empty collection SHALL produce an empty list. Unknown or incomplete membership SHALL remain unknown rather than returning a partial list. Tabular-section attributes, common attributes and nested descriptors SHALL NOT be reported as own membership. Membership SHALL NOT be inferred from SQL or source code.

#### Scenario: Own and tabular attributes
- **WHEN** a catalog declares eight own attributes and three tabular-section attributes
- **THEN** its owner list contains the eight own GUIDs in native order and excludes the three tabular GUIDs

#### Scenario: Known empty membership
- **WHEN** a recognized catalog declares an empty own collection
- **THEN** its owner list is present and empty

#### Scenario: Incomplete membership
- **WHEN** the own collection count or any entry cannot be validated
- **THEN** the owner membership is absent rather than partial

### Requirement: Acquire configured catalog hierarchy flag
The library SHALL expose the configured Hierarchical flag as an optional boolean on a recognized acquired catalog owner descriptor. Unknown values or layouts SHALL remain unknown. Nested descriptors SHALL NOT inherit the owner flag. The flag SHALL NOT be inferred from SQL, other catalog settings or BSL source and SHALL NOT implement object setter or saving policies.

#### Scenario: Hierarchical catalog
- **WHEN** a recognized catalog owner declares Hierarchical=true
- **THEN** its descriptor exposes true

#### Scenario: Nonhierarchical catalog
- **WHEN** a recognized catalog owner declares Hierarchical=false
- **THEN** its descriptor exposes false

#### Scenario: Unknown flag
- **WHEN** the hierarchy setting is missing or unrecognized
- **THEN** the descriptor exposes no flag instead of guessing false

### Requirement: Complete catalog tabular section identities
The SDK SHALL expose an optional ordered list of own tabular section GUIDs on the owning catalog descriptor from recognized native Config structure. Nested fields SHALL NOT be included. Unknown, incomplete or duplicate collections SHALL yield None.

#### Scenario: Complete native collection
- **WHEN** a recognized catalog contains a complete tabular section collection
- **THEN** the owner exposes all section GUIDs in native order and nested descriptors expose None

#### Scenario: Known empty collection
- **WHEN** the recognized collection declares zero entries
- **THEN** the owner exposes Some of an empty list

#### Scenario: Unverifiable membership
- **WHEN** an entry header, count or uniqueness cannot be verified
- **THEN** the owner exposes None without guessing membership

### Requirement: Acquire document runtime metadata
The SDK SHALL acquire measured document numbering, complete own attribute and tabular-section identities, and typed filling settings from recognized Config resources. Unknown settings and incomplete membership SHALL remain unknown. All declared reference types SHALL be preserved, including named sets; unresolved named declarations SHALL NOT be reported as complete.

#### Scenario: Native document has mixed attributes
- **WHEN** a recognized document declares multiple reference types, ValueStorage and filling values
- **THEN** its acquired descriptors preserve the full declaration and distinguish unknown filling values from known undefined values

#### Scenario: Incomplete collection
- **WHEN** any membership count or entry cannot be verified
- **THEN** the collection is absent rather than partial

### Requirement: Acquire catalog selection metadata
The SDK SHALL expose complete ordered catalog owner GUIDs and measured attribute indexing with distinct disabled, enabled and enabled-with-additional-ordering states. Unknown layouts SHALL remain unknown.

#### Scenario: Subordinate catalog
- **WHEN** a recognized catalog names verified owners
- **THEN** their metadata GUIDs are exposed in configuration order

#### Scenario: Unknown owner or indexing shape
- **WHEN** the acquired shape cannot be verified
- **THEN** no default or partial result is invented

### Requirement: Resolve acquired named declarations without narrowing
Metadata snapshot resolution SHALL expand known acquired named type declarations into every member and preserve qualifiers. Duplicate definitions, cyclic aliases or unknown member declarations SHALL remain unknown rather than exposing a partial list. Direct resource parsing SHALL retain the original named GUID; snapshot expansion SHALL happen once after all acquired descriptors are assembled.

#### Scenario: Event basis named type
- **WHEN** the document references the acquired basis definition containing 54 document and two catalog references
- **THEN** the snapshot descriptor contains all 56 reference members

#### Scenario: Cyclic named types
- **WHEN** named declarations form a cycle
- **THEN** the affected complete declaration is absent rather than recursively overflowing or dropping members

### Requirement: Acquire own tabular-section attributes
The metadata API SHALL expose `tabular_section_attributes: Option<Vec<Guid>>` on a tabular-section descriptor. A known list SHALL contain every directly owned attribute identity in configuration order, excluding document attributes and other sections. `Some([])` SHALL mean verified empty membership; unknown, duplicate or incomplete collection shapes SHALL produce `None`, without partial success. Attribute declarations and filling settings SHALL use the existing acquisition path and preserve unknown declarations.

#### Scenario: Independent ordered section fields
- **WHEN** a native document contains two sections with different attributes and one empty section
- **THEN** each section exposes exactly its own ordered identities and the empty section exposes `Some([])`

#### Scenario: Incomplete or unknown collection
- **WHEN** the count, header identities or collection shape cannot be completely verified
- **THEN** the section membership is `None` and no shortened list is returned

#### Scenario: Unknown declaration
- **WHEN** a known member has an unknown type declaration
- **THEN** membership remains known and the declaration remains `None`, rather than a fabricated empty type list

### Requirement: Acquire document register associations
The metadata API SHALL expose `document_registers: Option<Vec<Guid>>` on the own document descriptor, containing all register object identities from native RegisterRecords in configuration order. It SHALL preserve mixed register classes, SHALL NOT derive membership from SQL, resource names, generated types or incidental GUIDs, and SHALL NOT filter unsupported entries into a partial list. `Some([])` SHALL mean verified empty membership; unknown or incomplete measured shapes SHALL produce `None`.

#### Scenario: Native mixed register collection
- **WHEN** the measured document collection refers to multiple register classes
- **THEN** all own register identities are exposed in native configuration order

#### Scenario: Empty collection
- **WHEN** the measured collection has an exact zero count
- **THEN** the document exposes `Some([])`

#### Scenario: Unknown or incomplete collection
- **WHEN** the class or reference collection is unknown, truncated, duplicated or count-inconsistent
- **THEN** the document exposes `None`, without shortened membership

#### Scenario: Unrelated identities
- **WHEN** unrelated GUIDs occur outside the RegisterRecords collection
- **THEN** they do not enter the register membership

### Requirement: Acquire complete document numbering settings
The metadata API SHALL expose an optional complete configured numbering-settings value for an own document descriptor. An acquired value SHALL contain the measured NumberPeriodicity and either the numerator configuration-object GUID or verified absence of a numerator. Unknown, malformed or unmeasured values SHALL leave the entire numbering-settings acquisition unknown; unknown absence SHALL NOT be represented as a verified empty numerator. Existing number type, length and allowed-length acquisition SHALL remain unchanged. Acquisition SHALL NOT promise number reservation or shared-numerator runtime behavior.

#### Scenario: Measured periodicity and no numerator
- **WHEN** native XML and Config establish a supported periodicity and a nil numerator reference
- **THEN** the descriptor exposes that periodicity and a verified absent numerator inside an acquired settings value

#### Scenario: Shared numerator identity
- **WHEN** two native documents refer to the same document numerator
- **THEN** both expose the exact numerator configuration-object UUID, rather than a generated type or document UUID

#### Scenario: Unknown or incomplete settings
- **WHEN** the class shape, periodicity code or numerator representation is unknown or malformed
- **THEN** complete numbering settings are unknown, without a fabricated default or absence

#### Scenario: Existing number settings remain independent
- **WHEN** a document has known number type, length and allowed length but an unknown periodicity
- **THEN** existing number settings remain acquired while complete numbering settings remain unknown

### Requirement: Acquire measured buh catalog layout
The SDK SHALL acquire complete ordered own attribute identities and existing catalog runtime metadata from measured native Config class 56 with exactly 61 entries, subject to existing owner and collection validity checks. Unmeasured lengths SHALL remain unknown. A common module with the same name SHALL NOT acquire catalog membership.

#### Scenario: External users catalog
- **WHEN** the native buh ExternalUsers catalog has measured class 56/61
- **THEN** its eight own attribute identities are acquired in native XML order, including AuthorizationObject

#### Scenario: Unknown class length
- **WHEN** a class 56 catalog has an unmeasured class length
- **THEN** catalog membership and runtime metadata remain unknown

#### Scenario: Same-name common module
- **WHEN** a common module has the same name as a catalog
- **THEN** its descriptor does not acquire catalog membership

### Requirement: Enumeration reference identities
The SDK SHALL acquire the measured EnumRef TypeId as the enumeration object reference type. It SHALL NOT substitute the enumeration manager TypeId. Catalog and document reference identity projection SHALL retain its existing layout.

#### Scenario: Enumeration filling value
- **WHEN** a document filling value names an acquired enumeration reference type
- **THEN** the enum object reference identity matches that type and differs from the manager type

#### Scenario: Native enumeration corpus
- **WHEN** recognized enumeration resources are compared with native Designer XML
- **THEN** every acquired reference TypeId matches its native EnumRef TypeId

### Requirement: Common attribute usage
The SDK SHALL acquire measured common-attribute AutoUse and complete Content entries separately from own attribute membership. Every entry SHALL retain its object GUID and explicit usage. Declared types and qualifiers SHALL use the existing descriptor representation. Unknown or incomplete forms SHALL remain None; a verified empty Content SHALL remain an empty vector.

#### Scenario: Explicitly included common attribute
- **WHEN** a measured DontUse attribute explicitly includes a catalog
- **THEN** its Content entry and declared string qualifiers are available without adding it to catalog_attributes

#### Scenario: Automatic use with exclusions
- **WHEN** a measured Use attribute explicitly excludes objects
- **THEN** AutoUse and all exclusions are preserved without guessed defaults

#### Scenario: Incomplete content
- **WHEN** a Content count, entry or usage code is unsupported
- **THEN** the entire usage is unknown rather than a partial list

### Requirement: Catalog hierarchy type
The SDK SHALL acquire the measured typed catalog hierarchy mode independently from its existing hierarchical flag. The measured folders-and-items and items-only modes SHALL be distinguishable. Unknown forms or codes SHALL remain None. Existing complete catalog owner GUIDs SHALL retain their order and distinguish unknown from verified empty membership.

#### Scenario: Both native hierarchy modes
- **WHEN** recognized native catalogs use folders-and-items and items-only hierarchies
- **THEN** the corresponding distinct typed modes survive acquisition through MetadataSnapshot

#### Scenario: Nonhierarchical catalog
- **WHEN** a recognized catalog disables its hierarchical flag
- **THEN** its configured hierarchy mode remains independently acquired

#### Scenario: Catalog owners
- **WHEN** a recognized catalog has zero, one or multiple owners
- **THEN** the complete ordered owner GUID list survives acquisition

### Requirement: Acquired filling-check settings
The SDK SHALL expose measured DontCheck and ShowError settings for own attributes, tabular-section fields and common attributes through acquired descriptors. Unsupported forms or codes SHALL remain unknown. It SHALL expose a complete ordered catalog standard-attribute settings list with the owning descriptor; sparse, incomplete or unsupported settings SHALL NOT be returned as a complete list. No settings SHALL be inferred from values, lengths, object names or BSL source.

#### Scenario: Native attribute settings
- **WHEN** a recognized native field declares DontCheck or ShowError
- **THEN** its acquired setting matches the native XML and retains its field identity

#### Scenario: Complete standard settings
- **WHEN** a recognized catalog stores the measured complete standard property table
- **THEN** the acquired ordered list retains every standard name and its mode, on that catalog only

#### Scenario: Incomplete or unknown standard settings
- **WHEN** a standard property count, entry, mode or name is unsupported
- **THEN** the entire standard settings list is unknown without partial success or guessed defaults

### Requirement: Characteristic object settings
The SDK SHALL expose measured code and description lengths and qualified value types for recognized characteristic chart descriptors. Unknown or incomplete layouts and unknown type definitions SHALL remain unknown. Direct parsing SHALL preserve named type references; acquired snapshots SHALL expand them with the existing named type resolver. Existing catalog and document projections SHALL remain unchanged.

#### Scenario: Native qualified characteristic
- **WHEN** the measured class 34 native resource is parsed
- **THEN** lengths and value types match the native XML including qualifiers and order

#### Scenario: Unknown declaration
- **WHEN** a characteristic declaration contains an unsupported type
- **THEN** its settings remain unknown instead of returning a partial type list

### Requirement: Complete characteristic own attributes
The SDK SHALL expose a complete ordered collection of own attribute GUIDs for recognized characteristic charts, linked to descriptors with names and qualified declared types. A verified empty collection SHALL be an empty vector, whereas incomplete or unsupported collections SHALL remain unknown. Common attributes and tabular section fields SHALL NOT be included. Existing reference type identity SHALL represent the native reference TypeId.

#### Scenario: Native own attribute
- **WHEN** the measured chart contains its one own string attribute
- **THEN** the collection contains exactly its GUID and its descriptor retains the native name and string qualifiers

#### Scenario: Empty or corrupt collection
- **WHEN** a recognized collection is empty or incomplete
- **THEN** the former is a known empty vector and the latter is unknown

### Requirement: Complete business-process route points
The SDK SHALL expose the complete ordered native route-point membership of a recognized business process using existing GUID identities and explicitly retained ownership, including each member name and owner relationship. Verified empty membership SHALL remain distinct from unknown or incomplete membership. The generated route-point reference type identity SHALL be separate from owner and member identities. The acquisition order SHALL NOT imply BSL iteration order.

#### Scenario: Native complete control
- **WHEN** a recognized business process contains several named route points
- **THEN** every acquired member identity and name matches native XML dumped from the same configuration

#### Scenario: Known empty collection
- **WHEN** a recognized native business process contains no route points
- **THEN** its acquired collection is known empty rather than unknown

#### Scenario: Incomplete or unknown member
- **WHEN** any member or collection form is incomplete or unsupported
- **THEN** no partial collection is published as complete

#### Scenario: Separate owners and generated type
- **WHEN** two processes contain identically named points
- **THEN** ownership and member identities remain distinct even when copied members retain the same GUID, and neither replaces the generated reference type identity

### Requirement: Acquire business-process object metadata
The SDK SHALL expose optional measured number type, length and allowed-length settings, complete ordered own attribute and tabular-section GUID collections, and complete ordered canonical standard-attribute filling-check policies on business-process owner descriptors. Existing nested descriptors SHALL retain names, synonyms, qualified types, filling values and checking settings. Section attributes SHALL use existing ordered membership. Generated object and reference type identities SHALL remain distinct. Unknown, malformed, duplicate or incomplete collections SHALL be None; verified empty collections SHALL be Some(empty). Other owner kinds SHALL not receive these fields. Route-point behavior SHALL remain unchanged.

#### Scenario: Native business process has own fields and sections
- **WHEN** native configuration contains distinguishable ordered own attributes and section attributes
- **THEN** complete owner and section lists preserve configuration order and exclude each other's members

#### Scenario: Unknown or incomplete process metadata
- **WHEN** a required member is missing or a layout or setting code is unknown
- **THEN** the corresponding acquisition remains unknown without a shortened list or guessed default

#### Scenario: Acquired process survives snapshot construction
- **WHEN** recognized descriptors pass through snapshot construction or selective resource acquisition
- **THEN** acquired numbering, policies and complete member lists remain available

### Requirement: Acquire accumulation-register membership and kind
The SDK SHALL expose optional measured Balance or Turnovers kind and complete ordered own dimension and resource GUID collections on accumulation-register owner descriptors. Existing nested descriptors SHALL provide names, synonyms and qualified types. Kind SHALL NOT be inferred from physical storage. Unknown codes, malformed, duplicate, incomplete or unmeasured collections SHALL remain None; verified empty collections SHALL be Some(empty). Other object kinds SHALL receive None.

#### Scenario: Native register has ordered dimensions and resources
- **WHEN** a recognized native balance or turnover register declares several members
- **THEN** its measured kind and independently complete ordered dimensions and resources are retained without attributes or other owners' fields

#### Scenario: Malformed register collection
- **WHEN** a collection count disagrees or any member is missing or duplicated
- **THEN** the affected whole collection is unknown, never partially acquired

#### Scenario: Register survives acquisition
- **WHEN** recognized register descriptors pass through snapshot construction and selective acquisition
- **THEN** all already acquired kind and collection settings remain unchanged

### Requirement: Acquire data processor object metadata
The SDK SHALL expose optional complete ordered own attribute and tabular-section GUID collections and generated object type identity for measured data processor descriptions, including the retained BUH legacy class 16/12 with identity 1/7. Nested descriptors SHALL retain qualified types and section membership. Unknown, malformed, duplicate or incomplete collections SHALL remain None; verified empty collections SHALL be Some(empty). Other kinds SHALL not receive these fields.

#### Scenario: Native ordered legacy members
- **WHEN** the retained native BUH data processor resource is acquired
- **THEN** all four own attributes, its section and eleven section fields preserve native XML identity, order and types, with the measured object type identity

#### Scenario: Malformed legacy membership
- **WHEN** an owner identity is unsupported or a collection is malformed, truncated or duplicated
- **THEN** unsupported metadata remains unknown without publishing a prefix list

#### Scenario: Native ordered object members
- **WHEN** a native data processor declares distinguishable ordered fields and sections
- **THEN** acquired owner and section lists preserve order and separate ownership, and object type differs from manager type

#### Scenario: Empty and incomplete collections
- **WHEN** a collection is verified empty or any member is malformed, missing or duplicated
- **THEN** emptiness is known and incomplete membership is unknown without a partial list

#### Scenario: Selective acquisition retains object metadata
- **WHEN** selective acquisition discards source resource bytes
- **THEN** already acquired data processor fields, section membership and object type remain available

### Requirement: Acquire functional-option metadata
The SDK SHALL retain typed measured constant, catalog-attribute and information-register-resource location GUIDs, explicit privileged retrieval flags and complete ordered functional-option parameter Use links. Unknown, malformed or incomplete lists SHALL remain unknown without partial success. Known absence SHALL remain distinct from unknown forms. SDK SHALL NOT evaluate BSL.

#### Scenario: Native sources and parameters
- **WHEN** paired native XML and CF declare supported option sources, flags and parameter links
- **THEN** acquired descriptors retain those identities and values after source resource removal

#### Scenario: Unsupported parameter links
- **WHEN** any parameter link or list is invalid or incomplete
- **THEN** the whole list remains unknown

### Requirement: Acquire common-attribute runtime settings
The SDK SHALL distinguish measured DontUse and Separate modes independently of separation settings presence, preserve explicit Config usage settings and independently known conditional absence, and explicitly distinguish these settings from full platform content. Unsupported applicability, ordering and conditional forms SHALL remain unknown.

#### Scenario: Independent separation mode
- **WHEN** native controls declare different separation modes with settings present
- **THEN** acquired mode matches native metadata without inference from physical fields

#### Scenario: Explicit settings versus full content
- **WHEN** Config contains only explicit settings
- **THEN** the SDK does not publish that list as complete platform content or guess missing Auto entries

### Requirement: Acquire functional-option source constraints
The SDK SHALL retain measured catalog attribute ForItem, ForFolder and ForFolderAndItem usage and independent or recorder-subordinate information-register write mode, independently from measured nonperiodical or day periodicity. Unsupported codes SHALL remain unknown. These descriptors SHALL NOT implement option evaluation.

#### Scenario: Native source profiles
- **WHEN** independently dumped native XML and CF contain the supported source profiles
- **THEN** acquired settings preserve the native property values and source identity

#### Scenario: Unknown source profile
- **WHEN** a layout or setting code is unsupported
- **THEN** that property remains unknown without inference from physical tables

### Requirement: Acquire complete measured common-attribute composition
The SDK SHALL publish complete runtime content separately from explicit Config settings only when the full configuration inventory, separation mode and all applicable owner identities are acquired. For the measured native configuration profile it SHALL preserve ascending GUID iteration order, Auto for implicit content, explicit Auto/Use/DontUse, independently known Undefined and Boolean-constant conditional separation identity. In Separate mode constants SHALL participate and document journals and sequences SHALL not participate; in DontUse mode the inverse SHALL hold. Unknown inventory, missing applicable owners or unsupported nonempty external-source collections SHALL make the whole content unknown.

#### Scenario: Native applicability and iteration
- **WHEN** paired native CF/XML and runtime receipts enumerate supported configuration classes in each separation mode
- **THEN** complete acquired composition matches native identities, usage and iteration order, including implicit entries

#### Scenario: Explicit settings reordered
- **WHEN** two native controls reverse explicit Config Items
- **THEN** complete content retains the independently measured GUID order and conditional constant identity

#### Scenario: Incomplete acquired composition
- **WHEN** a required owner is missing or configuration inventory cannot be verified
- **THEN** no partial list is published as complete content

#### Scenario: Scheduled-job applicability
- **WHEN** native Separate and DontUse controls contain a disabled scheduled job
- **THEN** complete content includes its metadata identity only in Separate mode, without implementing or executing scheduled jobs

### Requirement: Acquire complete information-register source field membership
The SDK SHALL acquire complete ordered dimension and resource GUID collections for the measured information-register source profile. Unknown, malformed, duplicate, incomplete or unresolved members SHALL make that entire collection unknown rather than a partial list. Verified empty SHALL remain distinct from unknown.

#### Scenario: Native information-register collections
- **WHEN** paired native XML/CF contain counted dimension and resource collections
- **THEN** acquired source descriptors retain the complete membership independently of individual field-purpose labels and source resource retention

#### Scenario: Missing dimension or resource
- **WHEN** any member count, identity or acquired descriptor is missing
- **THEN** the entire affected collection remains unknown

### Requirement: Acquire the global conditional separation constant
The SDK SHALL retain the GUID reference to the common attribute global conditional separation constant independently of value/use parameter references and per-content conditions.

#### Scenario: Bound condition
- **WHEN** the measured Config descriptor binds a non-nil condition constant
- **THEN** acquired and resolved separator settings expose that GUID

#### Scenario: No condition
- **WHEN** the measured reference is nil
- **THEN** the settings expose no global condition

### Requirement: Acquire complete exchange plan own attributes
The SDK SHALL expose optional complete ordered own ExchangePlan attribute GUID membership from measured native Config shapes. Member descriptors SHALL retain existing declared types and qualifiers. Unknown owner or row shapes, malformed counts, duplicate members, and missing typed member descriptors SHALL leave the collection None without a shortened list. A verified empty collection SHALL be Some(empty). Membership SHALL NOT be inferred from SQL, source names, or unrelated descriptors.

#### Scenario: Acquire native own attributes
- **WHEN** the paired native ExchangePlan Config resource contains eight own attributes
- **THEN** their ordered GUIDs and typed descriptors match Designer XML and EDT

#### Scenario: Preserve uncertainty
- **WHEN** an owner, collection or typed member is unsupported, duplicated, malformed or incomplete
- **THEN** own attribute membership remains None

#### Scenario: Verify absence
- **WHEN** a supported native owner has a correctly counted empty own attribute collection
- **THEN** own attribute membership is Some(empty)

### Requirement: Preserve the selected user interface language identity
The decoded UserData SHALL expose the selected interface-language GUID from the measured 38-field user record. A selected GUID, a known nil GUID and an unsupported or incomplete layout SHALL remain distinguishable. InfoBaseUser returned through asynchronous and blocking acquisition SHALL preserve this value without additional SQL. No language SHALL be inferred from names, configuration defaults or operating-system locale.

#### Scenario: Native selected and default language
- **WHEN** the measured Russian, English and default-user records are decoded
- **THEN** their selected GUIDs match the native metadata and the default record carries a known nil GUID

#### Scenario: Unknown language structure
- **WHEN** the language has a wrong type or GUID, or the record layout is unsupported or incomplete
- **THEN** the language is unknown and previously decodable identity, names, roles and separator data are not discarded merely because the language is unknown

#### Scenario: Existing acquisition and confidentiality
- **WHEN** an ordinary user row is acquired
- **THEN** its decoded language is retained without mutating input bytes or exposing password hashes through the new API, Debug, errors or logs

### Requirement: Complete measured BUH characteristic attributes
The SDK SHALL recognize homogeneous measured 2/6 wrappers with supported 27/23 bodies in characteristic own-attribute collections, preserving all native identities, names, order and qualified types. Existing modern 3/8 support SHALL remain available. Unknown, mixed, malformed, duplicate or incomplete membership SHALL remain unknown rather than partial.

#### Scenario: Native BUH chart
- **WHEN** the retained ДополнительныеРеквизитыИСведения native resource is decoded
- **THEN** all 28 own attributes match paired XML including ВидСвойства and its enumeration reference type

#### Scenario: Unsupported or incomplete membership
- **WHEN** any count, wrapper, identity or recognized child type is invalid or missing
- **THEN** the entire own-attribute collection remains unknown

#### Scenario: Existing modern collection
- **WHEN** a complete homogeneous 3/8 collection is decoded
- **THEN** its ordered complete membership remains available

### Requirement: Fall back to measured current40 version2 document sections
When the existing section lookup is unknown and own attributes are complete, the decoder SHALL recognize the measured current40 version2 owner/section/field profile and preserve complete ordered section membership and qualified field declarations. It SHALL validate the complete newly supported set before publication.

#### Scenario: Whole native equipment-installation document
- **WHEN** the retained native document has its ten own attributes and two version2 sections with ten fields
- **THEN** all memberships, UUIDs, names, order and twenty qualified type rows match native XML

#### Scenario: Malformed fallback or missing complete owns
- **WHEN** owner/late-part/late-field shape, synonym, String comment, flags, tail, count, declaration, descriptor uniqueness or identity collisions are invalid, or complete own metadata is unavailable
- **THEN** no NEW section/type prefix is published through this fallback
- **AND** previously known own metadata and old settings retain their behavior

#### Scenario: Previously known sections
- **WHEN** the prior lookup already returns known sections, including owner version2 with section version3
- **THEN** the new fallback is not used and the existing projection remains unchanged

#### Scenario: Existing unrelated profiles
- **WHEN** existing legacy37/38, modern3 or catalog metadata is acquired
- **THEN** its previous behavior remains unchanged, including existing partial modern3 behavior

### Requirement: Retain measured current56 catalog own type declarations
The decoder SHALL retain complete qualified own declarations for the measured class56/61 header2 catalog profile while preserving existing complete membership and unrelated metadata.

#### Scenario: Native extension-version catalog
- **GIVEN** the whole native CF/XML with two known own IDs, standard fields and empty sections
- **WHEN** the resource is decoded
- **THEN** both ordered own IDs retain exact String and DateTime declarations and other known metadata remains unchanged

#### Scenario: Malformed measured profile
- **GIVEN** a malformed late row, header, type, tail, count, descriptor, collision or unknown shape
- **WHEN** declaration projection is attempted
- **THEN** it publishes no new declaration prefix and preserves independently acquired metadata

#### Scenario: Permission isolation
- **GIVEN** declaration projection succeeds
- **WHEN** the result is used by a consumer
- **THEN** role grants, access-check policy and privilege remain unchanged

### Requirement: Acquire measured legacy data processor attributes
The SDK SHALL retain complete ordered own attribute identities and qualified declared types from the measured legacy data processor profile. Unsupported or malformed identities, duplicate or incomplete membership and unreadable declarations SHALL remain unknown. Generated type-family references SHALL retain their original declared identity and SHALL NOT be relabelled as a concrete metadata object. Other owner kinds and tabular-section fields SHALL retain their existing profile boundaries.

#### Scenario: Native legacy attributes
- **WHEN** the independently validated legacy data processor declares two qualified string fields and one ExchangePlanRef type-set field
- **THEN** the owner exposes all three real attribute GUIDs in native XML order and the nested descriptors retain the original declarations

#### Scenario: Invalid or unsupported legacy attribute profile
- **WHEN** its identity, wrapper, declaration, owner or membership is malformed or unsupported
- **THEN** no complete legacy attribute collection is reported

#### Scenario: Other metadata profiles
- **WHEN** a Report, section field or modern data processor is acquired
- **THEN** its existing decoding boundaries and membership remain unchanged

### Requirement: Preserve measured legacy functional-option settings
The SDK SHALL preserve the measured location identity and privileged retrieval mode of functional options in the recognized legacy identity profile. It SHALL validate the complete native structure and unique owner before publishing either field, SHALL preserve existing supported forms, and SHALL leave unknown forms unknown.

#### Scenario: Whole native legacy option
- **GIVEN** the unchanged BUH CF/XML option pair
- **WHEN** public metadata parsing decodes it
- **THEN** the owner identity, location GUID and privileged mode match XML
- **AND** global location resolution retains its existing responsibility

#### Scenario: Existing native Boolean controls
- **GIVEN** the retained independently measured false and true modern options
- **WHEN** they are decoded
- **THEN** both exact modes and their complete metadata remain unchanged

#### Scenario: Invalid old profile
- **GIVEN** a malformed header, owner mismatch, duplicate owner descriptor, invalid Content count/reference or unknown mode
- **WHEN** projection is attempted
- **THEN** no new partial or guessed settings are published

### Requirement: Acquire measured legacy news characteristic metadata
The SDK SHALL preserve the complete ordered own attribute collection and qualified declarations of the retained legacy news characteristic profile, together with its measured characteristic settings and existing reference identity. Unsupported, malformed, duplicate and incomplete descriptions SHALL remain unknown without publishing partial membership. Modern characteristic profiles SHALL retain their existing behavior. No runtime object semantics are inferred from this metadata profile.

#### Scenario: Native news characteristic metadata
- **WHEN** the retained native BUH news characteristic resource is decoded
- **THEN** all five own attributes, their types and qualifiers, code length 20, description length 50 and characteristic value declarations match the paired XML

#### Scenario: Malformed local profile
- **WHEN** its owner, collection, wrapper, identity or declaration is unsupported, truncated, duplicated or missing
- **THEN** the SDK does not publish partial attribute membership or prefix declarations

#### Scenario: Existing characteristic profiles
- **WHEN** a supported modern characteristic or the previously measured BUH characteristic is decoded
- **THEN** its ordered membership and declarations remain unchanged

### Requirement: Acquire measured legacy real-estate VAT document metadata
The decoder SHALL preserve complete ordered own attributes and section/field membership with qualified declarations for the measured legacy real-estate VAT recovery document. It SHALL validate each newly supported complete collection before publication, preserving known own metadata when sections fail. Unsupported metadata SHALL remain unknown without partial prefixes.

#### Scenario: Whole native document
- **WHEN** the retained native CF/XML document is acquired
- **THEN** its10 own UUIDs,2 section UUIDs,24 ordered fields and48 qualified type rows match XML
- **AND** Characteristic TypeSet references retain their exact generated TypeIds

#### Scenario: Malformed own collection
- **WHEN** owner or late own shape, flags, String identity/comment, count, type or descriptor is invalid, duplicated or incomplete
- **THEN** no own or dependent section prefix is published

#### Scenario: Malformed section collection
- **WHEN** a late part or field has an invalid shape, flags, header/comment, count, type, descriptor or duplicate/colliding identity
- **THEN** no section/field prefix is published
- **AND** already complete own metadata remains unchanged

#### Scenario: Existing profiles
- **WHEN** previously supported document38/40 or catalog profiles are acquired
- **THEN** their previous metadata projection remains unchanged

### Requirement: Preserve measured legacy report-deliveries own attributes
The decoder SHALL preserve the complete ordered own-attribute membership and qualified declarations of the measured legacy BUH report-deliveries catalog when the whole owner and collection are recognized. Invalid collections SHALL NOT publish partial membership or declaration prefixes.

#### Scenario: Complete native catalog
- **WHEN** the retained native CF/XML catalog contains its 16 measured own attributes
- **THEN** their UUIDs, names, order, types, references and qualifiers match XML, including the date-only start-of-period attribute

#### Scenario: Invalid legacy collection
- **WHEN** owner (including malformed synonym structure or non-string text), count, last-row wrapper/header/type, descriptor uniqueness or identity uniqueness is invalid, or an attribute aliases its owner
- **THEN** own membership stays unknown and no declaration prefix is published

#### Scenario: Modern catalog
- **WHEN** an existing supported modern catalog is decoded
- **THEN** its metadata projection remains unchanged

### Requirement: Acquire measured legacy report-event catalog sections atomically
The SDK SHALL preserve complete ordered section and field membership and qualified field declarations for the measured legacy report-event catalog profile. It SHALL validate the entire section set before publishing any newly supported membership or declaration. Invalid or incomplete sections SHALL remain unknown without a partial prefix, while preserving existing own-attribute metadata.

#### Scenario: Complete native catalog sections
- **WHEN** the retained native report-event catalog contains its ПричиныОтказа section and four fields
- **THEN** section and field UUIDs, names, order, types and qualifiers match native XML
- **AND** the seven already acquired own attributes retain their declarations

#### Scenario: Invalid late section or field
- **WHEN** a late section or field has an unknown shape, invalid count/header/declaration, missing or duplicate descriptor, duplicate identity or collision with owner or own attributes
- **THEN** no section prefix or field declarations are published
- **AND** existing own attributes remain unchanged

#### Scenario: Existing document and modern catalog profiles
- **WHEN** previously supported document sections or modern catalogs are acquired
- **THEN** their existing projection remains unchanged

### Requirement: Acquire measured legacy sales book document attributes
The SDK SHALL expose complete ordered own attribute membership and qualified declarations for the retained legacy sales book document profile. Unknown, malformed, unsupported, duplicate or incomplete collections SHALL remain unknown without partially publishing a prefix. Existing modern document decoding SHALL remain unchanged. Unmeasured legacy numbering, register and tabular-section metadata SHALL NOT be inferred from modern field positions.

#### Scenario: Native ordered sales book attributes
- **WHEN** the retained native legacy sales book document is acquired
- **THEN** all seven own attributes match paired XML identities, names, order and qualified declarations, including the Boolean manual-correction attribute

#### Scenario: Malformed legacy owner or member
- **WHEN** its owner, wrapper, identity, count, descriptor uniqueness or declaration is malformed or incomplete
- **THEN** complete membership and prefix declarations are not published

#### Scenario: Existing modern documents
- **WHEN** an existing supported modern document is decoded
- **THEN** its membership, declarations and other metadata remain unchanged

### Requirement: Acquire measured legacy sales book tabular sections atomically
The SDK SHALL retain complete ordered membership for the measured legacy sales book document sections and their own fields, with qualified declarations. It SHALL verify the whole newly supported section set before publishing any section membership or field declaration. Unknown, malformed, unsupported, duplicate or incomplete section metadata SHALL remain unknown without a prefix. Already acquired document own attributes and existing modern document behavior SHALL remain unchanged.

#### Scenario: Native complete section metadata
- **WHEN** the retained native legacy sales book document is acquired
- **THEN** all six section identities and all 68 ordered fields match paired XML, including all 201 qualified type entries and their original reference identities

#### Scenario: Malformed last section or field
- **WHEN** any section or field count, wrapper, identity, descriptor or declaration is malformed, missing, duplicated or unsupported
- **THEN** the SDK publishes no section prefix or partial field declarations, while retaining the already acquired seven document own attributes

#### Scenario: Existing document metadata
- **WHEN** existing modern documents or already supported legacy own attributes are acquired
- **THEN** their previous membership, declarations and unrelated metadata remain unchanged

#### Scenario: Cross-collection identity collision
- **WHEN** a section or its field aliases the document owner or an existing own attribute identity
- **THEN** section metadata remains unknown and the existing own attributes retain their exact declarations

### Requirement: Preserve the measured legacy Boolean constant declaration
The SDK SHALL preserve the complete Boolean declaration of a constant in the measured legacy class14/12 profile when its native identity uniquely matches the resource descriptor. It SHALL preserve unrelated metadata and conditional references. Unknown or malformed profiles and declarations SHALL remain unknown.

#### Scenario: Whole native Boolean constant
- **GIVEN** the unchanged native BUH constant CF/XML pair and its two common attributes
- **WHEN** decoded through the public metadata parser
- **THEN** the constant has exactly one Boolean declaration without reference or qualifiers and both conditional links retain its UUID

#### Scenario: Invalid identity or declaration
- **GIVEN** a malformed shape, unknown Pattern, nil or mismatched owner identity, or missing or duplicate matching descriptor
- **WHEN** metadata is projected
- **THEN** no new declaration is published and unrelated metadata is preserved

### Requirement: Preserve measured textual comments on legacy document own attributes
The decoder SHALL preserve complete own membership and qualified declarations for the measured legacy38 document profile when own identity1/7 comments are Strings, including nonempty Strings. Other identity admission rules SHALL remain unchanged.

#### Scenario: Whole native controlled transactions document
- **GIVEN** the native CF/XML pair with nine own attributes and two nonempty own comment Strings
- **WHEN** the resource is decoded
- **THEN** all nine own attributes and the existing one section with 18 fields retain native ordered identity and all 32 qualified type rows

#### Scenario: Malformed own comment
- **GIVEN** an otherwise measured legacy38 own list containing a non-String comment
- **WHEN** the resource is decoded
- **THEN** complete own membership and new declarations remain unknown without a partial prefix

#### Scenario: Other identity callers remain strict
- **GIVEN** a nonempty comment in an owner, section or other existing strict identity profile
- **WHEN** that profile is decoded
- **THEN** its prior admission behavior remains unchanged

### Requirement: Preserve measured legacy54 catalog own declarations
The decoder SHALL preserve complete ordered own membership and qualified declarations for the measured class54/59 catalog profile without extending other profile admission or inferring unknown settings.

#### Scenario: Native data-load sessions catalog
- **GIVEN** the whole native CF/XML profile with two DateTime own attributes and an empty section collection
- **WHEN** the resource is decoded
- **THEN** both ordered UUIDs and declarations match native XML and section membership is known empty

#### Scenario: Malformed own list
- **GIVEN** a malformed late row, identity, type, count, tail, descriptor or duplicate in the measured own list
- **WHEN** the resource is decoded
- **THEN** complete own membership and declarations remain unknown without a published prefix

#### Scenario: Unmeasured nonempty section layout
- **GIVEN** a nonempty section collection in a class54 resource
- **WHEN** only the measured empty-section profile is available
- **THEN** section membership remains unknown rather than fabricated empty

### Requirement: Decode stored value content as UTF-8 text
The library SHALL expose a pure bounded decoder for the serialized text of inline or already fetched stored-value content. It SHALL share framing and decompression with the existing tree decoder, SHALL return UTF-8 without its optional serialization BOM, and SHALL NOT reconstruct that text from a parsed tree. Uncompressed content SHALL be borrowable; compressed content MAY own the inflated text. The text decoder SHALL NOT promise complete serialized grammar or value-kind validation.

#### Scenario: Existing supported stored content
- **WHEN** valid content is decoded through the tree and text APIs
- **THEN** parsing the returned text yields the same tree, without changing the existing valid tree result

#### Scenario: Uncompressed content
- **WHEN** valid uncompressed content is supplied
- **THEN** its text is borrowed from the input after the optional BOM

#### Scenario: External stored-value reference
- **WHEN** STORHDR reference bytes are supplied instead of content
- **THEN** text and tree decoders refuse them without fetching any database data

### Requirement: Bound decoded stored-value payload
Both stored-value decoders SHALL reject decoded payloads exceeding the caller's byte limit on compressed and uncompressed paths. The limit SHALL include an optional decoded serialization BOM and exclude the ten-byte envelope. The input slice SHALL remain caller-owned, without a separate implied input-size limit. Truncated framing, invalid raw-DEFLATE and invalid UTF-8 SHALL return an error.

#### Scenario: Plain content exceeds limit
- **WHEN** uncompressed decoded payload is larger than the supplied limit
- **THEN** both decoding paths refuse it

#### Scenario: Compressed content exceeds limit
- **WHEN** inflation would exceed the supplied decoded-byte limit
- **THEN** both decoders refuse it without unbounded inflation

#### Scenario: Invalid content
- **WHEN** content framing, compressed bytes or UTF-8 are malformed
- **THEN** decoding returns an error instead of guessed text

### Requirement: Preserve measured textual legacy catalog owner comments
The decoder SHALL recognize the measured legacy reporting-directions catalog when its otherwise recognized owner header contains an empty or nonempty String comment. It SHALL preserve complete ordered own attributes and qualified declarations and the known empty native section collection. Non-string comments SHALL leave that owner profile unrecognized.

#### Scenario: Native textual owner comment
- **WHEN** the retained native reporting-directions catalog contains its nonempty textual owner comment
- **THEN** all four own UUIDs, names, order, types, references and qualifiers match paired XML
- **AND** the empty native section collection is preserved as known empty

#### Scenario: Empty String owner comment
- **WHEN** the same recognized owner has an empty String comment
- **THEN** its previously supported metadata projection remains unchanged

#### Scenario: Non-string owner comment
- **WHEN** the comment is an Atom, Null or List
- **THEN** owner memberships and declarations are not published through this profile

#### Scenario: Other header guards
- **WHEN** a child header, owner flag or other existing profile guard is invalid
- **THEN** its previous failure behavior remains unchanged

### Requirement: Decode one bounded V8 container entry
The dependency-free SDK SHALL expose pure decoding of one named V8 container entry. It SHALL return the exact assembled entry bytes or known absence. Malformed headers, invalid UTF-16 names, truncated or cyclic block chains and documents exceeding the caller-provided per-document bound SHALL return metadata errors. The bound SHALL apply independently to directory, description and payload documents; it SHALL NOT promise an aggregate memory ceiling.

#### Scenario: Native scalar setting
- **WHEN** the own native scalar settings container is read at $Stream$
- **THEN** the exact measured internal scalar stream is returned

#### Scenario: Native multipart value storage
- **WHEN** the own native storage container is read at its root and auxiliary entry names
- **THEN** both exact measured streams are independently available

#### Scenario: Missing or invalid entry
- **WHEN** the entry is absent in a valid container
- **THEN** the result is known absence
- **WHEN** an assembled document is malformed or exceeds its bound
- **THEN** decoding fails rather than returning absence or partial bytes

### Requirement: Decode measured common-setting text
The SDK SHALL distinguish ordinary internal value text from the decoded contents of a multipart ValueStorage setting. It SHALL resolve the measured ValueStorage auxiliary reference only inside its container and reuse the existing bounded stored-value codec. Missing or malformed required streams and unsupported ValueStorage reference forms SHALL fail explicitly. The SDK SHALL NOT construct BSL runtime values.

#### Scenario: Scalar setting
- **WHEN** the native own scalar setting is decoded
- **THEN** the result is ordinary internal text representing number 17

#### Scenario: Multipart storage setting
- **WHEN** the native own ValueStorage setting is decoded
- **THEN** the result is identified as ValueStorage contents and retains the measured internal map text
- **AND** an absent auxiliary document is an error rather than an empty value

### Requirement: Preserve default extension decoding limits
The extension restructure decoder without an explicit limit SHALL enforce the
same decoded-byte ceiling as the default raw-DEFLATE decoder. The bounded API
SHALL enforce the caller's limit before parsing decoded data.

#### Scenario: Default decompression ceiling
- **WHEN** a compressed restructure exceeds the default decoded-byte ceiling
- **THEN** decoding returns an error without materializing the excess output

#### Scenario: Explicit small ceiling
- **WHEN** compressed or plaintext restructure data exceeds a caller's explicit limit
- **THEN** decoding fails even if the serialization would otherwise be valid

### Requirement: Preserve measured empty legacy processor attribute declarations
The SDK SHALL preserve an explicit empty Pattern declaration in the measured legacy data processor profile as a known empty declared-type collection. This metadata SHALL NOT be interpreted as runtime Any semantics. A complete attribute collection containing such declarations SHALL preserve every native identity and its order. Unsupported, malformed, duplicate or incomplete descriptions SHALL remain unknown without exposing partial membership.

#### Scenario: Native conversion processor declarations
- **WHEN** the retained BUH conversion processor is decoded
- **THEN** all 43 own attributes retain native XML identity and order, four explicit empty declarations remain known empty and the other declarations preserve their types and qualifiers

#### Scenario: Malformed declaration remains unknown
- **WHEN** any declaration, attribute identity or membership in this profile is malformed, unsupported, duplicate or incomplete
- **THEN** the SDK does not publish a complete attribute list or a partially committed prefix

#### Scenario: Native textual attribute comments
- **WHEN** an attribute in the retained profile carries a nonempty textual comment
- **THEN** its comment and complete membership are retained, while a non-string comment remains unsupported

### Requirement: Acquire functional-option fields with populated Content
The SDK SHALL acquire measured location and privileged retrieval fields for functional options with validated populated Content. It SHALL reject truncated, unsupported, invalid-count, invalid-reference and invalid-flag forms without publishing guessed fields.

#### Scenario: Native populated options
- **WHEN** native XML and Config declare two Content references and privileged mode false or true
- **THEN** the descriptor retains the validated location and exact flag independently of Content emptiness

#### Scenario: Malformed Content or flag
- **WHEN** a counted Content reference or retrieval flag is invalid
- **THEN** acquisition leaves option fields unknown

### Requirement: Complete measured legacy business-process attributes
For the measured original BUH BusinessProcess descriptor with homogeneous 2/5 attribute wrappers and supported 27/23 bodies, decoding SHALL expose the complete ordered attribute membership confirmed by native XML. Existing complete-type, uniqueness and count checks SHALL remain required. Unknown or mixed wrapper forms SHALL return unknown membership rather than a partial list. Independent owner and section metadata SHALL remain independently available.

#### Scenario: Original native owner
- **WHEN** the retained original BusinessProcess Задание descriptor is decoded
- **THEN** all 27 UUID/name/type entries match the native XML order, including Автор

#### Scenario: Unrecognized member
- **WHEN** any row has an unknown marker/length, mixed wrapper shape, duplicate identity or missing recognized type
- **THEN** the entire attribute collection is unknown and no shortened list is exposed

### Requirement: Complete measured BUH document attributes
The SDK SHALL retain complete ordered own-attribute membership, identities, names and qualified declarations for measured class40/53 documents with version2/8 identities. Unknown, malformed, missing, duplicate or unsupported declarations SHALL keep the collection unknown, never partial. Existing modern forms SHALL remain supported.

#### Scenario: Native credit document
- **WHEN** the retained native credit-document resource is decoded
- **THEN** all 23 own attributes agree with paired native XML

#### Scenario: Invalid member
- **WHEN** a member identity, wrapper or type is invalid, missing or duplicated
- **THEN** no partial membership is returned

#### Scenario: Modern forms
- **WHEN** modern identities use measured 5/5 or 6/7 wrappers
- **THEN** complete ordered membership and types remain available

### Requirement: Acquire report object metadata
The SDK SHALL expose optional complete ordered own report attribute and tabular section GUID collections and the acquired generated report Object type GUID. Unknown, malformed, duplicate or incomplete collections SHALL remain None; verified absence SHALL be Some(empty). Nested descriptors SHALL retain types, qualifiers and complete section membership.

#### Scenario: Acquire native report composition
- **WHEN** native report resources declare own attributes and a tabular section
- **THEN** ordered collections and nested column types agree with native Designer XML and the generated Object identity is distinct from Manager

#### Scenario: Preserve uncertainty
- **WHEN** a report header or member acquisition is unsupported or incomplete
- **THEN** the affected collection remains None without a shortened complete list

#### Scenario: Verify absence
- **WHEN** measured native report collections are empty
- **THEN** the SDK returns Some(empty)

### Requirement: Look up loaded descriptors by metadata identity
A finalized metadata snapshot SHALL provide read-only indexed lookup of
an object's own descriptor and an attribute's descriptors. Own-descriptor
lookup SHALL retain the first matching source record; attribute lookup
SHALL preserve all matching records in source order. The indexes SHALL
belong to the loaded snapshot and SHALL perform no I/O.

#### Scenario: Repeated field-rights checks
- **WHEN** field-rights checks inspect many attributes from one snapshot
- **THEN** each lookup visits only the matching descriptor records instead
  of scanning every descriptor in the configuration

#### Scenario: Duplicate descriptor evidence
- **WHEN** more than one descriptor carries the same attribute identity
- **THEN** indexed iteration returns all those descriptors in source order
  so existing ownership and declared-type checks retain their evidence

### Requirement: Resolve independent metadata fields concurrently
Complete snapshot finalization SHALL resolve independent DBNames field entries concurrently on bounded scoped worker threads when the input is large enough to benefit. Worker count SHALL NOT exceed available parallelism, and small inputs SHALL retain a synchronous path. The existing outer Tokio blocking boundary SHALL remain in force.

#### Scenario: UNF-sized field inventory
- **WHEN** a snapshot with thousands of fields is finalized on a multi-CPU host
- **THEN** independent entries are resolved in ordered chunks on multiple workers without running CPU-heavy work on Tokio runtime workers
- **AND** resolution report, metadata-index and fingerprint jobs then run concurrently without changing the fingerprint byte sequence

### Requirement: Preserve deterministic output of parallel field resolution
Parallel field resolution SHALL produce the same fields, separator findings, resolution report and snapshot fingerprint as sequential resolution. Fields SHALL retain ascending DBNames entry order, descriptors SHALL retain their existing source order and worker completion order SHALL NOT affect output.

#### Scenario: Slow and fast workers complete out of order
- **WHEN** independent field chunks finish in an order different from DBNames entry order
- **THEN** the parent joins results in input order and the snapshot is byte-for-byte equivalent to sequential field resolution

#### Scenario: Small acquisition
- **WHEN** a selected or otherwise small snapshot resolves fewer entries than the parallel chunk threshold
- **THEN** it uses the synchronous path without spawning scoped workers

### Requirement: Resolve metadata on targets without thread support
Metadata finalization SHALL use no more workers than available parallelism and SHALL run synchronously when worker threads are unavailable.

#### Scenario: Single-threaded WebAssembly
- **WHEN** at least 256 fields are resolved on a target without worker threads
- **THEN** metadata resolution completes synchronously with deterministic results

### Requirement: Extract textual module source
The dependency-free SDK SHALL extract textual BSL from the `text` entry of a
1C module container. The caller's limit SHALL bound container documents and
the returned UTF-8 source. Unsupported, malformed, non-text or image-only
containers SHALL fail explicitly; empty textual modules SHALL remain valid.

#### Scenario: Native module source
- **WHEN** a native module container contains a UTF-8 `text` entry
- **THEN** the SDK returns its exact source without its encoding BOM

#### Scenario: Protected module
- **WHEN** a module container has no `text` entry
- **THEN** the SDK reports an error instead of returning an image or empty source

#### Scenario: Bounded module
- **WHEN** the container entry or returned UTF-8 text exceeds the limit
- **THEN** the SDK returns an error without publishing partial source

### Requirement: Extract measured managed-form source
The SDK SHALL extract the textual module from measured managed-form profiles
49 and 50 when their decoded Config resource has the verified outer structure.
Unknown, invalid or oversized profiles SHALL fail rather than publish guessed
source. Extracted text SHALL preserve the platform-exported source.

#### Scenario: Managed form module
- **WHEN** either measured profile is decoded
- **THEN** its module is identical to Designer's export of the same form

### Requirement: Decode the declared resources of an ERF from bytes

The core library SHALL accept bounded in-memory ERF data, follow the V8 container root and report descriptor, and associate report, form and template resources with their declared names. It SHALL decode supported textual resources on request, preserve the distinction between form description and module, and report invalid structure or exceeded decoding limits explicitly.

#### Scenario: Read a report with one schema and no custom form
- **WHEN** the report descriptor declares one DCS template and zero forms and its object module has textual source
- **THEN** the decoder exposes the report and named template, extracts their BSL and schema XML respectively, and exposes no form paths

#### Scenario: Corrupt or oversized report input
- **WHEN** a required container block chain is malformed or decoding would exceed a configured size limit
- **THEN** decoding fails explicitly without presenting a partial result as complete

#### Scenario: Read the measured native report form module
- **WHEN** a form in the ERF has outer format 4 and the measured 56-field profile 50 header
- **THEN** opening its module resource extracts the original BSL string

### Requirement: Extract the ERF from the measured BSP stored binary value

The core library SHALL decode the measured compressed binary value envelope from its assembled bytes. It SHALL validate the serialized binary type and declared binary stream length before returning the contained ERF bytes.

#### Scenario: Read a registered report payload
- **WHEN** the compressed value contains the measured binary data type and one length-delimited ERF stream
- **THEN** the result is byte-for-byte the original ERF

#### Scenario: Read an invalid binary payload
- **WHEN** the declared stream length differs from the available bytes
- **THEN** the decoder returns an error
