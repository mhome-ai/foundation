//! Onboarding discovery and carrier preparation on the selected Hub.
//! Only the device can establish operation progress and completion.
pub const BLE_DISCOVER: &str = "/app/onboard/ble/discover";
pub const ATTACH: &str = "/app/onboard/attach";
pub const RESULT_GET: &str = "/app/onboard/result/get";

/// All three operations require a directly authenticated local User Client.
pub fn requires_direct(target: &str) -> bool {
    matches!(target, BLE_DISCOVER | ATTACH | RESULT_GET)
}

#[cfg(test)]
mod tests {
    #[test]
    fn onboarding_targets_are_direct_user_hub_operations() {
        use crate::{authorization, routing};
        for target in [super::BLE_DISCOVER, super::ATTACH, super::RESULT_GET] {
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
        for unregistered in [
            "/app/onboard/lan/attach",
            "/onboard/ble/open",
            "/onboard/ble/exchange",
            "/onboard/ble/close",
        ] {
            assert!(authorization::required(unregistered).is_none());
            assert!(!super::requires_direct(unregistered));
        }
    }

    #[test]
    fn native_control_renders_declared_milliseconds_without_changing_full_status() {
        for target in [
            "/local/onboard/status",
            "/local/onboard/start",
            "/local/onboard/retry",
            "/local/onboard/observe",
            "/local/onboard/input",
            super::RESULT_GET,
        ] {
            let status = serde_json::json!({"updatedAtMs":1700000000123u64,"phase":"wave","state":"running"});
            let raw = crate::FacadeResponse::success(if target == super::RESULT_GET {
                status
            } else {
                serde_json::json!({"sessionId":"fixture","status":status})
            });
            assert_eq!(
                crate::response::render(target, raw.clone(), crate::ResponseDetail::Full).unwrap(),
                raw
            );
            let essential =
                crate::response::render(target, raw, crate::ResponseDetail::Essential).unwrap();
            let data: serde_json::Value =
                serde_yaml::from_str(essential.data().unwrap().as_str().unwrap()).unwrap();
            let status = if target == super::RESULT_GET {
                &data
            } else {
                &data["status"]
            };
            assert_eq!(
                status["updatedAtMs"],
                "2023-11-14 22:13:20.123 +00:00 (UTC)"
            );
            assert_eq!(status["state"], "running");
        }
    }
}
