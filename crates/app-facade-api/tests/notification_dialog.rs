use app_facade_api::{response, ResponseDetail};
use serde_json::json;

#[test]
fn history_essential_localizes_only_declared_fields() {
    let ms = 1735689600000_i64;
    let dialog =
        json!({"createdAt":ms,"expiresAt":ms,"statusUpdatedAt":ms,"value":{"createdAt":ms}});
    for (target, data, count) in [
        (
            "/app/notification/list",
            json!({"notifications":[{"timestamp":ms}]}),
            1,
        ),
        (
            "/app/notification/detail",
            json!({"items":[{"requestedId":"n","found":true,"resource":{"timestamp":ms}}]}),
            1,
        ),
        ("/app/dialog/list", json!({"dialogs":[dialog]}), 3),
        (
            "/app/dialog/detail",
            json!({"items":[{"requestedId":"d","found":true,"resource":dialog}]}),
            3,
        ),
        (
            "/app/dialog/reply",
            json!({"accepted":true,"dialog":dialog}),
            3,
        ),
    ] {
        let full = response::present(target, data.clone(), ResponseDetail::Full).unwrap();
        assert_eq!(full.data(), Some(&data));
        let result =
            response::present_in_timezone(target, data, ResponseDetail::Essential, "Asia/Shanghai")
                .unwrap();
        let text = result.data().unwrap().as_str().unwrap();
        assert_eq!(
            text.matches("08:00:00 +08:00 (Asia/Shanghai)").count(),
            count,
            "{target}: {text}"
        );
        if count == 3 {
            assert_eq!(text.matches("1735689600000").count(), 1);
        }
    }
}

#[test]
fn selected_and_list_failures_keep_id_and_authoritative_outcome() {
    for target in [
        "/app/dialog/detail",
        "/app/notification/detail",
        "/app/dialog/list",
    ] {
        for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
            let failed = json!({"found":false,"requestedId":"b","reason":"unavailable","problem":{"code":"RESOURCE_UNAVAILABLE","message":"unavailable","details":{"requestedId":"b"}}});
            for (items, status) in [
                (json!([failed]), "error"),
                (json!([{"requestedId":"a","found":true},failed]), "partial"),
                (
                    json!([{"requestedId":"c","found":false,"reason":"not_found"}]),
                    "success",
                ),
            ] {
                let result = serde_json::to_value(
                    response::present(target, json!({"items":items}), detail).unwrap(),
                )
                .unwrap();
                assert_eq!(result["status"], status, "{target} {result}");
                if status == "error" {
                    let visible = if let Some(text) = result["data"].as_str() {
                        serde_yaml::from_str(text).unwrap()
                    } else {
                        result.clone()
                    };
                    assert_eq!(visible["error"]["details"]["items"][0]["requestedId"], "b");
                }
                if status == "partial" {
                    assert_eq!(result["warnings"][0]["details"]["requestedId"], "b");
                }
            }
        }
    }
}
