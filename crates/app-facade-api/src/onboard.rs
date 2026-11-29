//! Product onboarding transport preparation. Canonical payloads are
//! mhome-onboard-api carrier::LanAttachment / AttachmentReady. Preparation never
//! allocates credentials or reports whole-product completion.
pub const LAN_ATTACH: &str = "/app/onboard/lan/attach";
/// Physical-LAN preparation never enters through Cloud, in any environment.
pub fn requires_direct(target: &str) -> bool {
    target == LAN_ATTACH
}

#[cfg(test)]
mod tests {
    #[test]
    fn attachment_is_hub_owned_and_not_a_service_operation() {
        use crate::{authorization, routing};
        assert_eq!(
            authorization::required(super::LAN_ATTACH),
            Some(authorization::OperationPolicy::SpaceManage)
        );
        assert!(!authorization::allows_service(super::LAN_ATTACH));
        assert!(super::requires_direct(super::LAN_ATTACH));
        assert!(!super::requires_direct("/app/wave/list"));
        assert_eq!(
            routing::route_policy_for_target(super::LAN_ATTACH)
                .unwrap()
                .execution,
            routing::ExecutionSelector::Hub
        );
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
