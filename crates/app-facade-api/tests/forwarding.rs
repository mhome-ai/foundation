use app_facade_api::forwarding::{ActionInvocation, ForwardedCall, ForwardedResponse};
use serde_json::json;

#[test]
fn complete_forwarding_is_distinct_from_internal_dispatch() {
    let value = json!({"principal":{"kind":"user","userId":"user"},
        "caller":{"kind":"mcp","surfaceId":"mcp:grant","operationId":"op"},
        "call":{"control":{"mode":"commit","preparedActionId":"action","approvalToken":"token"},"input":null}});
    let call: ForwardedCall = serde_json::from_value(value.clone()).unwrap();
    call.call.validate().unwrap();
    assert_eq!(serde_json::to_value(call).unwrap(), value);
    assert!(
        serde_json::from_value::<ForwardedCall>(json!({"authority":{"kind":"service"},
        "call":{"control":{"mode":"direct"},"input":{}}}))
        .is_err()
    );
    let mut spoof = value;
    spoof["caller"]["threadId"] = json!("invented-thread");
    assert!(serde_json::from_value::<ForwardedCall>(spoof).is_err());
}

#[test]
fn projected_responses_stay_structured_and_invocation_kinds_remain_distinct() {
    assert!(
        serde_json::from_value::<ForwardedResponse>(json!({"kind":"text","value":"hello"}))
            .is_err()
    );
    let full = ForwardedResponse::Json(json!({"status":"success","data":"hello"}));
    let essential = ForwardedResponse::Json(json!({"status":"success","data":"hello\n"}));
    assert_ne!(
        serde_json::to_value(full).unwrap(),
        serde_json::to_value(essential).unwrap()
    );
    let mcp = ActionInvocation::Mcp {
        surface_id: "mcp:grant".into(),
        operation_id: "op".into(),
    };
    mcp.validate().unwrap();
    assert_eq!(mcp.thread_id(), None);
    assert_eq!(mcp.run_id(), None);
    assert!(ActionInvocation::Mcp {
        surface_id: " ".into(),
        operation_id: "op".into()
    }
    .validate()
    .is_err());
}

#[test]
fn shared_routing_cases_match_the_rust_executor_contract() {
    use app_facade_api::routing::{route_policy_for_target, ExecutionSelector};
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../fixtures/routing/cases.json")).unwrap();
    for case in cases {
        let actual = match route_policy_for_target(case["target"].as_str().unwrap())
            .unwrap()
            .execution
        {
            ExecutionSelector::Cloud => "cloud",
            ExecutionSelector::Connection => "connection",
            ExecutionSelector::Hub => "hub",
            ExecutionSelector::SpaceMode => "spaceMode",
            ExecutionSelector::RequestPlacement => "requestPlacement",
        };
        assert_eq!(actual, case["execution"], "{case}");
        if matches!(
            case["target"].as_str(),
            Some(
                "/app/hub/content/get"
                    | "/app/hub/content/connect"
                    | "/app/client/navigation/catalog"
                    | "/app/client/navigation/get"
                    | "/app/client/navigation/update"
                    | "/app/client/page/list"
                    | "/app/client/page/current"
                    | "/app/client/page/open"
                    | "/app/client/page/report"
                    | "/app/client/sessions/list"
                    | "/app/artifact/read/prepare"
                    | "/app/artifact/read/cancel"
                    | "/app/artifact/session/renew"
                    | "/app/artifact/session/close"
            )
        ) {
            assert_eq!(actual, "hub");
            let expected = if case["hubReady"] == true {
                "hub"
            } else if case["cloudReady"] == true {
                "cloud"
            } else {
                "unavailable"
            };
            assert_eq!(case["entry"], expected, "{case}");
        }
    }
}

#[test]
fn messaging_dialog_binding_needs_no_invented_agent_run() {
    let value = json!({"principal":{"kind":"user","userId":"sender"},
      "caller":{"kind":"messaging","surfaceId":"cs1:mp:telegram:bot:chat","operationId":"dialog:event"},
      "call":{"control":{"mode":"direct"},"input":{"dialogId":"dialog","value":{"choice":"yes"}}}});
    let call: ForwardedCall = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(call).unwrap(), value);
    let binding = ActionInvocation::Messaging {
        surface_id: "cs1:mp:telegram:bot:chat".into(),
        operation_id: "dialog:event".into(),
    };
    binding.validate().unwrap();
    assert!(binding.run_id().is_none());
    assert!(binding.thread_id().is_none());
    let mut invalid = value;
    invalid["caller"]["runId"] = json!("invented");
    assert!(serde_json::from_value::<ForwardedCall>(invalid).is_err());
}
