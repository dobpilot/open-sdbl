use super::{Input, Scalar};
use open_sdbl::metadata::Guid;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt::Write;

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ReferenceInput {
    Physical { object: String, hex: String },
    Canonical { object: String, uuid: String },
}

/// Safe diagnostic for a malformed reference, independent of object visibility.
#[derive(Debug, Serialize)]
pub struct InvalidReference<'a> {
    error: &'static str,
    reason: &'static str,
    expected: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    parameter: Option<&'a str>,
}

impl Input {
    /// Validate reference bytes before connecting or looking up metadata.
    pub fn validate_reference<'a>(&self, name: &'a str) -> Result<(), InvalidReference<'a>> {
        let valid = |hex: &str| hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit());
        let malformed = match self {
            Self::Reference { hex, .. } => !valid(hex),
            Self::List { items } => items
                .iter()
                .any(|item| matches!(item, Scalar::Reference { hex, .. } if !valid(hex))),
            _ => false,
        };
        if !malformed {
            return Ok(());
        }
        let safe_name = name.len() <= 256
            && name.starts_with(|c: char| c == '_' || c.is_alphabetic())
            && name.chars().all(|c| c == '_' || c.is_alphanumeric());
        Err(InvalidReference {
            error: "invalid_parameter",
            reason: "invalid_reference_format",
            expected: "uuid: canonical 1C UUID (8-4-4-4-12) or hex: 32 physical RRRef hex digits",
            parameter: safe_name.then_some(name),
        })
    }
}

// Keep the existing Reference { object, hex } wire shape for older gateways.
pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<(String, String), D::Error> {
    match ReferenceInput::deserialize(decoder)? {
        ReferenceInput::Physical { object, hex } => Ok((object, hex)),
        ReferenceInput::Canonical { object, uuid } => {
            // An empty hex string always fails binding. Defer the diagnostic until
            // the enclosing parameter name is available, even for list members.
            let mut hex = String::with_capacity(32);
            if let Ok(id) = uuid.parse::<Guid>() {
                for byte in id.to_1c_bytes() {
                    write!(hex, "{byte:02x}").unwrap();
                }
            }
            Ok((object, hex))
        }
    }
}

#[cfg(feature = "schema")]
pub(super) fn add_uuid_schema(schema: &mut schemars::Schema) {
    let variants = schema
        .get_mut("oneOf")
        .and_then(|v| v.as_array_mut())
        .unwrap();
    let physical = variants
        .iter_mut()
        .find(|v| v["properties"]["type"]["const"] == "reference")
        .expect("internally tagged reference schema");
    physical["properties"]["hex"] = schemars::json_schema!({
        "type":"string", "pattern":"^[0-9A-Fa-f]{32}$",
        "description":"16 physical RRRef bytes. For a 1C UUID use uuid instead of hex.",
        "examples":["8899aabbccddeeff6677445500112233"]
    })
    .into();
    variants.push(schemars::json_schema!({
        "type":"object", "additionalProperties":false,
        "required":["type","object","uuid"],
        "properties":{
            "type":{"type":"string","const":"reference"},
            "object":{"type":"string"},
            "uuid":{
                "type":"string",
                "description":"Canonical 1C UUID. The service converts it to physical RRRef bytes.",
                "pattern":"^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$",
                "examples":["00112233-4455-6677-8899-aabbccddeeff"]
            }
        }
    }).into());
}

#[cfg(all(test, feature = "client"))]
mod tests {
    use crate::request::{Input, Parameter, valid_lists};
    use serde_json::{from_value, json};

    #[test]
    fn canonical_and_physical_references_share_one_wire_format() {
        let uuid = "00112233-4455-6677-8899-AABBCCDDEEFF";
        let physical = json!({"type":"reference","object":"Catalog.Items","hex":"8899aabbccddeeff6677445500112233"});
        let canonical = json!({"type":"reference","object":"Catalog.Items","uuid":uuid});
        let value = from_value::<Input>(canonical.clone()).unwrap();
        assert_eq!(json!(value), physical);
        let parameter: Parameter = from_value(json!({"name":"Items","value":{
            "type":"list","items":[canonical,physical]
        }}))
        .unwrap();
        assert!(valid_lists(std::slice::from_ref(&parameter)));
        assert_eq!(json!(parameter.value)["items"], json!([physical, physical]));
        let scalar = json!({"type":"uuid","value":uuid});
        assert_eq!(json!(from_value::<Input>(scalar.clone()).unwrap()), scalar);
    }

    #[test]
    fn reference_requires_one_string_encoding() {
        for fields in [
            json!({}),
            json!({"uuid":null}),
            json!({"uuid":"x","hex":"y"}),
            json!({"hex":"x","uuid":null}),
            json!({"uuid":"x","extra":false}),
        ] {
            let mut value = fields;
            value["type"] = json!("reference");
            value["object"] = json!("Catalog.Items");
            assert!(from_value::<Input>(value).is_err());
        }
    }
}
