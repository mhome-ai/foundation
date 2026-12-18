//! Explicit, bounded reads of closed object references at the owning Space.
use crate::{object_reference::ObjectReference, FacadeProblem};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const RESOLVE: &str = "/app/reference/resolve";
pub const MAX_REFERENCES: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolveInput {
    pub references: Vec<ObjectReference>,
}
impl ResolveInput {
    pub fn validated(&self) -> Result<(), &'static str> {
        if self.references.len() > MAX_REFERENCES {
            return Err("At most 100 references are allowed");
        }
        self.references
            .iter()
            .try_for_each(ObjectReference::validate)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolveItem {
    pub reference: ObjectReference,
    /// Present only for an explicitly redirected, Space-owned Person identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_reference: Option<ObjectReference>,
    pub found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<FacadeProblem>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolveOutput {
    pub items: Vec<ResolveItem>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_closed_references_and_bounded_batches_are_admitted() {
        for input in [
            json!({"references":["id"]}),
            json!({"references":[],"spaceId":"other"}),
            json!({"references":[{"_type":"TwinRef","type":"Mac","uid":"x","name":"snapshot"}]}),
        ] {
            assert!(serde_json::from_value::<ResolveInput>(input).is_err());
        }
        let mut input: ResolveInput = serde_json::from_value(
            json!({"references":[{"_type":"TwinRef","type":"Mac","uid":"x"}]}),
        )
        .unwrap();
        assert!(input.validated().is_ok());
        input.references = vec![input.references[0].clone(); 101];
        assert!(input.validated().is_err());
    }
    #[test]
    fn person_redirects_preserve_both_identities_and_cannot_be_requested_by_the_caller() {
        let person = |id: &str| json!({"_type":"EntityRef","type":"Person","source":{"integrationId":"base"},"context":{},"id":id});
        let old = "h:00000000-0000-0000-0000-000000000001";
        let current = "h:00000000-0000-0000-0000-000000000002";
        let value = json!({"items":[{"reference":person(old),"resolvedReference":person(current),"found":true,"data":{"id":current,"name":"A","kind":"known"}}]});
        let decoded: ResolveOutput = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), value);
        assert_eq!(crate::response::essential(RESOLVE, &value), value);
        assert!(serde_json::from_value::<ResolveInput>(
            json!({"references":[person(old)],"resolvedReference":person(current)})
        )
        .is_err());
        assert!(
            serde_json::from_value::<ResolveInput>(json!({"references":[value["items"][0]]}))
                .is_err()
        );
    }

    #[test]
    fn outcomes_keep_complete_bindings_and_authority() {
        let fixture: Value =
            serde_json::from_str(include_str!("../fixtures/reference-resolution.v1.json")).unwrap();
        let input: ResolveInput = serde_json::from_value(fixture["input"].clone()).unwrap();
        input.validated().unwrap();
        let output: ResolveOutput = serde_json::from_value(fixture["output"].clone()).unwrap();
        assert_eq!(serde_json::to_value(output).unwrap(), fixture["output"]);
        assert_eq!(
            crate::authorization::required(RESOLVE),
            Some(crate::authorization::OperationPolicy::SpaceRead)
        );
        assert_eq!(
            crate::response::essential(RESOLVE, &fixture["output"]),
            fixture["output"]
        );
    }
}

/// Display preferences must never change a reference locator or saved input.
pub fn preserve_bindings(original: &Value, display: &mut Value) {
    if matches!(
        original.get("_type").and_then(Value::as_str),
        Some("EntityRef" | "TwinRef")
    ) {
        *display = original.clone();
        return;
    }
    match (original, display) {
        (Value::Object(original), Value::Object(display)) => {
            for (key, value) in display.iter_mut() {
                if let Some(source) = original.get(key) {
                    if key == "inputBindings" {
                        *value = source.clone();
                    } else {
                        preserve_bindings(source, value);
                    }
                }
            }
        }
        (Value::Array(original), Value::Array(display)) => {
            for (source, value) in original.iter().zip(display) {
                preserve_bindings(source, value);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod presentation_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn essential_preserves_bindings_and_partial_diagnostics_without_frozen_names() {
        let reference = json!({"_type":"EntityRef","type":"demo.Playlist","id":"p","source":{"integrationId":"demo.mac"},"context":{"threshold":{"_type":"Temperature","value":20,"unit":"C"}}});
        let data = json!({"items":[{"requestedId":"a","found":true,"automation":{"id":"a","inputBindings":{"$playlist":reference},"referenceData":[{"reference":reference,"found":false,"reason":"unavailable","problem":{"code":"RESOURCE_UNAVAILABLE","message":"Unavailable"}}],"script":{"script":"exact"}},"problem":{"code":"AUTOMATION_PRESENTATION_UNAVAILABLE","message":"Name unavailable"}}]});
        let response = crate::response::outcome("/app/automation/detail/get", data.clone());
        let rendered = crate::response::render_with_units(
            "/app/automation/detail/get",
            response,
            crate::ResponseDetail::Essential,
            "Asia/Shanghai",
            &std::collections::BTreeMap::from([("temperature".into(), "F".into())]),
        )
        .unwrap();
        let parsed: Value =
            serde_yaml::from_str(rendered.data().unwrap().as_str().unwrap()).unwrap();
        assert_eq!(
            parsed["items"][0]["automation"]["inputBindings"],
            data["items"][0]["automation"]["inputBindings"]
        );
        assert_eq!(
            parsed["items"][0]["automation"]["referenceData"][0]["reference"],
            reference
        );
        assert!(parsed["items"][0]["automation"].get("script").is_none());
        assert!(parsed["items"][0].get("problem").is_some());
    }
}
