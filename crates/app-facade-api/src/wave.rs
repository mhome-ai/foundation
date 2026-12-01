//! Core-native existing-network Wave admission. Keys/grants never use this DTO.
use serde::{Deserialize, Serialize};
pub const LIST: &str = "/app/wave/list";
pub const REFRESH: &str = "/app/wave/refresh";
pub const REMOVE: &str = "/app/wave/remove";
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct EmptyInput {}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceInput {
    pub device_id: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoveInput {
    pub device_id: String,
    #[serde(default)]
    pub forget_after_device_reset: bool,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoveResult {
    pub device_id: String,
    pub grant_state: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub device_id: String,
    pub grant_state: String,
    /// Read-only prepared business projection; not online/enablement status.
    pub inventory_state: String,
    pub entity_ids: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdmissionResult {
    pub device_id: String,
    pub grant_state: String,
    pub inventory_state: String,
    pub entity_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn wave_management_is_hub_routed_and_requires_manage() {
        for target in [LIST, REFRESH, REMOVE] {
            assert_eq!(
                crate::authorization::required(target),
                Some(crate::authorization::OperationPolicy::SpaceManage)
            );
            assert!(!crate::authorization::allows_service(target));
        }
        assert_eq!(crate::authorization::required("/app/wave/pair"), None);
    }
    #[test]
    fn management_inputs_cannot_supply_authority_routes_or_credentials() {
        for key in ["spaceId", "hubId", "address", "grant", "privateKey"] {
            assert!(serde_json::from_value::<DeviceInput>(
                json!({"deviceId":"fixture",key:"foreign"})
            )
            .is_err());
        }
        assert!(serde_json::from_value::<EmptyInput>(json!({"address":"1.2.3.4"})).is_err());
        assert_eq!(crate::authorization::required("/app/wave/discover"), None);
    }
}
