use app_facade_api::{authorization, response, routing, ResponseDetail};
use serde_json::{json, Value};

#[test]
fn panel_routes_require_write_and_preserve_the_entire_source() {
    for op in ["get", "create", "update", "delete"] {
        let target = format!("/app/panel/{op}");
        assert_eq!(
            authorization::required(&target),
            Some(authorization::OperationPolicy::SpaceWrite)
        );
        assert_eq!(
            routing::route_policy_for_target(&target).unwrap().execution,
            routing::ExecutionSelector::Hub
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
        assert_eq!(
            result("/app/panel/delete", json!({"success": true})),
            json!({"status":"success"})
        );
    }
}
