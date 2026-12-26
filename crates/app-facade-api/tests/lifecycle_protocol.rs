use app_facade_api::{plugin::PluginOperationStatusOutput, FacadeResponse, ResponseDetail};
use serde_json::{json, Value};

#[test]
fn lifecycle_control_values_survive_backend_presentation_without_client_reconstruction() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../fixtures/interaction-flow.conformance.json"
    ))
    .unwrap();
    let mut view = fixture["view"].clone();
    check_lifecycle_view("needs_input", &view);
    view["backStepId"] = json!("previous");
    view["readyToComplete"] = json!(true);
    view["confirmSummary"] = json!({"title":"Save camera","items":[{"label":"Camera","value":"001"},{"label":"Enabled","value":true}]});
    view["content"]["form"]["fields"][0]["options"] = json!([{"label":"Camera","value":"001"}]);
    view["values"]["$host"] = json!("001");
    check_lifecycle_view("needs_confirmation", &view);
}

fn check_lifecycle_view(status: &str, wire: &Value) {
    let view: app_facade_api::interaction_flow::InteractionFlowView =
        serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&view).unwrap(), *wire);
    let raw = json!({"status":status,"sessionId":view.session_id,"mode":"custom","pollAfterMs":250,"expiresAt":1730615400000_i64,
        "connections":[{"connectId":"001"}],"errors":{},"ok":false,"recoverable":true,"view":view});
    for route in ["install", "connect", "uninstall", "disconnect"] {
        for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
            let response = app_facade_api::response::render_in_timezone(
                &format!("/app/integration/{route}"),
                FacadeResponse::success(raw.clone()),
                detail,
                "Asia/Shanghai",
            )
            .unwrap();
            let data = match response.data().unwrap() {
                Value::String(text) => serde_yaml::from_str::<Value>(text).unwrap(),
                value => value.clone(),
            };
            for field in [
                "status",
                "sessionId",
                "mode",
                "pollAfterMs",
                "connections",
                "errors",
                "ok",
                "recoverable",
                "view",
            ] {
                assert_eq!(data[field], raw[field], "{route}: {field}");
            }
            if detail == ResponseDetail::Essential && matches!(route, "install" | "connect") {
                assert_eq!(
                    data["expiresAt"],
                    "2024-11-03 14:30:00 +08:00 (Asia/Shanghai)"
                );
            } else {
                assert_eq!(data["expiresAt"], raw["expiresAt"]);
            }
        }
    }
}

#[test]
fn app_operation_receipt_is_separate_from_strict_node_wire_and_never_accepts_arguments() {
    let receipt = json!({"invocationId":"original","nodeId":"camera-1","nodeType":"camera","sourceManifestSha256":"a".repeat(64),
        "bindingRevision":"b".repeat(64),"contractId":"example.camera","operationId":"connect"});
    for status in ["notFound", "accepted", "completed"] {
        let mut data = json!({"status":status,"receipt":receipt});
        if status == "completed" {
            data["result"] = json!({"id":"device-1"});
        }
        let parsed: PluginOperationStatusOutput = serde_json::from_value(data.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), data);
        for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
            let response = app_facade_api::response::render(
                "/app/plugin/operation/status",
                FacadeResponse::success(data.clone()),
                detail,
            )
            .unwrap();
            let rendered = match response.data().unwrap() {
                Value::String(text) => serde_yaml::from_str::<Value>(text).unwrap(),
                value => value.clone(),
            };
            assert_eq!(rendered, data);
        }
        assert!(
            serde_json::from_value::<core_api::interaction_flow::FlowSubmissionResponse>(
                data.clone()
            )
            .is_err()
        );
        data["receipt"]["arguments"] = json!({"password":"forbidden"});
        assert!(serde_json::from_value::<PluginOperationStatusOutput>(data).is_err());
    }
}
