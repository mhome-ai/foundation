//! Exact JSON ingress for reference resolution. Only the explicit input path is decoded.
//! Protocol source: Foundation app-facade-api, contract/object-reference-v1.md.
use serde::de::Error as _;
use serde_json::{value::RawValue, Value};
use std::collections::BTreeMap;

fn invalid() -> serde_json::Error {
    serde_json::Error::custom("Expected a String, Bool or exact safe Integer in Entity context")
}

// RawValue has already checked JSON syntax. Work on at most 1000 characters (the
// cloud JSON number limit). Never allocate or iterate in proportion to an exponent.
pub(crate) fn integer(token: &str) -> Option<Value> {
    if token.len() > 1000 {
        return None;
    }
    let negative = token.starts_with('-');
    let magnitude = token.trim_start_matches('-');
    let (mantissa, exponent) = magnitude.split_once(['e', 'E']).unwrap_or((magnitude, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = [whole, fraction].concat();
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Some(if negative {
            Value::from(-0.0)
        } else {
            Value::from(0)
        });
    }
    // Remove trailing zeros before checking the decimal point position. Any
    // remaining fractional digit is significant, even beyond binary64 precision.
    let significant = digits.trim_end_matches('0');
    let zeros = i64::from(exponent.parse::<i32>().ok()?)
        + i64::try_from(digits.len() - significant.len()).ok()?
        - i64::try_from(fraction.len()).ok()?;
    let scale = 10_i64.checked_pow(u32::try_from(zeros).ok()?)?;
    let n = significant.parse::<i64>().ok()?.checked_mul(scale)?;
    (n <= 9_007_199_254_740_991).then(|| Value::from(if negative { -n } else { n }))
}

// Do not let a later field hide an earlier invalid locator. Compare decoded
// keys so escaped and literal spellings follow the same rule.
fn fields(raw: &str) -> serde_json::Result<BTreeMap<String, &RawValue>> {
    struct UniqueFields;
    impl<'de> serde::de::Visitor<'de> for UniqueFields {
        type Value = BTreeMap<String, &'de RawValue>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON object with unique fields")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut values = BTreeMap::new();
            while let Some((key, value)) = map.next_entry()? {
                if values.insert(key, value).is_some() {
                    return Err(M::Error::custom("duplicate reference field"));
                }
            }
            Ok(values)
        }
    }
    let mut de = serde_json::Deserializer::from_str(raw);
    let result = serde::Deserializer::deserialize_map(&mut de, UniqueFields)?;
    de.end()?;
    Ok(result)
}

fn context(raw: &str) -> serde_json::Result<Value> {
    let mut result = serde_json::Map::new();
    for (key, value) in fields(raw)? {
        let token = value.get();
        let item = match token.as_bytes()[0] {
            b'"' | b't' | b'f' => serde_json::from_str(token)?,
            b'-' | b'0'..=b'9' => integer(token).ok_or_else(invalid)?,
            _ => return Err(invalid()),
        };
        result.insert(key, item);
    }
    Ok(Value::Object(result))
}

// The route chooses the envelope. Never search arbitrary business objects for
// fields named "context" or "references".
fn field(
    raw: &str,
    name: &str,
    read: impl FnOnce(&str) -> serde_json::Result<Value>,
) -> serde_json::Result<Value> {
    let mut fields = fields(raw)?;
    let selected = fields.remove(name).map(|v| read(v.get())).transpose()?;
    let mut object = serde_json::Map::new();
    for (key, value) in fields {
        object.insert(key, serde_json::from_str(value.get())?);
    }
    if let Some(value) = selected {
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

pub(crate) fn reference(raw: &str) -> serde_json::Result<Value> {
    field(raw, "context", context)
}

/// Decode a raw Resolve input before storing it in a generic call or tool envelope.
/// The Facade still validates the full request and its authority before reading.
pub fn input(raw: &str) -> serde_json::Result<Value> {
    field(raw, "references", |items| {
        serde_json::from_str::<Vec<&RawValue>>(items)?
            .into_iter()
            .map(|item| reference(item.get()))
            .collect::<serde_json::Result<Vec<_>>>()
            .map(Value::Array)
    })
}

/// Decode the public Facade envelope on the reference resolution route.
pub fn call(raw: &str) -> serde_json::Result<Value> {
    field(raw, "input", input)
}

/// Decode a delegated or forwarded reference resolution call.
pub fn forwarded_call(raw: &str) -> serde_json::Result<Value> {
    field(raw, "call", call)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_reference_numbers() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../fixtures/reference-integers.v1.json")).unwrap();
        for case in cases {
            let literal = case["literal"].as_str().unwrap();
            let raw = r#"{"references":[{"_type":"TwinRef","type":"T","uid":"t"},{"_type":"EntityRef","type":"E","source":{"integrationId":"i"},"id":"01","con\u0074ext":{"slot":NUMBER,"bool":false,"text":"1e-400"}}]}"#.replace("NUMBER", literal);
            let result = input(&raw);
            let direct = format!(r#"{{"control":{{"mode":"direct"}},"input":{raw}}}"#);
            let forwarded = forwarded_call(&format!(r#"{{"call":{direct}}}"#));
            assert_eq!(forwarded.is_ok(), result.is_ok());
            if let Ok(envelope) = forwarded {
                assert_eq!(&envelope["call"]["input"], result.as_ref().unwrap());
            }
            if let Some(expected) = case["canonical"].as_str() {
                let value = result.unwrap();
                assert_eq!(
                    value["references"][1]["context"]["slot"].to_string(),
                    expected,
                    "{literal}"
                );
                assert_eq!(value["references"][1]["context"]["text"], "1e-400");
                assert_eq!(value["references"][1]["context"]["bool"], false);
                assert_eq!(value["references"][1]["id"], "01");
                assert_eq!(input(&value.to_string()).unwrap(), value);
            } else {
                assert!(result.is_err(), "{literal} should reject the entire batch");
            }
        }
    }

    #[test]
    fn reject_hidden_or_ambiguous_locators() {
        for bad in [
            r#"{"references":[{"context":{"n":1e-400,"n":1}}]}"#,
            r#"{"references":[{"context":{"n":1,"\u006e":1}}]}"#,
            r#"{"references":[{"context":{"n":1},"con\u0074ext":{}}]}"#,
            r#"{"references":[{"context":{"n":1e-400}}],"references":[]}"#,
            r#"{"references":[]} {}"#,
        ] {
            assert!(input(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_declared_locators_are_numeric() {
        assert_eq!(
            input(r#"{"references":[]}"#).unwrap(),
            json!({"references":[]})
        );
        for bad in [
            "null",
            "[]",
            "{}",
            "1.",
            "01",
            "+0",
            "1e",
            "NaN",
            "1e99999999999",
        ] {
            let raw = format!(r#"{{"references":[{{"context":{{"n":{bad}}}}}]}}"#);
            assert!(input(&raw).is_err(), "{raw}");
        }
    }
}
