//! Resource identities and source streams in standalone 1C reports and processors.

use std::collections::BTreeMap;

use super::container::{CONTAINER_MAGIC, container_directory, decode_form_module, document};
use super::{
    Guid, MetadataError, MetadataErrorKind, Value, decode_module_source,
    inflate_raw_deflate_bounded, parse_serialized,
};

const REPORT_CLASS: &str = "e41aff26-25cf-4bb6-b6c1-3f478a75f374";
const REPORT_FORMS: &str = "a3b368c0-29e2-11d6-a3c7-0050bae0a776";
const PROCESSOR_CLASS: &str = "c3831ec8-d8d5-4f93-8a22-f9bfae07327f";
const PROCESSOR_FORMS: &str = "d5b0e5ed-256d-401c-9c36-f630cafd8a62";
const TEMPLATES: &str = "3daea016-69b7-4ed4-9453-127911372fe6";
const DESCRIPTOR_LIMIT: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const STORED_BINARY_TYPE: &str = "87126200-3e98-44e0-b931-ccb1d7edc497";

/// Extracts an ERF or EPF stream from the measured compressed BSP binary value.
///
/// Pass assembled value content, with external storage references already resolved.
/// The byte limit applies to the input and resulting package.
///
/// # Errors
/// Returns an error for an unsupported envelope, invalid lengths or a non-ERF stream.
pub fn decode_stored_external_report(
    content: &[u8],
    limit: usize,
) -> Result<Vec<u8>, MetadataError> {
    if content.len() > limit || !content.starts_with(&[2, 1]) {
        return Err(invalid("unsupported stored binary envelope"));
    }
    // The compressed profile contains a 16-byte identifier before the DEFLATE stream.
    let compressed = content
        .get(18..)
        .ok_or_else(|| invalid("short binary envelope"))?;
    let mut decoded = inflate_raw_deflate_bounded(compressed, limit.saturating_add(4096))?;
    let (metadata, stream) = sized_stream(&decoded)?;
    if metadata.len() > 4096 {
        return Err(invalid("oversized binary type descriptor"));
    }
    let value = parse_serialized(metadata)?;
    let [marker, binary_type, _] = fields(&value)? else {
        return Err(invalid("invalid binary type descriptor"));
    };
    if marker.as_string() != Some("#") || binary_type.as_scalar() != Some(STORED_BINARY_TYPE) {
        return Err(invalid("stored value is not binary data"));
    }
    let stream = stream
        .strip_prefix(&[0; 4])
        .ok_or_else(|| invalid("unsupported binary stream tag"))?;
    let (package, trailing) = sized_stream(stream)?;
    if !trailing.is_empty() || package.len() > limit || !is_report_container(package) {
        return Err(invalid("invalid stored ERF stream"));
    }
    let start = decoded.len() - package.len();
    decoded.drain(..start);
    Ok(decoded)
}

fn sized_stream(bytes: &[u8]) -> Result<(&[u8], &[u8]), MetadataError> {
    let invalid_length = || invalid("invalid binary stream length");
    let (size, content) = bytes.split_first_chunk::<8>().ok_or_else(invalid_length)?;
    let length = usize::try_from(u64::from_le_bytes(*size)).map_err(|_| invalid_length())?;
    content.split_at_checked(length).ok_or_else(invalid_length)
}

/// The declared resources of one external report (ERF) or data processor (EPF).
pub struct ExternalReport<'a> {
    resources: Vec<ExternalReportResource<'a>>,
}

/// A named source resource within an external report.
pub struct ExternalReportResource<'a> {
    path: String,
    package: &'a [u8],
    offset: Option<usize>,
    kind: ResourceKind,
    limit: usize,
}

#[derive(Clone, Copy)]
enum ResourceKind {
    ObjectModule,
    Form { has_module: bool },
    FormModule,
    Template,
}

/// The decoded stream of an external report resource.
pub enum ExternalReportSource {
    /// Source text of an object or form module.
    Bsl(String),
    /// A form body to validate as XML.
    Form {
        /// Inflated form body.
        body: Vec<u8>,
        /// Whether the native body has an extractable BSL module.
        has_module: bool,
    },
    /// A template body to interpret according to its representation.
    Template(Vec<u8>),
}

impl<'a> ExternalReport<'a> {
    /// Indexes a standalone ERF or EPF of a supported profile.
    ///
    /// `limit` bounds the input and the decoded size of each resource body.
    /// Descriptor and directory reads have an additional size bound.
    ///
    /// # Errors
    /// Returns an error for malformed or unsupported declarations and exceeded limits.
    pub fn parse(package: &'a [u8], limit: usize) -> Result<Self, MetadataError> {
        if package.len() > limit {
            return Err(invalid("package exceeds its byte limit"));
        }
        if !is_report_container(package) {
            return Err(invalid("expected a V8 report container"));
        }
        let descriptor_limit = limit.min(DESCRIPTOR_LIMIT);
        let mut entries = BTreeMap::new();
        for entry in container_directory(package, descriptor_limit)?.take(MAX_ENTRIES + 1) {
            let (name, offset) = entry?;
            if entries.len() == MAX_ENTRIES || entries.insert(name, offset).is_some() {
                return Err(invalid("too many or duplicate container entries"));
            }
        }
        let mut remaining = descriptor_limit;
        let mut descriptor = |name: &str| {
            let &offset = entries
                .get(name)
                .ok_or_else(|| invalid("missing descriptor"))?;
            let bytes =
                inflate_raw_deflate_bounded(&document(package, offset, 0, limit)?, remaining)?;
            remaining -= bytes.len();
            parse_serialized(&bytes)
        };
        let root = descriptor("root")?;
        let ([version, id] | [version, id, Value::Null]) = fields(&root)? else {
            return Err(invalid("invalid report root"));
        };
        if version.as_scalar() != Some("2") {
            return Err(invalid("unsupported report root version"));
        }
        let id = guid(id)?;
        let object = descriptor(&id.to_string())?;
        let Descriptor {
            module,
            name,
            prefix,
            forms,
            collections,
        } = report_fields(&object, id).ok_or_else(|| invalid("invalid report descriptor"))?;
        let root_path = format!("{prefix}.{name}");
        let resource = |path, id: &Guid, kind| ExternalReportResource {
            path,
            package,
            offset: entries.get(&format!("{id}.0")).copied(),
            kind,
            limit,
        };
        let mut resources = vec![resource(
            root_path.clone(),
            &module,
            ResourceKind::ObjectModule,
        )];
        for collection in collections {
            let [class, count, children @ ..] = fields(collection)? else {
                return Err(invalid("invalid report collection"));
            };
            if number(count) != Some(children.len()) {
                return Err(invalid("invalid report collection count"));
            }
            let (section, kind) = match class.as_scalar() {
                Some(id) if id == forms => ("Формы", ResourceKind::Form { has_module: false }),
                Some(TEMPLATES) => ("Макеты", ResourceKind::Template),
                _ => continue,
            };
            for child in children {
                if resources.len() >= MAX_ENTRIES {
                    return Err(invalid("too many report resources"));
                }
                let id = guid(child)?;
                let child = descriptor(&id.to_string())?;
                let (identity, name) = child_identity(&child, kind)
                    .ok_or_else(|| invalid("invalid child descriptor"))?;
                if id != identity {
                    return Err(invalid("child identity does not match its descriptor"));
                }
                let path = format!("{root_path}.{section}.{name}");
                let mut body = resource(path, &id, kind);
                if let (ResourceKind::Form { has_module }, Some(offset)) =
                    (&mut body.kind, body.offset)
                {
                    let bytes = inflate_entry(package, offset, limit)?;
                    *has_module = form_source(&bytes, limit).is_ok();
                    if *has_module {
                        resources.push(resource(
                            format!("{}.Модуль.bsl", body.path),
                            &id,
                            ResourceKind::FormModule,
                        ));
                    }
                }
                resources.push(body);
            }
        }
        Ok(Self { resources })
    }

    /// Returns the report root and its declared source paths.
    #[must_use]
    pub fn resources(&self) -> &[ExternalReportResource<'a>] {
        &self.resources
    }
}

impl ExternalReportResource<'_> {
    /// The case-preserving logical path of the resource.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Inflates the resource and extracts BSL when the path identifies a module.
    ///
    /// # Errors
    /// Returns an error for an absent, unsupported or damaged source or an exceeded limit.
    pub fn read(&self) -> Result<ExternalReportSource, MetadataError> {
        let offset = self
            .offset
            .ok_or_else(|| invalid("missing source stream"))?;
        let bytes = inflate_entry(self.package, offset, self.limit)?;
        Ok(match self.kind {
            ResourceKind::ObjectModule => {
                ExternalReportSource::Bsl(decode_module_source(&bytes, self.limit)?)
            }
            ResourceKind::FormModule => ExternalReportSource::Bsl(form_source(&bytes, self.limit)?),
            ResourceKind::Form { has_module } => ExternalReportSource::Form {
                body: bytes,
                has_module,
            },
            ResourceKind::Template => ExternalReportSource::Template(bytes),
        })
    }
}

fn form_source(bytes: &[u8], limit: usize) -> Result<String, MetadataError> {
    let text = if bytes.starts_with(CONTAINER_MAGIC) {
        let text = decode_module_source(bytes, limit)?;
        // A form can store its XML layout in the same named text stream.
        if text.trim_start().starts_with('<') {
            return Err(invalid("form text stream is a description"));
        }
        text
    } else {
        decode_form_module(bytes, limit, true)?
    };
    if text.is_empty() {
        return Err(invalid("form has no module"));
    }
    Ok(text)
}

type Identity<'a> = (Guid, &'a str);

struct Descriptor<'a> {
    module: Guid,
    name: &'a str,
    prefix: &'static str,
    forms: &'static str,
    collections: &'a [Value],
}

fn report_fields(value: &Value, id: Guid) -> Option<Descriptor<'_>> {
    let [version, ids, count, report] = value.as_list()? else {
        return None;
    };
    if version.as_scalar()? != "1" || number(count)? != 1 {
        return None;
    }
    let [descriptor_id] = ids.as_list()? else {
        return None;
    };
    if descriptor_id.as_scalar()?.parse::<Guid>().ok()? != id {
        return None;
    }
    let [class, body] = report.as_list()? else {
        return None;
    };
    let (prefix, forms) = match class.as_scalar()? {
        REPORT_CLASS => ("ВнешнийОтчет", REPORT_FORMS),
        PROCESSOR_CLASS => ("ВнешняяОбработка", PROCESSOR_FORMS),
        _ => return None,
    };
    let [version, header, count, children @ ..] = body.as_list()? else {
        return None;
    };
    if version.as_scalar()? != "1" || number(count)? != children.len() {
        return None;
    }
    let header = header.as_list()?;
    if header.first()?.as_scalar()? != "4" {
        return None;
    }
    let (module, name) = identity(header.get(3)?.as_list()?.get(1)?)?;
    Some(Descriptor {
        module,
        name,
        prefix,
        forms,
        collections: children,
    })
}

fn child_identity(value: &Value, kind: ResourceKind) -> Option<Identity<'_>> {
    let root = value.as_list()?;
    if root.first()?.as_scalar()? != "1" {
        return None;
    }
    let mut node = root.get(1)?;
    let positions: &[usize] = match kind {
        ResourceKind::Form { .. } => &[1, 1, 1],
        ResourceKind::Template => &[2],
        _ => return None,
    };
    for &position in positions {
        node = node.as_list()?.get(position)?;
    }
    identity(node)
}

fn identity(value: &Value) -> Option<Identity<'_>> {
    let [version, reference, name, ..] = value.as_list()? else {
        return None;
    };
    let [marker, zero, id] = reference.as_list()? else {
        return None;
    };
    let name = name.as_string()?;
    if version.as_scalar()? != "3"
        || marker.as_scalar()? != "1"
        || zero.as_scalar()? != "0"
        || name.is_empty()
        || name.len() > 1024
        || name.contains(['.', '\0'])
    {
        return None;
    }
    Some((guid(id).ok()?, name))
}

fn inflate_entry(package: &[u8], offset: usize, limit: usize) -> Result<Vec<u8>, MetadataError> {
    inflate_raw_deflate_bounded(&document(package, offset, 0, limit)?, limit)
}

fn is_report_container(package: &[u8]) -> bool {
    let Some(header) = package.get(..16) else {
        return false;
    };
    // The first word is the offset of the first free block, or the end marker.
    // Packages saved by the platform may contain free blocks.
    let free = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    header[4..8] == [0, 2, 0, 0]
        && (header.starts_with(CONTAINER_MAGIC)
            || (16..package.len()).contains(&free) && package.get(free..free + 2) == Some(b"\r\n"))
}

fn fields(value: &Value) -> Result<&[Value], MetadataError> {
    value.as_list().ok_or_else(|| invalid("expected a list"))
}

fn number(value: &Value) -> Option<usize> {
    value.as_scalar()?.parse().ok()
}

fn guid(value: &Value) -> Result<Guid, MetadataError> {
    value
        .as_scalar()
        .and_then(|text| text.parse::<Guid>().ok())
        .filter(|id| !id.is_nil())
        .ok_or_else(|| invalid("invalid resource identity"))
}

fn invalid(message: &str) -> MetadataError {
    MetadataError::new(
        MetadataErrorKind::Schema,
        format!("external report: {message}"),
    )
}
