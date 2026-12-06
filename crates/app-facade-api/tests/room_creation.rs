use app_facade_api::{response, ResponseDetail};
use serde_json::{json, Value};

#[test]
fn incomplete_creation_preserves_the_same_receipt_in_full_and_essential() {
    for field in ["failed", "uncertain", "notAttempted"] {
        let mut data = json!({"rooms": [{"roomId":"r1","roomName":"One","index":0,"deviceCount":0,"deviceIds":[]}]});
        data[field] = json!([{"roomId":"r2","roomName":"Two"}]);
        let full = serde_json::to_value(
            response::present("/app/room/create", data.clone(), ResponseDetail::Full).unwrap(),
        )
        .unwrap();
        let essential = serde_json::to_value(
            response::present("/app/room/create", data.clone(), ResponseDetail::Essential).unwrap(),
        )
        .unwrap();
        assert_eq!(full["status"], "partial");
        assert_eq!(essential["status"], "partial");
        assert_eq!(full["data"], data);
        assert_eq!(
            serde_yaml::from_str::<Value>(essential["data"].as_str().unwrap()).unwrap(),
            data
        );
    }
    let full = serde_json::to_value(
        response::present(
            "/app/room/create",
            json!({"rooms":[]}),
            ResponseDetail::Full,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(full["status"], "success");
}
