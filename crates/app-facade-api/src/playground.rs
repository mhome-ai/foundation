//! Management of an already prepared Playground environment on the selected Hub.
//! These operations never accept Provider addresses, credentials or another Space identity.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const GET: &str = "/app/playground/get";
pub const CAPABILITY_GET: &str = "/app/playground/capability/get";
pub const MODEL_LIST: &str = "/app/playground/model/list";
pub const DEVICE_CREATE: &str = "/app/playground/device/create";
pub const DEVICE_RENAME: &str = "/app/playground/device/rename";
pub const DEVICE_DELETE: &str = "/app/playground/device/delete";
pub const STATE_UPDATE: &str = "/app/playground/state/update";
pub const EVENT_TRIGGER: &str = "/app/playground/event/trigger";
pub const COMMAND_INVOKE: &str = "/app/playground/command/invoke";
pub const CLOCK_ADVANCE: &str = "/app/playground/clock/advance";
pub const TARGETS: &[&str] = &[
    GET,
    MODEL_LIST,
    CAPABILITY_GET,
    DEVICE_CREATE,
    DEVICE_RENAME,
    DEVICE_DELETE,
    STATE_UPDATE,
    EVENT_TRIGGER,
    COMMAND_INVOKE,
    CLOCK_ADVANCE,
];

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyInput {}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateDeviceInput {
    pub model_id: String,
    pub display_name: String,
    #[serde(default)]
    pub attributes: Map<String, Value>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceInput {
    pub device_id: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenameDeviceInput {
    pub device_id: String,
    pub display_name: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityInput {
    pub device_id: String,
    pub capability: String,
    #[serde(default)]
    pub payload: Map<String, Value>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TriggerEventInput {
    pub device_id: String,
    pub capability: String,
    #[serde(default)]
    pub payload: Map<String, Value>,
    /// False sends a validated transient observation without changing stored state.
    #[serde(default)]
    pub update_state: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdvanceClockInput {
    pub device_id: String,
    pub seconds: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandHistory {
    pub id: i64,
    pub device_id: String,
    pub capability: String,
    pub request: Value,
    pub response: Value,
    pub status: String,
    pub created_at: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Device {
    pub id: String,
    pub display_name: String,
    pub model_id: String,
    pub capabilities: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_eligibility: Option<crate::media_session::MediaEligibility>,
    pub attributes: Map<String, Value>,
    pub capability_data: Map<String, Value>,
    pub command_history: Vec<CommandHistory>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EnvironmentOutput {
    pub devices: Vec<Device>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Model {
    pub model_id: String,
    pub display_name: String,
    pub capabilities: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_eligibility: Option<crate::media_session::MediaEligibility>,
    pub default_attributes: Map<String, Value>,
    pub capability_data: Map<String, Value>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelsOutput {
    pub models: Vec<Model>,
}
/// The selected state, discovery data or command result; null for a void command.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityOutput {
    pub result: Value,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        authorization::{self, OperationPolicy},
        routing::{self, ExecutionSelector},
    };
    use serde_json::json;
    #[test]
    fn playground_targets_use_the_selected_hub_and_explicit_business_authority() {
        for target in TARGETS {
            assert_eq!(
                routing::route_policy_for_target(target).unwrap().execution,
                ExecutionSelector::Hub
            );
            assert_eq!(
                authorization::required(target),
                Some(if [GET, MODEL_LIST, CAPABILITY_GET].contains(target) {
                    OperationPolicy::SpaceRead
                } else {
                    OperationPolicy::SpaceManage
                })
            );
            assert!(!authorization::allows_service(target));
        }
        assert_eq!(authorization::required("/app/playground/relay"), None);
    }
    #[test]
    fn inputs_cannot_change_authority_or_turn_management_into_an_arbitrary_provider_call() {
        for key in [
            "spaceId",
            "scopeId",
            "environmentId",
            "providerUrl",
            "credential",
            "operation",
            "callbackUrl",
        ] {
            assert!(serde_json::from_value::<CapabilityInput>(
                json!({"deviceId":"lamp","capability":"state.lightBrightness",key:"foreign"})
            )
            .is_err());
            assert!(serde_json::from_value::<EmptyInput>(json!({key:"foreign"})).is_err());
        }
        assert!(serde_json::from_value::<CapabilityInput>(
            json!({"deviceId":"lamp","capability":"state.lightBrightness","payload":null})
        )
        .is_err());
        assert!(
            !serde_json::from_value::<TriggerEventInput>(
                json!({"deviceId":"lamp","capability":"state.lightBrightness"})
            )
            .unwrap()
            .update_state
        );
    }
}
