use serde::{Deserialize, Serialize};

mod date;
mod reference;
pub use reference::InvalidReference;

#[cfg(feature = "schema")]
fn input_schema(schema: &mut schemars::Schema) {
    date::add_iso_schema(schema);
    reference::add_uuid_schema(schema);
}

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Overview {}

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Search {
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub offset: usize,
    // Tool importers expect one type per argument. Omission selects the default.
    #[cfg_attr(
        feature = "schema",
        schemars(range(min = 1, max = 100), extend("type" = "integer"))
    )]
    pub limit: Option<usize>,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Describe {
    /// Omit physical storage, dependencies and index details.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compact: bool,
    pub name: String,
    #[serde(default)]
    pub offset: usize,
    #[cfg_attr(
        feature = "schema",
        schemars(range(min = 1, max = 100), extend("type" = "integer"))
    )]
    pub limit: Option<usize>,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EnumValues {
    pub name: String,
    #[serde(default)]
    pub offset: usize,
    #[cfg_attr(
        feature = "schema",
        schemars(range(min = 1, max = 100), extend("type" = "integer"))
    )]
    pub limit: Option<usize>,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Relations {
    /// Logical names, optionally followed by a tabular section.
    #[cfg_attr(feature = "schema", schemars(length(min = 1, max = 64)))]
    pub names: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Explain {
    /// Inline report text or a prepared query_id at MCP and HTTP endpoints.
    pub query: String,
    #[serde(default)]
    #[cfg_attr(feature = "schema", schemars(length(max = 128)))]
    pub parameters: Vec<Parameter>,
    #[serde(default)]
    pub native_plan: bool,
}
#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Validate {
    /// Inline original or a prepared query_id at MCP and HTTP endpoints.
    pub original: String,
    /// Inline rewrite or a prepared query_id at MCP and HTTP endpoints.
    pub candidate: String,
    #[serde(default)]
    #[cfg_attr(feature = "schema", schemars(length(max = 128)))]
    pub parameters: Vec<Parameter>,
    /// Both this flag and operator approval are required to run reports.
    #[serde(default)]
    pub compare_rows: bool,
    /// Compare positions instead of multisets. Requires deterministic ordering.
    #[serde(default)]
    pub ordered: bool,
}
#[derive(Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", schemars(inline))]
pub struct Parameter {
    /// Parameter name without the ampersand.
    pub name: String,
    pub value: Input,
}
// Keep the wire spelling of list members identical to scalar inputs.
// Separating the enums makes nested lists and null members unrepresentable.
macro_rules! inputs {
    ($(
        $(#[$attr:meta])* $kind:ident {
            $($(#[$field_attr:meta])* $field:ident: $ty:ty,)*
        },
    )*) => {
        #[derive(Clone, Deserialize, Serialize)]
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        #[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
        #[cfg_attr(feature = "schema", schemars(inline, transform = input_schema))]
        pub enum Scalar {
            $($(#[$attr])* $kind { $($(#[$field_attr])* $field: $ty,)* },)*
        }

        #[derive(Clone, Deserialize, Serialize)]
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        #[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
        #[cfg_attr(feature = "schema", schemars(inline, transform = input_schema))]
        pub enum Input {
            Null,
            $($(#[$attr])* $kind { $($(#[$field_attr])* $field: $ty,)* },)*
            List {
                #[cfg_attr(feature = "schema", schemars(length(min = 1, max = 100)))]
                items: Vec<Scalar>,
            },
        }

        impl From<Scalar> for Input {
            fn from(value: Scalar) -> Self {
                match value {
                    $(Scalar::$kind { $($field,)* } => Input::$kind { $($field,)* },)*
                }
            }
        }
    };
}

inputs! {
    Boolean {
        value: bool,
    },
    String {
        value: String,
    },
    Number {
        unscaled: i64,
        #[serde(default)]
        scale: u8,
    },
    /// Local 1C date. Also accepts an ISO date or local timestamp in `value`.
    #[serde(deserialize_with = "date::deserialize")]
    Date {
        year: u16,
        month: u8,
        day: u8,
        #[serde(default)]
        hour: u8,
        #[serde(default)]
        minute: u8,
        #[serde(default)]
        second: u8,
    },
    Uuid {
        value: String,
    },
    /// A typed 1C reference. Input accepts either a canonical uuid or physical hex.
    #[serde(deserialize_with = "reference::deserialize")]
    Reference {
        object: String,
        /// 16 physical RRRef bytes encoded as exactly 32 hexadecimal digits.
        hex: String,
    },
}

/// Check the shared list budget and scalar families before resolving references.
pub fn valid_lists(parameters: &[Parameter]) -> bool {
    let mut total = 0;
    for parameter in parameters {
        if let Input::List { items } = &parameter.value {
            if !(1..=100).contains(&items.len()) {
                return false;
            }
            total += items.len();
            if total > 1024
                || items.iter().any(|v| match (&items[0], v) {
                    (Scalar::Reference { object: a, .. }, Scalar::Reference { object: b, .. }) => {
                        a != b
                    }
                    (a, b) => std::mem::discriminant(a) != std::mem::discriminant(b),
                })
            {
                return false;
            }
        }
    }
    true
}

#[derive(Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct CompareOptions {
    pub parameters: Vec<Parameter>,
    pub compare_rows: bool,
    pub ordered: bool,
}
