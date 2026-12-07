use app_facade_api::{automation::*, response, ResponseDetail};
use serde_json::json;

#[test]
fn controls_return_state_in_both_presentations_and_reject_old_acknowledgements() {
    for target in [START, STOP] {
        let data = json!({"automationId":"a","accepted":true,"stateStatus":"known","enabled":false,"running":false});
        let full = response::present(target, data.clone(), ResponseDetail::Full).unwrap();
        assert_eq!(full.data(), Some(&data));
        let essential = response::present(target, data, ResponseDetail::Essential).unwrap();
        let text = essential.data().unwrap().as_str().unwrap();
        assert!(text.contains("running: false"));
        assert!(!response::is_acknowledgement(target));
        let invalid = response::outcome(target, json!({"success":true}));
        assert_eq!(
            serde_json::to_value(invalid).unwrap()["error"]["code"],
            "INVALID_RESPONSE"
        );
    }
}

#[test]
fn closed_inputs_separate_rename_from_description_and_identity_from_display_context() {
    serde_json::from_value::<StartInput>(
        json!({"automationId":"a","timezone":"Asia/Shanghai","locationSymbol":"Local"}),
    )
    .unwrap();
    for invalid in [
        json!({"automationId":"a","actor":"someone"}),
        json!({"automationId":"a","sideData":{}}),
    ] {
        assert!(serde_json::from_value::<StartInput>(invalid).is_err());
    }
    assert!(
        serde_json::from_value::<StopInput>(json!({"automationId":"a","timezone":"UTC"})).is_err()
    );
    assert!(serde_json::from_value::<DescriptionInput>(
        json!({"automationId":"a","expectedScriptHash":"h","name":"new"})
    )
    .is_err());
    assert!(serde_json::from_value::<RenameInput>(
        json!({"automationId":"a","name":"new","script":{}})
    )
    .is_err());
    assert_eq!(
        app_facade_api::authorization::required(RENAME),
        Some(app_facade_api::authorization::OperationPolicy::SpaceWrite)
    );
}

#[test]
fn diagnostics_and_instance_list_accept_only_automation_identity() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/automation.v1.schema.json")).unwrap();
    let compile = |name: &str| jsonschema::validator_for(&schema["$defs"][name]).unwrap();
    let list = compile("instanceListInput");
    let get = compile("diagnosticGetInput");
    let identity = json!({"automationId":"a"});
    assert!(list.is_valid(&identity));
    assert!(get.is_valid(&identity));
    for value in [
        json!({"automationId":"a","cursor":"x"}),
        json!({"automationId":"a","limit":10}),
    ] {
        assert!(!list.is_valid(&value));
        assert!(!get.is_valid(&value));
    }
    for value in [
        json!({}),
        json!({"automationId":" "}),
        json!({"automationId":"a","threadId":0}),
    ] {
        assert!(!list.is_valid(&value));
        assert!(!get.is_valid(&value));
    }
    assert!(schema["$defs"].get("diagnosticReadInput").is_none());
    for limit in [0, 1, 100, 101] {
        assert!(!get.is_valid(&json!({"automationId":"a","limit":limit})));
    }
}

#[test]
fn save_version_is_caller_selected_and_required_only_for_updates() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/automation.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema["$defs"]["saveVersion"]).unwrap();
    for value in [
        json!({}),
        json!({"automationId":null,"expectedScriptHash":null}),
        json!({"automationId":"a","expectedScriptHash":"original"}),
    ] {
        assert!(validator.is_valid(&value), "{value}");
    }
    for value in [
        json!({"automationId":"a"}),
        json!({"automationId":"a","expectedScriptHash":null}),
        json!({"automationId":"a","expectedScriptHash":" "}),
        json!({"expectedScriptHash":"fresh"}),
    ] {
        assert!(!validator.is_valid(&value), "{value}");
    }
}

#[test]
fn committed_mutation_partials_precede_legacy_failure_flags() {
    for (target, data) in [
        (
            "/app/automation/save",
            json!({"automationId":"a","restoreIssue":"failed"}),
        ),
        (
            "/app/automation/snapshot/rollback",
            json!({"automationId":"a","snapshotId":"v","success":false,"restoreIssue":"unconfirmed"}),
        ),
        (
            "/app/presentation/automation/overview/save",
            json!({"automationId":"a","restoreIssue":"failed"}),
        ),
        (
            "/app/automation/delete",
            json!({"success":false,"deletedIds":["a"],"failedIds":["b"]}),
        ),
    ] {
        let response = serde_json::to_value(response::outcome(target, data.clone())).unwrap();
        assert_eq!(response["status"], "partial", "{target}: {response}");
        assert_eq!(response["data"], data);
        for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
            let shown =
                serde_json::to_value(response::present(target, data.clone(), detail).unwrap())
                    .unwrap();
            assert_eq!(shown["status"], "partial", "{target}: {shown}");
            assert!(shown.get("data").is_some());
        }
    }
    for (data, expected) in [
        (
            json!({"success":true,"deletedIds":["a"],"failedIds":[]}),
            "success",
        ),
        (
            json!({"success":false,"deletedIds":[],"failedIds":["a"]}),
            "error",
        ),
    ] {
        assert_eq!(
            serde_json::to_value(response::outcome("/app/automation/delete", data)).unwrap()
                ["status"],
            expected
        );
    }
    assert_eq!(
        serde_json::to_value(response::outcome(
            "/app/automation/save",
            json!({"automationId":"a","restoreIssue":null})
        ))
        .unwrap()["status"],
        "success"
    );
}
