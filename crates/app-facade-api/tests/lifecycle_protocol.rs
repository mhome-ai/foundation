use app_facade_api::{plugin::PluginOperationStatusOutput, FacadeResponse, ResponseDetail};
use serde_json::{json, Value};

#[test]
fn lifecycle_control_values_survive_backend_presentation_without_client_reconstruction() {
    let raw = json!({"status":"needs_input","sessionId":"ifs-1","mode":"custom","pollAfterMs":250,"expiresAt":1730615400000_i64,
        "connections":[{"connectId":"001"}],"errors":{},"ok":false,"recoverable":true,
        "view":{"stepId":"credentials","revision":7,"backStepId":"previous","resolutions":[],"values":{"$region":"001"},
            "content":{"type":"form","form":{"fields":[
                {"var":"$region","valueType":"string","control":"select","options":[{"label":"Region","value":"001"}]},
                {"var":"$enabled","valueType":"boolean","control":"select","options":[{"label":"Enabled","value":true}]}]}}}});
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
