use serde::{Deserialize, Serialize};

mod date;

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
    /// 1C SDBL SELECT text.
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
    pub original: String,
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
#[derive(Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "schema", schemars(inline, transform = date::add_iso_schema))]
pub enum Input {
    Null,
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
    Reference {
        object: String,
        /// 16 physical RRRef bytes encoded as exactly 32 hexadecimal digits.
        hex: String,
    },
}

#[derive(Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct CompareOptions {
    pub parameters: Vec<Parameter>,
    pub compare_rows: bool,
    pub ordered: bool,
}
