//! Closed object identities. Execution versions and credentials are never part of a reference.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReferenceSource {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_text"
    )]
    pub integration_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_text"
    )]
    pub package_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_text"
    )]
    pub connection_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_text"
    )]
    pub association_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "_type", deny_unknown_fields)]
pub enum ObjectReference {
    EntityRef {
        #[serde(rename = "type")]
        object_type: String,
        id: String,
        source: ReferenceSource,
        context: Map<String, Value>,
    },
    TwinRef {
        #[serde(rename = "type")]
        object_type: String,
        uid: String,
    },
}

impl ObjectReference {
    /// Protocol validation only; this does not validate a provider's business object.
    pub fn validate(&self) -> Result<(), &'static str> {
        fn text(value: &str) -> Result<(), &'static str> {
            if value.trim().is_empty() {
                Err("Reference identity must not be blank")
            } else {
                Ok(())
            }
        }
        fn value(item: &Value) -> Result<(), &'static str> {
            match item {
                Value::Array(items) => items.iter().try_for_each(value),
                Value::Object(items) => {
                    if matches!(
                        items.get("_type").and_then(Value::as_str),
                        Some("EntityRef" | "TwinRef" | "GroupTarget")
                    ) {
                        return Err("Reference context must contain only Value data");
                    }
                    items.values().try_for_each(value)
                }
                _ => Ok(()),
            }
        }
        match self {
            Self::EntityRef {
                object_type,
                id,
                source,
                context,
            } => {
                text(object_type)?;
                text(id)?;
                match (&source.integration_id, &source.package_id) {
                    (Some(id), None) => text(id)?,
                    (None, Some(id)) if source.connection_id.is_none() => text(id)?,
                    _ => return Err("Reference requires exactly one logical source owner"),
                }
                if let Some(id) = &source.connection_id {
                    text(id)?;
                }
                if let Some(id) = &source.association_id {
                    text(id)?;
                }
                value(&Value::Object(context.clone()))
            }
            Self::TwinRef { object_type, uid } => {
                text(object_type)?;
                text(uid)
            }
        }
    }

    /// Complete locator equality using the existing binary64 Number wire semantics.
    pub fn same_binding(&self, other: &Self) -> bool {
        fn value(a: &Value, b: &Value) -> bool {
            match (a, b) {
                (Value::Number(a), Value::Number(b)) => {
                    a.as_f64().map(f64::to_bits) == b.as_f64().map(f64::to_bits)
                }
                (Value::Array(a), Value::Array(b)) => {
                    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| value(a, b))
                }
                (Value::Object(a), Value::Object(b)) => {
                    a.len() == b.len()
                        && a.iter()
                            .all(|(key, a)| b.get(key).is_some_and(|b| value(a, b)))
                }
                _ => a == b,
            }
        }
        if !self.same_identity(other) {
            return false;
        }
        match (self, other) {
            (Self::EntityRef { context: a, .. }, Self::EntityRef { context: b, .. }) => {
                value(&Value::Object(a.clone()), &Value::Object(b.clone()))
            }
            _ => true,
        }
    }

    /// Language identity; use the complete reference for read/cache binding keys.
    pub fn same_identity(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::EntityRef {
                    object_type: a,
                    id: ai,
                    source: s,
                    ..
                },
                Self::EntityRef {
                    object_type: b,
                    id: bi,
                    source: t,
                    ..
                },
            ) => a == b && ai == bi && s == t,
            (
                Self::TwinRef {
                    object_type: a,
                    uid: ai,
                },
                Self::TwinRef {
                    object_type: b,
                    uid: bi,
                },
            ) => a == b && ai == bi,
            _ => false,
        }
    }
}

fn present_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}
