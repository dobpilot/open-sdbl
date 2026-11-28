## ADDED Requirements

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
