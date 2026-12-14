//! Onboarding discovery and carrier preparation on the selected Hub.
//! Neither operation grants authority or reports completion.
pub const BLE_DISCOVER: &str = "/app/onboard/ble/discover";
pub const LAN_ATTACH: &str = "/app/onboard/lan/attach";

/// Both operations require a directly authenticated local User Client.
pub fn requires_direct(target: &str) -> bool {
    matches!(target, BLE_DISCOVER | LAN_ATTACH)
}

#[cfg(test)]
mod tests {
    #[test]
    fn discovery_and_attachment_are_direct_user_hub_operations() {
        use crate::{authorization, routing};
        for target in [super::BLE_DISCOVER, super::LAN_ATTACH] {
            assert_eq!(
                authorization::required(target),
                Some(authorization::OperationPolicy::SpaceManage)
            );
            assert!(!authorization::allows_service(target));
            assert!(super::requires_direct(target));
            assert_eq!(
                routing::route_policy_for_target(target).unwrap().execution,
                routing::ExecutionSelector::Hub
            );
        }
        assert!(!super::requires_direct("/app/wave/list"));
    }

    #[test]
    fn native_control_renders_declared_milliseconds_without_changing_full_status() {
        let target = "/local/onboard/status";
        let raw = crate::FacadeResponse::success(serde_json::json!({"sessionId":"fixture",
            "status":{"updatedAtMs":1700000000123u64,"phase":"wave","state":"running"}}));
        assert_eq!(
            crate::response::render(target, raw.clone(), crate::ResponseDetail::Full).unwrap(),
            raw
        );
        let essential =
            crate::response::render(target, raw, crate::ResponseDetail::Essential).unwrap();
        let data: serde_json::Value =
            serde_yaml::from_str(essential.data().unwrap().as_str().unwrap()).unwrap();
        assert_eq!(
            data["status"]["updatedAtMs"],
            "2023-11-14 22:13:20.123 +00:00 (UTC)"
        );
        assert_eq!(data["status"]["state"], "running");
    }
}
