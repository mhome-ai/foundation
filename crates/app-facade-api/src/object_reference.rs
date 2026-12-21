//! Closed object identities. Execution versions and credentials are never part of a reference.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Canonical text projection cases shared by registry-only consumers.
pub const PROJECTION_CONFORMANCE_JSON: &str =
    include_str!("../fixtures/chat-reference-projection.conformance.json");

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
#[serde(remote = "Self", tag = "_type", deny_unknown_fields)]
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

// An internally tagged enum buffers its fields before dispatching on _type.
// Capture JSON before that buffer can round a context literal to f64.
impl<'de> Deserialize<'de> for ObjectReference {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let raw = Box::<serde_json::value::RawValue>::deserialize(de)?;
        let value =
            crate::reference_json::reference(raw.get()).map_err(serde::de::Error::custom)?;
        Self::deserialize(value).map_err(serde::de::Error::custom)
    }
}

impl Serialize for ObjectReference {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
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
                for (name, item) in context {
                    let valid = match item {
                        Value::String(_) | Value::Bool(_) => true,
                        Value::Number(n) => {
                            crate::reference_json::integer(&n.to_string()).is_some()
                        }
                        _ => false,
                    };
                    if name == "_type" || name.trim().is_empty() || !valid {
                        return Err(
                            "Entity context requires named String, Bool or safe Integer fields",
                        );
                    }
                }
                Ok(())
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
                _ => a == b,
            }
        }
        if !self.same_identity(other) {
            return false;
        }
        match (self, other) {
            (Self::EntityRef { context: a, .. }, Self::EntityRef { context: b, .. }) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(key, item)| b.get(key).is_some_and(|other| value(item, other)))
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
