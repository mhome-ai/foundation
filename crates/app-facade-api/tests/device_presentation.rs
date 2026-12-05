use app_facade_api::{
    authorization::{required, OperationPolicy},
    routing::{route_policy_for_target, ExecutionSelector},
};

#[test]
fn device_ui_routes_have_one_owner_and_space_read_admission() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let targets = manifest["domains"]["devicePresentation"]["uiRequestTargets"]
        .as_array()
        .unwrap();
    assert_eq!(targets.len(), 3);
    for target in targets {
        let target = target.as_str().unwrap();
        assert!(target.starts_with("/app/presentation/device/"));
        assert_eq!(required(target), Some(OperationPolicy::SpaceRead));
        assert_eq!(
            route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::SpaceMode
        );
    }
    assert!(manifest["domains"]["resourceRead"]
        .get("uiRequestTargets")
        .is_none());
    for retired in [
        "/app/device/view/get",
        "/app/device/history/series/get",
        "/app/device/online/list",
    ] {
        assert_eq!(required(retired), None, "{retired}");
    }
    assert_eq!(
        required("/app/device/state/get"),
        Some(OperationPolicy::SpaceRead)
    );
}

#[test]
fn presentation_preserves_full_and_shadowed_support_in_full_and_essential_responses() {
    use app_facade_api::{response, ResponseDetail};
    use serde_json::{json, Value};
    for visible in [json!(["command.enhanced"]), json!([])] {
        let twin = json!({"entityId":"camera", "capabilities":["command.native", "command.enhanced"],
            "visibleCapabilities":visible, "available":true});
        for (target, data) in [
            (
                "/app/presentation/device/view/get",
                json!({"deviceId":"camera", "widgets":[], "twin":twin}),
            ),
            (
                "/app/dashboard/canvas/content/get",
                json!({"cards":[{"cardId":"card", "widgets":[], "twin":twin}]}),
            ),
        ] {
            for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
                let result =
                    serde_json::to_value(response::present(target, data.clone(), detail).unwrap())
                        .unwrap();
                assert_eq!(result["status"], "success");
                let body: Value = match result["data"].as_str() {
                    Some(yaml) => serde_yaml::from_str(yaml).unwrap(),
                    None => result["data"].clone(),
                };
                let actual = if target.contains("canvas") {
                    &body["cards"][0]["twin"]
                } else {
                    &body["twin"]
                };
                assert_eq!(actual, &twin);
            }
        }
    }
}
