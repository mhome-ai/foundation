use app_facade_api::{authorization, response, routing, ResponseDetail};
use serde_json::{json, Value};

#[test]
fn panel_viewer_is_the_only_document_operation_and_preserves_the_entire_source() {
    assert_eq!(
        authorization::required("/app/panel/get"),
        Some(authorization::OperationPolicy::SpaceWrite)
    );
    assert_eq!(
        routing::route_policy_for_target("/app/panel/get")
            .unwrap()
            .execution,
        routing::ExecutionSelector::Hub
    );
    for op in ["create", "update", "delete"] {
        let target = format!("/app/panel/{op}");
        assert!(authorization::required(&target).is_none());
        assert!(
            !matches!(routing::route_policy_for_target(&target), Some(policy) if policy.execution == routing::ExecutionSelector::Hub)
        );
    }
    let doc: Value = serde_json::from_str(include_str!("../fixtures/panel/document.json")).unwrap();
    for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
        let result = |path, data| {
            serde_json::to_value(response::present(path, data, detail).unwrap()).unwrap()
        };
        let output = result("/app/panel/get", doc.clone());
        let data = if detail == ResponseDetail::Full {
            output["data"].clone()
        } else {
            serde_yaml::from_str::<Value>(output["data"].as_str().unwrap()).unwrap()
        };
        assert_eq!(data, doc);
    }
}

#[test]
fn unavailable_panel_does_not_discard_layout_or_hide_member_failures() {
    let layout = json!({"cards":[{"cardId":"combo","title":"Room"}],
        "cardProblems":{"nested":{"code":"RESOURCE_UNAVAILABLE","message":"Unavailable","details":{"requestedId":"panel"}}}});
    for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
        let result = serde_json::to_value(
            response::present("/app/dashboard/canvas/layout/get", layout.clone(), detail).unwrap(),
        )
        .unwrap();
        assert_eq!(result["status"], "partial");
        assert_eq!(
            result["warnings"][0]["details"],
            json!({"cardId":"nested","requestedId":"panel"})
        );
    }
}
