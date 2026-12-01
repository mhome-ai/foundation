use app_facade_api::{ResponseDetail, response};
use serde_json::{Value, json};

fn present(target: &str, data: Value, detail: ResponseDetail) -> Value {
    serde_json::to_value(response::present(target, data, detail).unwrap()).unwrap()
}
fn failure(id: &str) -> Value {
    json!({"requestedId":id,"found":false,"reason":"unavailable",
        "problem":{"code":"RESOURCE_UNAVAILABLE","message":"Read failed","details":{"requestedId":id}}})
}
#[test]
fn missing_is_a_completed_lookup_while_failed_reads_retain_other_items() {
    let absent = json!({"requestedId":"missing","found":false,"reason":"not_found"});
    assert_eq!(
        present(
            "/app/automation/detail/get",
            json!({"items":[absent.clone()]}),
            ResponseDetail::Full
        )["status"],
        "success"
    );
    let data = json!({"items":[{"requestedId":"a","found":true,"automation":{"id":"a","name":"A","script":{"script":"private"},"scriptHash":"hash"}},absent,failure("b")]});
    let full = present(
        "/app/automation/detail/get",
        data.clone(),
        ResponseDetail::Full,
    );
    let essential = present(
        "/app/automation/detail/get",
        data,
        ResponseDetail::Essential,
    );
    assert_eq!(full["status"], "partial");
    assert_eq!(essential["status"], full["status"]);
    assert_eq!(full["warnings"], essential["warnings"]);
    let display: Value = serde_yaml::from_str(essential["data"].as_str().unwrap()).unwrap();
    assert_eq!(display["items"][1], full["data"]["items"][1]);
    assert_eq!(display["items"][2], full["data"]["items"][2]);
    assert_eq!(display["items"][0]["automation"]["scriptHash"], "hash");
    assert!(display["items"][0]["automation"].get("script").is_none());
}
#[test]
fn all_unavailable_is_an_error_with_per_id_diagnostics() {
    for target in ["/app/automation/detail/get", "/app/device/detail/get"] {
        let result = present(
            target,
            json!({"items":[failure("a"),failure("b")]}),
            ResponseDetail::Full,
        );
        assert_eq!(result["status"], "error");
        assert_eq!(result["error"]["details"]["items"][1]["requestedId"], "b");
    }
}
#[test]
fn a_group_projection_failure_retains_definition_without_inventing_capabilities() {
    let problem = json!({"code":"GROUP_MEMBERS_UNAVAILABLE","message":"Projection unavailable","details":{"groupId":"g:1"}});
    for (target, data) in [
        (
            "/app/device/list",
            json!({"devices":[{"entityId":"a","capabilities":[]},{"entityId":"g:1","name":"Lights","group":true,"applyState":"ready","problem":problem}]}),
        ),
        (
            "/app/device/detail/get",
            json!({"items":[{"requestedId":"g:1","found":true,"device":{"entityId":"g:1","name":"Lights","entityIds":["a"],"problem":problem}}]}),
        ),
    ] {
        let full = present(target, data.clone(), ResponseDetail::Full);
        let compact = present(target, data, ResponseDetail::Essential);
        assert_eq!(full["status"], "partial");
        assert_eq!(compact["warnings"], full["warnings"]);
        let display: Value = serde_yaml::from_str(compact["data"].as_str().unwrap()).unwrap();
        assert!(display.to_string().contains("GROUP_MEMBERS_UNAVAILABLE"));
        assert!(display.to_string().contains("Lights"));
    }
}
