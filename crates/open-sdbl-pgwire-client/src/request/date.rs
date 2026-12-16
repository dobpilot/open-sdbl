use jiff::civil::{Date, DateTime};
use serde::{Deserialize, Deserializer, de::Error};

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum DateInput {
    Iso {
        value: String,
    },
    Components {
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
}

// Serde expects the fields in Input::Date declaration order. Serialization
// stays component-only so existing pgwire servers can read every request.
type Parts = (u16, u8, u8, u8, u8, u8);

pub(super) fn deserialize<'de, D: Deserializer<'de>>(decoder: D) -> Result<Parts, D::Error> {
    match DateInput::deserialize(decoder)? {
        DateInput::Components {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } => Ok((year, month, day, hour, minute, second)),
        DateInput::Iso { value } => parse_local(&value)
            .ok_or_else(|| D::Error::custom("expected YYYY-MM-DD or YYYY-MM-DDTHH:MM:SS")),
    }
}

fn parse_local(value: &str) -> Option<Parts> {
    // Civil parsing accepts additional ISO spellings. Require a lossless
    // round trip to rule out discarded offsets, fractions and leap seconds.
    let dt = match value.len() {
        10 => {
            let date = value.parse::<Date>().ok()?;
            (date.to_string() == value).then(|| date.at(0, 0, 0, 0))?
        }
        19 => {
            let dt = value.parse::<DateTime>().ok()?;
            (dt.to_string() == value).then_some(dt)?
        }
        _ => return None,
    };
    (dt.year() > 0).then_some((
        dt.year() as u16,
        dt.month() as u8,
        dt.day() as u8,
        dt.hour() as u8,
        dt.minute() as u8,
        dt.second() as u8,
    ))
}

#[cfg(feature = "schema")]
pub(super) fn add_iso_schema(schema: &mut schemars::Schema) {
    let iso = schemars::json_schema!({
        "type": "object",
        "additionalProperties": false,
        "required": ["type", "value"],
        "properties": {
            "type": {"type": "string", "const": "date"},
            "value": {
                "type": "string",
                "description": "Local 1C date YYYY-MM-DD (midnight) or YYYY-MM-DDTHH:MM:SS without time zone or fractional seconds.",
                "pattern": "^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])(T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9])?$"
            }
        }
    });
    schema
        .get_mut("oneOf")
        .and_then(|v| v.as_array_mut())
        .expect("internally tagged Input schema")
        .push(iso.into());
}

#[cfg(all(test, feature = "client"))]
mod tests {
    use crate::request::Input;
    use serde_json::{from_value, json};

    #[test]
    fn iso_and_components_serialize_as_the_same_gateway_date() {
        for (text, year, month, day, hour, minute, second) in [
            ("0001-01-01", 1, 1, 1, 0, 0, 0),
            ("2024-02-29T13:14:15", 2024, 2, 29, 13, 14, 15),
            ("2026-11-02T00:00:00", 2026, 11, 2, 0, 0, 0),
            ("9999-12-31T23:59:59", 9999, 12, 31, 23, 59, 59),
        ] {
            let parts = json!({"type":"date","year":year,"month":month,"day":day,
                "hour":hour,"minute":minute,"second":second});
            let iso = json!({"type":"date","value":text});
            for input in [parts.clone(), iso] {
                assert_eq!(json!(from_value::<Input>(input).unwrap()), parts);
            }
        }
        let date =
            from_value::<Input>(json!({"type":"date","year":2026,"month":11,"day":1})).unwrap();
        assert!(matches!(
            date,
            Input::Date {
                hour: 0,
                minute: 0,
                second: 0,
                ..
            }
        ));
    }

    #[test]
    fn reject_invalid_or_lossy_date_values() {
        for text in [
            "0000-01-01",
            "2026-02-29",
            "2026-11-31",
            "2026-1-01",
            "20261101",
            "2026-11-01T24:00:00",
            "2026-11-01T23:59:60",
            "2026-11-01T12:30",
            "2026-11-01 12:30:00",
            "2026-11-01T12:30:00.001",
            "2026-11-01T12:30:00Z",
            "2026-11-01T12:30:00+03:00",
        ] {
            assert!(
                from_value::<Input>(json!({"type":"date","value":text})).is_err(),
                "{text}"
            );
        }
        for input in [
            json!({"type":"date","year":2026,"month":11,"day":1,"value":"2026-11-01"}),
            json!({"type":"date","value":"2026-11-01","hour":14}),
            json!({"type":"date","value":null}),
            json!({"type":"date","year":2026,"month":11}),
        ] {
            assert!(from_value::<Input>(input).is_err());
        }
    }
}
