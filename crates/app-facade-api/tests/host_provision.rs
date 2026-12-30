use app_facade_api::host_provision::{
    HostFinishResponse, ProvisionSession, ProvisionState, APP_CAPABILITY, APP_INFO_LABEL,
    APP_INFO_LOCKED, APP_INFO_LOCKED_FOR_MS, CLAIM_TOKEN_LEN, CODE_LOCKOUT_MAX_MS, CODE_LOCKOUT_MS,
    EVENT_TARGETS, HOST_ENDPOINT_UUIDS, LOCAL_TARGETS, MAX_ATTRIBUTE_BYTES, SCAN_TIMEOUT_MS,
};
use app_facade_api::pod::{DeviceKind, BLE_KIND_HOST};
use serde_json::Value;

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap())
        .collect()
}

#[test]
fn manifest_matches_the_rust_contract() {
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/host-provision-targets.v1.json")).unwrap();
    assert_eq!(strings(&manifest["localTargets"]), LOCAL_TARGETS);
    assert_eq!(strings(&manifest["eventTargets"]), EVENT_TARGETS);
    assert_eq!(manifest["localPayload"], "domainInput");
    assert_eq!(manifest["localForwardable"], false);
    assert_eq!(manifest["ble"]["kind"], BLE_KIND_HOST);
    for (name, uuid) in HOST_ENDPOINT_UUIDS {
        assert_eq!(
            manifest["ble"]["customEndpointUuids"][name], *uuid,
            "{name}"
        );
    }
    assert_eq!(manifest["ble"]["appInfoLabel"], APP_INFO_LABEL);
    assert_eq!(manifest["ble"]["appCapability"], APP_CAPABILITY);
    assert_eq!(manifest["ble"]["appInfoLocked"], APP_INFO_LOCKED);
    assert_eq!(
        manifest["ble"]["appInfoLockedForMs"],
        APP_INFO_LOCKED_FOR_MS
    );
    assert_eq!(manifest["ble"]["maxAttributeBytes"], MAX_ATTRIBUTE_BYTES);
    assert_eq!(manifest["ble"]["scanTimeoutMs"], SCAN_TIMEOUT_MS);
    assert_eq!(manifest["codeLockout"]["initialMs"], CODE_LOCKOUT_MS);
    assert_eq!(manifest["codeLockout"]["maxMs"], CODE_LOCKOUT_MAX_MS);
    assert_eq!(manifest["claimTokenLength"], CLAIM_TOKEN_LEN);
    let contract = include_str!("../contract/host-provisioning-v1.md");
    for target in LOCAL_TARGETS {
        assert!(contract.contains(target), "{target}");
    }
    assert!(contract.contains("claimToken"));
    let facade: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    assert_eq!(
        facade["domains"]["hostProvision"]["targets"],
        "manifest/host-provision-targets.v1.json"
    );
}

fn validator() -> jsonschema::Validator {
    let discovery: Value =
        serde_json::from_str(include_str!("../schema/pod-discovery.v1.schema.json")).unwrap();
    let provision: Value =
        serde_json::from_str(include_str!("../schema/host-provision.v1.schema.json")).unwrap();
    jsonschema::options()
        .with_resource(
            "https://schemas.mhome.ai/app-facade/pod-commission.v1.schema.json",
            jsonschema::Resource::from_contents(
                serde_json::from_str(include_str!("../schema/pod-commission.v1.schema.json"))
                    .unwrap(),
            )
            .unwrap(),
        )
        .with_resource(
            "https://schemas.mhome.ai/app-facade/pod-discovery.v1.schema.json",
            jsonschema::Resource::from_contents(discovery).unwrap(),
        )
        .build(&provision)
        .unwrap()
}

#[test]
fn fixture_matches_type_and_schema() {
    let schema = validator();
    let raw: Value =
        serde_json::from_str(include_str!("../fixtures/host-provision.completed.json")).unwrap();
    assert!(schema.is_valid(&raw), "{raw}");
    let session: ProvisionSession = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(session.state, ProvisionState::Completed);
    assert_eq!(session.candidate.kind, DeviceKind::Host);
    session.validate().unwrap();

    assert!(raw.get("claimToken").is_none());
    assert_eq!(
        session.result.as_ref().unwrap().host_id,
        session.host.as_ref().unwrap().host_id
    );
    let mut exposed_token = raw.clone();
    exposed_token["claimToken"] = Value::from("A".repeat(CLAIM_TOKEN_LEN));
    assert!(!schema.is_valid(&exposed_token));
    assert!(serde_json::from_value::<ProvisionSession>(exposed_token).is_err());
    let mut early_result = raw.clone();
    early_result["state"] = Value::from("authorizing");
    assert!(!schema.is_valid(&early_result));
    assert!(serde_json::from_value::<ProvisionSession>(early_result)
        .unwrap()
        .validate()
        .is_err());
    let mut missing_result = raw.clone();
    missing_result.as_object_mut().unwrap().remove("result");
    assert!(!schema.is_valid(&missing_result));
    assert!(serde_json::from_value::<ProvisionSession>(missing_result)
        .unwrap()
        .validate()
        .is_err());

    let mut no_addresses = raw.clone();
    no_addresses.as_object_mut().unwrap().remove("addresses");
    assert!(schema.is_valid(&no_addresses));

    let finish: HostFinishResponse = serde_json::from_value(
        serde_json::json!({ "ok": true, "claimToken": "A".repeat(CLAIM_TOKEN_LEN) }),
    )
    .unwrap();
    assert!(app_facade_api::host_provision::is_claim_token(
        finish.claim_token.as_deref().unwrap()
    ));

    let mut no_host = raw.clone();
    no_host.as_object_mut().unwrap().remove("host");
    assert!(!schema.is_valid(&no_host));
    let session: ProvisionSession = serde_json::from_value(no_host).unwrap();
    assert!(session.validate().is_err());

    for (state, code, valid) in [
        ("failed", Some("disconnected"), true),
        ("failed", None, false),
        ("awaiting_code", Some("code_rejected"), true),
        ("awaiting_wifi", Some("wifi_not_found"), true),
        ("awaiting_wifi", Some("code_rejected"), false),
        ("failed", Some("issue_failed"), true),
        ("awaiting_authorization", Some("issue_failed"), true),
        ("authorizing", Some("issue_failed"), false),
    ] {
        let mut value = raw.clone();
        value["state"] = Value::from(state);
        value.as_object_mut().unwrap().remove("host");
        value.as_object_mut().unwrap().remove("result");
        if let Some(code) = code {
            value["error"] = serde_json::json!({ "code": code, "message": "m" });
        }
        assert_eq!(schema.is_valid(&value), valid, "{state} {code:?}");
        if let Ok(session) = serde_json::from_value::<ProvisionSession>(value) {
            assert_eq!(session.validate().is_ok(), valid, "{state} {code:?}");
        } else {
            assert!(!valid);
        }
    }
}

#[test]
fn cancellation_snapshots_validate_without_success_or_failure_data() {
    let schema = validator();
    let raw: Value =
        serde_json::from_str(include_str!("../fixtures/host-provision.completed.json")).unwrap();
    for state in ["cancelling", "cancelled"] {
        let mut value = raw.clone();
        value["state"] = Value::from(state);
        value.as_object_mut().unwrap().remove("result");
        let parsed: ProvisionSession = serde_json::from_value(value.clone()).unwrap();
        parsed.validate().unwrap();
        assert!(schema.is_valid(&value));
        assert_eq!(parsed.state.is_terminal(), state == "cancelled");
    }
}

#[test]
fn completion_outcome_is_required_and_distinct_from_current_ownership() {
    let schema = validator();
    let raw: Value =
        serde_json::from_str(include_str!("../fixtures/host-provision.completed.json")).unwrap();
    for outcome in ["onboarded", "wifiUpdated"] {
        let mut snapshot = raw.clone();
        snapshot["host"]["onboardingRequired"] = Value::Bool(false);
        snapshot["result"]["outcome"] = Value::from(outcome);
        assert!(schema.is_valid(&snapshot));
        serde_json::from_value::<ProvisionSession>(snapshot.clone())
            .unwrap()
            .validate()
            .unwrap();
        if outcome == "wifiUpdated" {
            snapshot["result"]["hubId"] = Value::from("hub");
            assert!(!schema.is_valid(&snapshot));
            assert!(serde_json::from_value::<ProvisionSession>(snapshot)
                .unwrap()
                .validate()
                .is_err());
        }
    }
    let mut missing = raw;
    missing["result"].as_object_mut().unwrap().remove("outcome");
    assert!(!schema.is_valid(&missing));
    assert!(serde_json::from_value::<ProvisionSession>(missing).is_err());
}

#[test]
fn first_hub_receipts_bind_the_enrolled_space_and_are_not_wifi_updates() {
    let schema = validator();
    let mut sample: Value =
        serde_json::from_str(include_str!("../fixtures/host-provision.completed.json")).unwrap();
    sample["host"]["authorizationMode"] = Value::from("spaceSelf");
    sample["enrollment"] =
        serde_json::json!({"spaceId":"home","clientMode":"space","firstHub":true});
    sample["result"]["hubId"] = Value::from("hub");
    assert!(!schema.is_valid(&sample));
    sample["result"]["spaceId"] = Value::from("home");
    assert!(schema.is_valid(&sample));
    let mut session: ProvisionSession = serde_json::from_value(sample.clone()).unwrap();
    session.validate().unwrap();
    session.result.as_mut().unwrap().space_id = Some("another".into());
    assert!(session.validate().is_err());
    sample["result"]["outcome"] = Value::from("wifiUpdated");
    assert!(!schema.is_valid(&sample));
    for field in ["hostId", "env"] {
        let mut invalid = sample.clone();
        invalid["result"]["outcome"] = Value::from("onboarded");
        invalid["result"].as_object_mut().unwrap().remove(field);
        assert!(!schema.is_valid(&invalid));
        assert!(serde_json::from_value::<ProvisionSession>(invalid).is_err());
    }
}

#[test]
fn wired_result_requires_online_host_and_never_reports_a_wifi_update() {
    let schema = validator();
    let mut snapshot: Value =
        serde_json::from_str(include_str!("../fixtures/host-provision.completed.json")).unwrap();
    snapshot["result"]["wifiConfigured"] = Value::Bool(false);
    for (online, outcome, valid) in [
        (false, "onboarded", false),
        (true, "onboarded", true),
        (true, "wifiUpdated", false),
    ] {
        snapshot["host"]["networkOnline"] = Value::Bool(online);
        snapshot["result"]["outcome"] = Value::from(outcome);
        assert_eq!(schema.is_valid(&snapshot), valid);
        assert_eq!(
            serde_json::from_value::<ProvisionSession>(snapshot.clone())
                .unwrap()
                .validate()
                .is_ok(),
            valid
        );
    }
}
