# External report fixture

`ExternalProbe.erf` was built from synthetic Designer XML using
1C:Enterprise 8.3.27.2342 `ibcmd config import`. The report has an object
module exporting `Probe`, a native managed form `ProbeForm` with a BSL
module, and two templates. The DCS template `Schema` has dataset `Probe`
with query `ВЫБРАТЬ 1 КАК Значение`. The binary data template `Blob`
contains the four bytes `00 01 fe ff`.

`stored.bin` wraps the synthetic ERF in the measured BSP binary value
profile. The envelope consists of `02 01`, a 16-byte identifier set to
zero for the fixture, and raw DEFLATE. The inflated data contains an
eight-byte little-endian type descriptor length, the BOM-marked descriptor
`{"#",87126200-3e98-44e0-b931-ccb1d7edc497,{1,{0}}}`, four zero bytes, an
eight-byte little-endian ERF length, and the ERF. The gateway tests generate
a storage reference and split that envelope into ordered parts.

`replacement.bin` uses the same envelope and report IDs. The report is
named `ReplacementProbe` and its object module returns 2. The form descriptor
names the form `LayoutOnly`, and its body is a V8 container whose `text` entry contains
`<Form name="LayoutOnly"/>`. It exercises replacement on the same catalog
link and discovery of a form with an XML description and no BSL. Its binary
template is named `schema`, so a lookup for `Schema` is ambiguous.

`processor.bin` contains a synthetic ExternalDataProcessor built by 1C
8.3.27.2342 ibcmd from the same probe XML with the processor class and
generated type, omitting report-only properties. The object module,
ProbeForm, Schema and Blob exercise the processor's own collection IDs.
The binary envelope is the same BSP profile as in `stored.bin`.
