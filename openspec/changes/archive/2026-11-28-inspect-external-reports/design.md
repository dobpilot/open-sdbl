## Source and addressing

The link selects the catalog row in the connected information base. Resolve the report payload via the supported BSP storage layout using logical metadata. Read it on demand under the caller's object and field permissions, RLS and data separation, including any intermediate storage record. The startup and SIGHUP configuration index covers configuration resources only. A later request reads the report version visible to that request.

Use the ERF descriptor's internal name as the path root. Two registered files may have the same internal name because each search and read is scoped to one link. The UI presentation of the catalog row may change independently.

## Decoder boundary

Supply bounded ERF bytes to the dependency-free, I/O-free core. Follow the container root, report descriptor and declared child identities. Share the existing V8 entry, DEFLATE, BSL, managed-form module and XML decoding logic where applicable. Keep a description read distinct from a form-module read. Listing a declared template requires its identity but does not require rendering its body.

## UNF acceptance example

The inspected local file `ВнешнийОтчетДляУНФ.erf` has an object module containing `СведенияОВнешнейОбработке`, one template named `ОсновнаяСхемаКомпоновкиДанных` and no declared form. Its schema has a query dataset named `НаборДанных1`. Use the following link as the value of text parameter `$1` in the live check:

```text
e1cib/data/Справочник.ДополнительныеОтчетыИОбработки?ref=93fe02d78b8d8e9911f1eb613e006f9e
```

```sql
SELECT * FROM onec_find_external($1);
SELECT onec_show_external($1, 'ВнешнийОтчет.ВнешнийОтчетДляУНФ');
SELECT * FROM onec_dcs_queries(onec_show_external(
    $1, 'ВнешнийОтчет.ВнешнийОтчетДляУНФ.Макеты.ОсновнаяСхемаКомпоновкиДанных'
));
```

The measured UNF catalog stores the file in `ХранилищеОбработки`. In this
record the field carries a `STORHDR` reference. The parts in `binarydata`
hold a compressed binary value. Its length-delimited stream matches the
supplied ERF byte for byte. The database access path resolves the catalog
and field by logical names and opens only the storage key obtained through
the authorized projection.

The synthetic `ExternalProbe.erf` fixture was compiled on 8.3.27.2342 and
covers a separate module path for a native managed form, a DCS template
with a query and a binary template. Native form-to-XML reconstruction and
rendering binary templates are outside this change.

The ignored `registered_report_live_unf` test uses an isolated pgwire
connection with test credentials and permissions. Its backing reads run
against PostgreSQL UNF. It compares both returned source streams with the
local ERF and checks the dataset from the composed DCS call.

Set `OPEN_SDBL_SERVE_PG_HOST`, `OPEN_SDBL_SERVE_PG_DATABASE`,
`OPEN_SDBL_SERVE_PG_USER` and `OPEN_SDBL_UNF_REPORT_ERF`. The test uses
the usual `psql` password sources.

```console
cargo test -p open-sdbl-pgwire registered_report_live_unf -- --ignored
```
