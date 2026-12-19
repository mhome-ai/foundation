use app_facade_api::{response, ResponseDetail};
use serde_json::{json, Value};

fn present(target: &str, data: Value, detail: ResponseDetail) -> Value {
    serde_json::to_value(response::present(target, data, detail).unwrap()).unwrap()
}
fn failure(id: &str) -> Value {
    json!({"requestedId":id,"found":false,"reason":"unavailable",
        "problem":{"code":"RESOURCE_UNAVAILABLE","message":"Read failed","details":{"requestedId":id}}})
}

#[test]
fn invitation_reads_keep_known_spaces_and_identical_diagnostics_in_both_presentations() {
    let target = "/app/space/invitation/list";
    let invitation = json!({"spaceId":"home","spaceName":"Home"});
    let sender_problem = json!({"code":"INVITER_UNAVAILABLE","message":"Inviter unavailable","details":{"spaceId":"home"}});
    let absent = json!({"requestedId":"gone","found":false,"reason":"not_found"});
    for data in [
        json!({"count":1,"invitations":[invitation.clone()],"items":[{"requestedId":"home","found":true,"invitation":invitation.clone()},failure("failed"),absent.clone()]}),
        json!({"count":1,"invitations":[invitation.clone()],"items":[{"requestedId":"home","found":true,"invitation":invitation.clone(),"problem":sender_problem}]}),
    ] {
        let full = present(target, data.clone(), ResponseDetail::Full);
        let essential = present(target, data.clone(), ResponseDetail::Essential);
        assert_eq!(full["status"], "partial");
        assert_eq!(essential["status"], full["status"]);
        assert_eq!(essential["warnings"], full["warnings"]);
        assert_eq!(full["data"], data);
        let display: Value = serde_yaml::from_str(essential["data"].as_str().unwrap()).unwrap();
        assert_eq!(display, data);
        assert!(display["invitations"][0].get("inviterEmail").is_none());
    }
    for data in [
        json!({"count":0,"invitations":[],"items":[]}),
        json!({"count":0,"invitations":[],"items":[absent]}),
    ] {
        assert_eq!(
            present(target, data, ResponseDetail::Full)["status"],
            "success"
        );
    }
    for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
        let result = present(
            target,
            json!({"count":0,"invitations":[],"items":[failure("a"),failure("b")]}),
            detail,
        );
        assert_eq!(result["status"], "error");
        assert_eq!(result["error"]["code"], "RESOURCE_UNAVAILABLE");
        let visible = if result["data"].is_string() {
            serde_yaml::from_str::<Value>(result["data"].as_str().unwrap()).unwrap()
        } else {
            result.clone()
        };
        assert_eq!(visible["error"]["details"]["items"][1]["requestedId"], "b");
    }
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

#[test]
fn activity_receipts_distinguish_quiet_devices_from_failed_windows() {
    let target = "/app/device/activity/recent/list";
    let quiet = json!({"since":"10min","from":0,"until":600000,"updates":[]});
    let problem = json!({"code":"AVAILABILITY_UNAVAILABLE","message":"Could not read device availability","details":{"requestedId":"b"}});
    for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
        assert_eq!(present(target, quiet.clone(), detail)["status"], "success");
        let mut partial = quiet.clone();
        partial["items"] = json!([{"requestedId":"a","found":true},
          {"requestedId":"b","found":false,"reason":"unavailable","problem":problem}]);
        let result = present(target, partial.clone(), detail);
        assert_eq!(result["status"], "partial");
        assert_eq!(result["warnings"], json!([problem]));
        partial["items"] = json!([{"requestedId":"b","found":true,"problem":problem}]);
        partial["updates"] =
            json!([{"deviceId":"b","capabilityId":"command.test","changedAt":1000}]);
        let result = present(target, partial.clone(), detail);
        assert_eq!(result["status"], "partial");
        assert!(result["data"].to_string().contains("command.test"));
        assert_eq!(result["warnings"], json!([problem]));
        let mut failed = quiet.clone();
        failed["items"] = json!([failure("a"), failure("b")]);
        let result = present(target, failed.clone(), detail);
        assert_eq!(result["status"], "error");
        let diagnostic: Value = match detail {
            ResponseDetail::Essential => {
                serde_yaml::from_str(result["data"].as_str().unwrap()).unwrap()
            }
            ResponseDetail::Full => result.clone(),
        };
        assert_eq!(diagnostic["error"]["details"]["items"], failed["items"]);
        assert!(result["data"].is_null() || result["data"].is_string());
    }
}

#[test]
fn invitation_options_preserve_exact_ids_revisions_and_page_cursor_in_both_views() {
    let target = "/app/space/invitation/person-options";
    let id = "h:708a23b0-639f-44e1-a92c-b14b88d748ae";
    let card = json!({"id":id,"name":"Alex","revision":"9"});
    for data in [
        json!({"items":[]}),
        json!({"items":[card]}),
        json!({"items":[card],"nextCursor":id}),
    ] {
        let full = present(target, data.clone(), ResponseDetail::Full);
        let essential = present(target, data.clone(), ResponseDetail::Essential);
        assert_eq!(full, json!({"status":"success","data":data}));
        assert_eq!(essential["status"], "success");
        let display: Value = serde_yaml::from_str(essential["data"].as_str().unwrap()).unwrap();
        assert_eq!(display, data);
    }
}
