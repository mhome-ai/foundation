use app_facade_api::hub::{HubState, LocalHubState, APP_TARGETS, LOCAL_TARGETS};
use app_facade_api::messaging::{
    ActorLinkChallengeResponse, ActorLinkCodeCreateRequest, ActorLinkDeleteRequest,
    ActorLinkListRequest, ActorLinkListResponse, BindCodeCreateRequest, BindingListRequest,
    BindingListResponse, ChallengeCodeResponse, IdentityCodeStatusRequest,
    IdentityCodeStatusResponse, MutationResponse, ProviderAccountListResponse,
    ProviderAccountRequest, ProviderAccountStatusResponse, ProviderAccountTestRequest,
    ProviderAccountTestResponse, ProviderAccountUpdateRequest, ProviderAccountUpdateResponse,
    ProviderListRequest, ProviderListResponse, ProviderPlacementRequest, RouteListRequest,
    RouteListResponse, RouteRequest, RouteUpdateRequest, RouteUpdateResponse, SetupCancelRequest,
    SetupOptionsResponse, SetupResponse, SetupStartRequest, SetupStatusRequest, SetupSubmitRequest,
    SharedAccountGrantListRequest, SharedAccountGrantListResponse, SharedAccountGrantRequest,
    UnbindRequest, MANAGEMENT_TARGETS,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::BTreeSet;

const VALID_FIXTURES: &[(&str, &str)] = &[
    (
        "unbind.request.json",
        include_str!("../fixtures/unbind.request.json"),
    ),
    (
        "unbind.response.json",
        include_str!("../fixtures/unbind.response.json"),
    ),
    (
        "setup-submit.request.json",
        include_str!("../fixtures/setup-submit.request.json"),
    ),
    (
        "setup-submit.response.json",
        include_str!("../fixtures/setup-submit.response.json"),
    ),
    (
        "setup-cancel.request.json",
        include_str!("../fixtures/setup-cancel.request.json"),
    ),
    (
        "setup-cancel.response.json",
        include_str!("../fixtures/setup-cancel.response.json"),
    ),
    (
        "identity-code-failed.response.json",
        include_str!("../fixtures/identity-code-failed.response.json"),
    ),
    (
        "shared-code-link-create.request.json",
        include_str!("../fixtures/shared-code-link-create.request.json"),
    ),
    (
        "shared-code-bind-create.request.json",
        include_str!("../fixtures/shared-code-bind-create.request.json"),
    ),
    (
        "provider-list.request.json",
        include_str!("../fixtures/provider-list.request.json"),
    ),
    (
        "provider-list.response.json",
        include_str!("../fixtures/provider-list.response.json"),
    ),
    (
        "provider-account-list.request.json",
        include_str!("../fixtures/provider-account-list.request.json"),
    ),
    (
        "provider-account-list.response.json",
        include_str!("../fixtures/provider-account-list.response.json"),
    ),
    (
        "provider-account-update.request.json",
        include_str!("../fixtures/provider-account-update.request.json"),
    ),
    (
        "provider-account-update.response.json",
        include_str!("../fixtures/provider-account-update.response.json"),
    ),
    (
        "provider-account-delete.request.json",
        include_str!("../fixtures/provider-account-delete.request.json"),
    ),
    (
        "provider-account-delete.response.json",
        include_str!("../fixtures/provider-account-delete.response.json"),
    ),
    (
        "provider-account-test.request.json",
        include_str!("../fixtures/provider-account-test.request.json"),
    ),
    (
        "provider-account-test.response.json",
        include_str!("../fixtures/provider-account-test.response.json"),
    ),
    (
        "provider-account-status.request.json",
        include_str!("../fixtures/provider-account-status.request.json"),
    ),
    (
        "provider-account-status.response.json",
        include_str!("../fixtures/provider-account-status.response.json"),
    ),
    (
        "shared-account-grant-create.request.json",
        include_str!("../fixtures/shared-account-grant-create.request.json"),
    ),
    (
        "shared-account-grant-create.response.json",
        include_str!("../fixtures/shared-account-grant-create.response.json"),
    ),
    (
        "shared-account-grant-delete.request.json",
        include_str!("../fixtures/shared-account-grant-delete.request.json"),
    ),
    (
        "shared-account-grant-delete.response.json",
        include_str!("../fixtures/shared-account-grant-delete.response.json"),
    ),
    (
        "shared-account-grant-list.request.json",
        include_str!("../fixtures/shared-account-grant-list.request.json"),
    ),
    (
        "shared-account-grant-list.response.json",
        include_str!("../fixtures/shared-account-grant-list.response.json"),
    ),
    (
        "route-list.request.json",
        include_str!("../fixtures/route-list.request.json"),
    ),
    (
        "route-list.response.json",
        include_str!("../fixtures/route-list.response.json"),
    ),
    (
        "route-update.request.json",
        include_str!("../fixtures/route-update.request.json"),
    ),
    (
        "route-update.response.json",
        include_str!("../fixtures/route-update.response.json"),
    ),
    (
        "route-delete.request.json",
        include_str!("../fixtures/route-delete.request.json"),
    ),
    (
        "route-delete.response.json",
        include_str!("../fixtures/route-delete.response.json"),
    ),
    (
        "setup-options.request.json",
        include_str!("../fixtures/setup-options.request.json"),
    ),
    (
        "setup-options.response.json",
        include_str!("../fixtures/setup-options.response.json"),
    ),
    (
        "setup-start.request.json",
        include_str!("../fixtures/setup-start.request.json"),
    ),
    (
        "setup-start.response.json",
        include_str!("../fixtures/setup-start.response.json"),
    ),
    (
        "setup-status.request.json",
        include_str!("../fixtures/setup-status.request.json"),
    ),
    (
        "setup-status.response.json",
        include_str!("../fixtures/setup-status.response.json"),
    ),
    (
        "binding-list.request.json",
        include_str!("../fixtures/binding-list.request.json"),
    ),
    (
        "binding-list.response.json",
        include_str!("../fixtures/binding-list.response.json"),
    ),
    (
        "bind-code-create.request.json",
        include_str!("../fixtures/bind-code-create.request.json"),
    ),
    (
        "bind-code-create.response.json",
        include_str!("../fixtures/bind-code-create.response.json"),
    ),
    (
        "actor-link-code-create.request.json",
        include_str!("../fixtures/actor-link-code-create.request.json"),
    ),
    (
        "actor-link-code-create.response.json",
        include_str!("../fixtures/actor-link-code-create.response.json"),
    ),
    (
        "identity-code-status.request.json",
        include_str!("../fixtures/identity-code-status.request.json"),
    ),
    (
        "identity-code-status.response.json",
        include_str!("../fixtures/identity-code-status.response.json"),
    ),
    (
        "actor-link-list.request.json",
        include_str!("../fixtures/actor-link-list.request.json"),
    ),
    (
        "actor-link-list.response.json",
        include_str!("../fixtures/actor-link-list.response.json"),
    ),
    (
        "actor-link-delete.request.json",
        include_str!("../fixtures/actor-link-delete.request.json"),
    ),
    (
        "actor-link-delete.response.json",
        include_str!("../fixtures/actor-link-delete.response.json"),
    ),
];

const INVALID_FIXTURES: &[(&str, &str)] = &[
    (
        "invalid/missing-required-extension.json",
        include_str!("../fixtures/invalid/missing-required-extension.json"),
    ),
    (
        "invalid/unknown-request-field.json",
        include_str!("../fixtures/invalid/unknown-request-field.json"),
    ),
    (
        "invalid/mismatched-direction.json",
        include_str!("../fixtures/invalid/mismatched-direction.json"),
    ),
];

fn body<T: DeserializeOwned>(name: &str) -> T {
    let raw = VALID_FIXTURES
        .iter()
        .find_map(|(candidate, raw)| (*candidate == name).then_some(*raw))
        .unwrap_or_else(|| panic!("missing fixture: {name}"));
    let frame: Value = serde_json::from_str(raw).unwrap();
    serde_json::from_value(frame["body"].clone()).unwrap()
}

#[test]
fn hub_manifests_and_fixtures_match_the_shared_contract() {
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/hub-targets.v1.json")).unwrap();
    let strings = |field: &str| {
        manifest[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(strings("appTargets"), APP_TARGETS);
    assert_eq!(strings("localTargets"), LOCAL_TARGETS);
    assert_eq!(strings("appInvocationModes"), ["direct"]);
    assert_eq!(manifest["localPayload"], "domainInput");
    assert_eq!(manifest["localForwardable"], false);

    let configured: HubState =
        serde_json::from_str(include_str!("../fixtures/hub-state.configured.json")).unwrap();
    configured.validate(None).unwrap();
    let revoked: HubState =
        serde_json::from_str(include_str!("../fixtures/hub-state.revoked.json")).unwrap();
    revoked.validate(Some("hub-old")).unwrap();
    let local: LocalHubState =
        serde_json::from_str(include_str!("../fixtures/local-hub-state.configured.json")).unwrap();
    local.validate(None).unwrap();

    let schema: Value =
        serde_json::from_str(include_str!("../schema/hub-state.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for fixture in [
        include_str!("../fixtures/hub-state.configured.json"),
        include_str!("../fixtures/hub-state.revoked.json"),
    ] {
        let value: Value = serde_json::from_str(fixture).unwrap();
        assert!(validator.is_valid(&value));
    }

    let local_schema: Value =
        serde_json::from_str(include_str!("../schema/local-hub-state.v1.schema.json")).unwrap();
    let local_validator = jsonschema::options()
        .with_resource(
            "https://schemas.mhome.ai/app-facade/hub-state.v1.schema.json",
            jsonschema::Resource::from_contents(schema).unwrap(),
        )
        .build(&local_schema)
        .unwrap();
    let local_value: Value =
        serde_json::from_str(include_str!("../fixtures/local-hub-state.configured.json")).unwrap();
    assert!(local_validator.is_valid(&local_value));

    // The native client preserves the published source Hub until the authority switches it.
    let mut cloud: Value =
        serde_json::from_str(include_str!("../fixtures/hub-state.configured.json")).unwrap();
    let mut local = local_value;
    for phase in ["REPLACING_HUB", "READY_TO_SWITCH"] {
        let operation = serde_json::json!({
            "kind": "REPLACE", "state": "RUNNING", "phase": phase,
            "hubId": "hub-1", "startedAt": 1700000000000_i64
        });
        cloud["operation"] = operation.clone();
        local["operation"] = operation;
        assert!(validator.is_valid(&cloud));
        assert!(local_validator.is_valid(&local));
        let remote = serde_json::from_value::<HubState>(cloud.clone()).unwrap();
        let native = serde_json::from_value::<LocalHubState>(local.clone()).unwrap();
        remote.validate(None).unwrap();
        native.validate(None).unwrap();
        assert_eq!(remote.operation, native.operation);
        assert_eq!(
            serde_json::to_value(&native.operation).unwrap(),
            cloud["operation"]
        );
    }
    for (field, value) in [
        ("kind", "REMOVE"),
        ("kind", "SETUP"),
        ("phase", "FINALIZING"),
        ("removalStrategy", "NORMAL_BACKUP"),
        ("hubId", ""),
    ] {
        let mut invalid = cloud.clone();
        invalid["operation"][field] = value.into();
        assert!(!validator.is_valid(&invalid));
        assert!(serde_json::from_value::<HubState>(invalid)
            .unwrap()
            .validate(None)
            .is_err());
        let mut invalid = local.clone();
        invalid["operation"][field] = value.into();
        assert!(!local_validator.is_valid(&invalid));
        assert!(serde_json::from_value::<LocalHubState>(invalid)
            .unwrap()
            .validate(None)
            .is_err());
    }
    for field in ["kind", "phase"] {
        let mut invalid = cloud.clone();
        invalid["operation"][field] = "UNKNOWN".into();
        assert!(!validator.is_valid(&invalid));
        assert!(serde_json::from_value::<HubState>(invalid).is_err());
    }
}

#[test]
fn every_management_target_has_typed_request_and_response_fixtures() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/messaging-frame.v3.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for (name, raw) in VALID_FIXTURES {
        let frame: Value = serde_json::from_str(raw).unwrap();
        let errors = validator
            .iter_errors(&frame)
            .map(|error| error.to_string())
            .collect::<Vec<_>>();
        assert!(errors.is_empty(), "fixture {name} failed: {errors:?}");
    }

    for target in MANAGEMENT_TARGETS {
        assert!(
            VALID_FIXTURES.iter().any(|(_, raw)| {
                let frame: Value = serde_json::from_str(raw).unwrap();
                frame["target"] == *target && frame["direction"] == "request"
            }),
            "missing request fixture for {target}"
        );
        assert!(
            VALID_FIXTURES.iter().any(|(_, raw)| {
                let frame: Value = serde_json::from_str(raw).unwrap();
                frame["target"] == *target && frame["direction"] == "response"
            }),
            "missing response fixture for {target}"
        );
    }

    body::<ProviderListRequest>("provider-list.request.json");
    body::<ProviderListResponse>("provider-list.response.json");
    body::<ProviderPlacementRequest>("provider-account-list.request.json");
    body::<ProviderAccountListResponse>("provider-account-list.response.json");
    body::<ProviderAccountUpdateRequest>("provider-account-update.request.json");
    body::<ProviderAccountUpdateResponse>("provider-account-update.response.json");
    body::<ProviderAccountRequest>("provider-account-delete.request.json");
    body::<MutationResponse>("provider-account-delete.response.json");
    body::<ProviderAccountTestRequest>("provider-account-test.request.json");
    body::<ProviderAccountTestResponse>("provider-account-test.response.json");
    body::<ProviderPlacementRequest>("provider-account-status.request.json");
    body::<ProviderAccountStatusResponse>("provider-account-status.response.json");
    body::<SharedAccountGrantRequest>("shared-account-grant-create.request.json");
    body::<MutationResponse>("shared-account-grant-create.response.json");
    body::<SharedAccountGrantRequest>("shared-account-grant-delete.request.json");
    body::<MutationResponse>("shared-account-grant-delete.response.json");
    body::<SharedAccountGrantListRequest>("shared-account-grant-list.request.json");
    body::<SharedAccountGrantListResponse>("shared-account-grant-list.response.json");
    body::<RouteListRequest>("route-list.request.json");
    body::<RouteListResponse>("route-list.response.json");
    body::<RouteUpdateRequest>("route-update.request.json");
    body::<RouteUpdateResponse>("route-update.response.json");
    body::<RouteRequest>("route-delete.request.json");
    body::<MutationResponse>("route-delete.response.json");
    body::<ProviderPlacementRequest>("setup-options.request.json");
    body::<SetupOptionsResponse>("setup-options.response.json");
    body::<SetupStartRequest>("setup-start.request.json");
    body::<SetupResponse>("setup-start.response.json");
    body::<SetupStatusRequest>("setup-status.request.json");
    body::<SetupSubmitRequest>("setup-submit.request.json");
    body::<SetupCancelRequest>("setup-cancel.request.json");
    body::<SetupResponse>("setup-status.response.json");
    body::<UnbindRequest>("unbind.request.json");
    body::<MutationResponse>("unbind.response.json");
    body::<BindingListRequest>("binding-list.request.json");
    body::<BindingListResponse>("binding-list.response.json");
    body::<BindCodeCreateRequest>("bind-code-create.request.json");
    body::<ChallengeCodeResponse>("bind-code-create.response.json");
    body::<ActorLinkCodeCreateRequest>("actor-link-code-create.request.json");
    body::<ActorLinkChallengeResponse>("actor-link-code-create.response.json");
    body::<IdentityCodeStatusRequest>("identity-code-status.request.json");
    body::<IdentityCodeStatusResponse>("identity-code-status.response.json");
    body::<IdentityCodeStatusResponse>("identity-code-failed.response.json");
    body::<ActorLinkListRequest>("actor-link-list.request.json");
    body::<ActorLinkListResponse>("actor-link-list.response.json");
    body::<ActorLinkDeleteRequest>("actor-link-delete.request.json");
    body::<MutationResponse>("actor-link-delete.response.json");
}

#[test]
fn personal_selection_and_delivery_settings_are_distinct_operations() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/messaging-frame.v3.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let mut frame: Value =
        serde_json::from_str(include_str!("../fixtures/route-update.request.json")).unwrap();
    for placement in ["cloud", "local"] {
        frame["body"]["placement"] = Value::from(placement);
        assert!(validator.is_valid(&frame));
        assert!(serde_json::from_value::<RouteUpdateRequest>(frame["body"].clone()).is_ok());
        for forbidden in [
            serde_json::json!({"projections":{"dialog":{"enabled":false}}}),
            serde_json::json!({"audience":"shared"}),
            serde_json::json!({"enabled":true}),
            serde_json::json!({"clientId":"mc:forged"}),
        ] {
            let mut bad = frame.clone();
            bad["body"]
                .as_object_mut()
                .unwrap()
                .extend(forbidden.as_object().unwrap().clone());
            assert!(!validator.is_valid(&bad));
            assert!(serde_json::from_value::<RouteUpdateRequest>(bad["body"].clone()).is_err());
        }
        frame["body"].as_object_mut().unwrap().remove("spaceId");
        assert!(!validator.is_valid(&frame));
        assert!(serde_json::from_value::<RouteUpdateRequest>(frame["body"].clone()).is_err());
        frame["body"]["spaceId"] = Value::from("office");
    }
}

#[test]
fn route_identity_is_required_even_without_a_personal_selection() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/messaging-frame.v3.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let mut frame: Value =
        serde_json::from_str(include_str!("../fixtures/route-list.response.json")).unwrap();
    frame["body"]["routes"][0]
        .as_object_mut()
        .unwrap()
        .remove("spaceId");
    assert!(validator.is_valid(&frame));
    let list: RouteListResponse = serde_json::from_value(frame["body"].clone()).unwrap();
    assert_eq!(serde_json::to_value(list).unwrap(), frame["body"]);
    for index in 0..2 {
        let mut bad = frame.clone();
        bad["body"]["routes"][index]
            .as_object_mut()
            .unwrap()
            .remove("clientId");
        assert!(!validator.is_valid(&bad));
        assert!(serde_json::from_value::<RouteListResponse>(bad["body"].clone()).is_err());
        bad["body"]["routes"][index]["clientId"] = Value::from("mc:invalid");
        assert!(!validator.is_valid(&bad));
        assert!(serde_json::from_value::<RouteListResponse>(bad["body"].clone()).is_err());
    }
    for index in 0..2 {
        frame["body"]["routes"][index]["enabled"] = Value::Bool(true);
        assert!(!validator.is_valid(&frame));
        assert!(serde_json::from_value::<RouteListResponse>(frame["body"].clone()).is_err());
        frame["body"]["routes"][index]
            .as_object_mut()
            .unwrap()
            .remove("enabled");
    }
}

#[test]
fn invalid_frames_are_rejected() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/messaging-frame.v3.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for (name, raw) in INVALID_FIXTURES {
        let frame: Value = serde_json::from_str(raw).unwrap();
        assert!(
            !validator.is_valid(&frame),
            "fixture {name} unexpectedly passed"
        );
    }

    let missing: Value = serde_json::from_str(INVALID_FIXTURES[0].1).unwrap();
    assert!(
        serde_json::from_value::<ProviderAccountTestRequest>(missing["body"].clone()).is_err(),
        "Rust DTO unexpectedly accepted a missing required extension object"
    );
}

#[test]
fn facade_and_record_sources_share_the_current_origin_kinds() {
    let call_schema: Value =
        serde_json::from_str(include_str!("../schema/facade-call.v1.schema.json")).unwrap();
    let record_schema: Value =
        serde_json::from_str(include_str!("../schema/household-recording.v1.schema.json")).unwrap();
    let calls = jsonschema::validator_for(&call_schema).unwrap();
    let records = jsonschema::validator_for(&record_schema).unwrap();
    for kind in ["ui", "agent", "messaging", "cli", "mcp", "skill"] {
        let accepted = kind != "skill";
        let source = serde_json::json!({"kind": kind});
        let call = serde_json::json!({"control":{"mode":"direct"},"input":{},"source":source});
        let record = serde_json::json!({
            "id":"operation", "occurredAtMs":100,"finishedAtMs":105,
            "actor":{"kind":"user","userId":"user"},"source":source,
            "data":{"event":"widget.value.set","status":"success"}
        });
        assert_eq!(calls.is_valid(&call), accepted, "call source {kind}");
        assert_eq!(records.is_valid(&record), accepted, "record source {kind}");
        assert_eq!(
            serde_json::from_value::<app_facade_api::FacadeCall>(call).is_ok(),
            accepted,
            "Rust source {kind}"
        );
    }
}

#[test]
fn facade_call_credentials_are_mode_specific() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/facade-call.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();

    for call in [
        serde_json::json!({"control": {"mode": "direct"}, "input": {}}),
        serde_json::json!({"control": {"mode": "prepare"}, "input": {}}),
        serde_json::json!({
            "control": {
                "mode": "commit",
                "preparedActionId": "action-1",
                "approvalToken": "token-1"
            },
            "input": {}
        }),
        serde_json::json!({
            "control": {"mode": "reject", "preparedActionId": "action-1"},
            "input": {}
        }),
    ] {
        assert!(validator.is_valid(&call), "valid call was rejected: {call}");
    }

    for call in [
        serde_json::json!({
            "control": {"mode": "direct", "preparedActionId": "action-1"},
            "input": {}
        }),
        serde_json::json!({
            "control": {"mode": "prepare", "approvalToken": "token-1"},
            "input": {}
        }),
        serde_json::json!({
            "control": {"mode": "commit", "preparedActionId": "action-1"},
            "input": {}
        }),
        serde_json::json!({
            "control": {
                "mode": "reject",
                "preparedActionId": "action-1",
                "approvalToken": "token-1"
            },
            "input": {}
        }),
        serde_json::json!({
            "control": {"mode": "reject", "preparedActionId": "  "},
            "input": {}
        }),
    ] {
        assert!(
            !validator.is_valid(&call),
            "invalid call unexpectedly passed: {call}"
        );
    }
}

#[test]
fn target_manifest_matches_rust_inventory() {
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/targets.v1.json")).unwrap();
    assert_eq!(manifest["contractVersion"], env!("CARGO_PKG_VERSION"));
    for field in ["requestTargets", "responseTargets"] {
        let targets = manifest[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(targets, MANAGEMENT_TARGETS, "manifest field {field}");
    }
    let event_targets = manifest["eventTargets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(event_targets, app_facade_api::messaging::EVENT_TARGETS);

    for target in MANAGEMENT_TARGETS {
        assert_eq!(
            app_facade_api::messaging::required_management_operation(target).is_some(),
            ![
                app_facade_api::messaging::PROVIDER_LIST_TARGET,
                app_facade_api::messaging::BINDING_LIST_TARGET,
                app_facade_api::messaging::BIND_CODE_CREATE_TARGET,
                app_facade_api::messaging::ACTOR_LINK_LIST_TARGET,
                app_facade_api::messaging::ACTOR_LINK_CODE_CREATE_TARGET,
                app_facade_api::messaging::ACTOR_LINK_DELETE_TARGET,
                app_facade_api::messaging::IDENTITY_CODE_STATUS_TARGET,
                app_facade_api::messaging::UNBIND_TARGET
            ]
            .contains(target),
            "management capability mapping for {target}"
        );
    }
}

#[test]
fn routing_manifest_matches_rust_policy() {
    use app_facade_api::routing::{
        route_policy_for_target, ExecutionSelector, CLOUD_TARGETS, HUB_TARGETS,
    };

    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/routing.v1.json")).unwrap();
    let schema: Value =
        serde_json::from_str(include_str!("../schema/routing.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(
        validator.is_valid(&manifest),
        "routing manifest does not conform to its public schema"
    );
    let rules = &manifest["rules"];
    let strings = |field: &str| {
        rules[field]
            .as_array()
            .unwrap_or_else(|| panic!("routing rules.{field} must be an array"))
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect::<BTreeSet<_>>()
    };

    assert_eq!(manifest["contractVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest["targetPrefix"], "/app/");
    assert_eq!(manifest["default"]["execution"], "spaceMode");
    assert_eq!(manifest["matching"], "exactBeforePrefix");
    assert_eq!(manifest["placementJsonPointer"], "/input/placement");
    assert_eq!(
        manifest["unspacedCloudTargets"],
        serde_json::json!(["/app/host/metrics", "/app/host/permissions/get"])
    );

    let expected_rule_groups = [
        "cloudPrefixes",
        "cloudTargets",
        "connectionTargets",
        "spaceModeTargets",
        "hubPrefixes",
        "requestPlacementPrefixes",
        "hubTargets",
    ]
    .into_iter()
    .collect::<BTreeSet<_>>();
    assert_eq!(
        rules
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        expected_rule_groups
    );

    let exact_groups = [
        "cloudTargets",
        "spaceModeTargets",
        "hubTargets",
        "connectionTargets",
    ];
    let mut exact_owners = std::collections::BTreeMap::new();
    for field in exact_groups {
        for target in strings(field) {
            assert!(
                exact_owners.insert(target.clone(), field).is_none(),
                "exact route {target} belongs to more than one rule group"
            );
        }
    }

    let prefix_groups = ["cloudPrefixes", "hubPrefixes", "requestPlacementPrefixes"];
    let prefixes = prefix_groups
        .into_iter()
        .flat_map(|field| {
            strings(field)
                .into_iter()
                .map(move |prefix| (field, prefix))
        })
        .collect::<Vec<_>>();
    for (index, (left_field, left)) in prefixes.iter().enumerate() {
        for (right_field, right) in prefixes.iter().skip(index + 1) {
            assert!(
                !left.starts_with(right.as_str()) && !right.starts_with(left.as_str()),
                "routing prefixes {left} ({left_field}) and {right} ({right_field}) overlap"
            );
        }
    }
    assert_eq!(
        strings("cloudTargets"),
        CLOUD_TARGETS
            .iter()
            .map(|target| (*target).to_owned())
            .collect()
    );
    assert_eq!(
        strings("hubTargets"),
        HUB_TARGETS
            .iter()
            .map(|target| (*target).to_owned())
            .collect()
    );

    for target in strings("cloudTargets") {
        let policy = route_policy_for_target(&target).unwrap();
        assert_eq!(policy.execution, ExecutionSelector::Cloud, "{target}");
    }
    for target in strings("connectionTargets") {
        assert_eq!(
            route_policy_for_target(&target).unwrap().execution,
            ExecutionSelector::Connection
        );
    }
    for target in strings("spaceModeTargets") {
        let policy = route_policy_for_target(&target).unwrap();
        assert_eq!(policy.execution, ExecutionSelector::SpaceMode, "{target}");
    }
    for target in strings("hubTargets") {
        let policy = route_policy_for_target(&target).unwrap();
        assert_eq!(policy.execution, ExecutionSelector::Hub, "{target}");
    }
    for prefix in strings("cloudPrefixes") {
        let policy = route_policy_for_target(&format!("{prefix}conformance-probe")).unwrap();
        assert_eq!(policy.execution, ExecutionSelector::Cloud, "{prefix}");
    }
    for prefix in strings("hubPrefixes") {
        let policy = route_policy_for_target(&format!("{prefix}conformance-probe")).unwrap();
        assert_eq!(policy.execution, ExecutionSelector::Hub, "{prefix}");
    }
    for prefix in strings("requestPlacementPrefixes") {
        let policy = route_policy_for_target(&format!("{prefix}conformance-probe")).unwrap();
        assert_eq!(
            policy.execution,
            ExecutionSelector::RequestPlacement,
            "{prefix}"
        );
    }
}

#[test]
fn topology_snapshot_matches_public_schema() {
    use app_facade_api::topology::{
        TopologyDurability, TopologyEdge, TopologyEntity, TopologyObservation,
        TopologyObservationState, TopologyRelation, TopologyRelationBasis, TopologyRouteKind,
        TopologyRuntime, TopologyRuntimeState, TopologySnapshot, CONTRACT,
    };

    let snapshot = TopologySnapshot {
        contract: CONTRACT.to_string(),
        space_id: "space-1".to_string(),
        generation: "generation-1".to_string(),
        revision: 1,
        observed_at_ms: 1,
        entities: vec![
            TopologyEntity::Host {
                id: "host:machine".to_string(),
                host_id: "machine".to_string(),
                display_name: "Machine".to_string(),
            },
            TopologyEntity::Hub {
                id: "hub:h".to_string(),
                hub_id: "h".to_string(),
                host_id: "machine".to_string(),
                display_name: "Hub".to_string(),
            },
            TopologyEntity::Node {
                id: "node:camera".to_string(),
                node_id: "camera".to_string(),
                node_type: "camera".to_string(),
                host_id: "machine".to_string(),
                display_name: "Front Door Camera".to_string(),
                binding_state: "active".to_string(),
                runtime: TopologyRuntime {
                    state: TopologyRuntimeState::Healthy,
                    reason: None,
                    updated_at_ms: Some(1),
                },
            },
            TopologyEntity::Client {
                id: "client:a:desktop".to_string(),
                app_client_id: "a:desktop".to_string(),
                cur_client_id: Some("L:socket".to_string()),
                source: "desktop".to_string(),
                device_type: "desktop".to_string(),
                display_name: "Living Room Mac".to_string(),
                is_current: true,
                route_kind: Some(TopologyRouteKind::CloudBridgeShadow),
                has_local_credential: true,
            },
            TopologyEntity::Cloud {
                id: "cloud:primary".to_string(),
                display_name: "Cloud".to_string(),
            },
        ],
        edges: vec![
            TopologyEdge {
                id: "hub:h->cloud:primary".to_string(),
                source: "hub:h".to_string(),
                target: "cloud:primary".to_string(),
                relation: TopologyRelation::HubCloud,
                basis: TopologyRelationBasis::HubCommission,
                durability: TopologyDurability::Durable,
                observation: TopologyObservation {
                    state: TopologyObservationState::Disconnected,
                    observed_at_ms: 1,
                    reason: Some("offline".to_string()),
                },
            },
            TopologyEdge {
                id: "node:camera->hub:h".to_string(),
                source: "node:camera".to_string(),
                target: "hub:h".to_string(),
                relation: TopologyRelation::NodeHub,
                basis: TopologyRelationBasis::NodeBinding,
                durability: TopologyDurability::Durable,
                observation: TopologyObservation {
                    state: TopologyObservationState::Connected,
                    observed_at_ms: 1,
                    reason: None,
                },
            },
            TopologyEdge {
                id: "client:a:desktop->hub:h".to_string(),
                source: "client:a:desktop".to_string(),
                target: "hub:h".to_string(),
                relation: TopologyRelation::ClientHub,
                basis: TopologyRelationBasis::LocalCredential,
                durability: TopologyDurability::Durable,
                observation: TopologyObservation {
                    state: TopologyObservationState::Disconnected,
                    observed_at_ms: 1,
                    reason: Some("no local route".to_string()),
                },
            },
            TopologyEdge {
                id: "client:a:desktop->cloud:primary".to_string(),
                source: "client:a:desktop".to_string(),
                target: "cloud:primary".to_string(),
                relation: TopologyRelation::ClientCloud,
                basis: TopologyRelationBasis::LiveRoute,
                durability: TopologyDurability::Ephemeral,
                observation: TopologyObservation {
                    state: TopologyObservationState::Connected,
                    observed_at_ms: 1,
                    reason: None,
                },
            },
        ],
    };
    let schema: Value =
        serde_json::from_str(include_str!("../schema/topology.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(validator.is_valid(&serde_json::to_value(snapshot).unwrap()));
}

#[test]
fn artifact_is_registered_as_a_scope_mode_app_facade_domain() {
    use app_facade_api::artifact::{
        EXTERNAL_RESOLVE_TARGET, REQUEST_TARGETS, RESOLVE_TARGET, SESSION_CLOSE_TARGET,
        SESSION_RENEW_TARGET, SESSION_SIGNAL_TARGET,
    };
    use app_facade_api::routing::{route_policy_for_target, ExecutionSelector};

    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let domain = &manifest["domains"]["artifact"];
    assert_eq!(domain["contract"], "mhome.artifact.v1");
    assert_eq!(
        domain["requestTargets"],
        serde_json::to_value(REQUEST_TARGETS).unwrap()
    );
    assert_eq!(RESOLVE_TARGET, "/app/artifact/resolve");
    let policy = route_policy_for_target(RESOLVE_TARGET).unwrap();
    assert_eq!(policy.execution, ExecutionSelector::SpaceMode);
    assert_eq!(
        route_policy_for_target(EXTERNAL_RESOLVE_TARGET)
            .unwrap()
            .execution,
        ExecutionSelector::Cloud
    );
    for session_target in [
        SESSION_RENEW_TARGET,
        SESSION_CLOSE_TARGET,
        SESSION_SIGNAL_TARGET,
    ] {
        assert_eq!(
            route_policy_for_target(session_target).unwrap().execution,
            ExecutionSelector::Hub,
            "{session_target}"
        );
    }
}

#[test]
fn plugin_catalog_is_dynamic_and_reports_platform_availability() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/plugin-catalog.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let mut catalog = serde_json::json!({"version":"1", "plugins":[{
        "id":"provider-example", "nodeType":"provider-example", "serviceId":"provider-example",
        "componentId":"node-provider-example", "kind":"extension", "bindingCardinality":"multiple",
        "displayName":"Example", "description":"A provider-defined Plugin",
        "platforms":["linux-arm64"], "versions":{"linux-arm64":"3.2.1"}
    }], "platformErrors":{"darwin-arm64":"temporarily unavailable"}});
    assert!(validator.is_valid(&catalog));
    catalog["plugins"][0]
        .as_object_mut()
        .unwrap()
        .remove("kind");
    assert!(!validator.is_valid(&catalog));
    assert!(
        validator.is_valid(&serde_json::json!({"version":"1", "plugins":[], "platformErrors":{}}))
    );
}

#[test]
fn messaging_identity_codes_reject_the_retired_target_and_confirmation_contract() {
    use app_facade_api::messaging::IdentityCodeStatusResponse;
    use serde_json::json;
    assert!(serde_json::from_value::<ActorLinkCodeCreateRequest>(json!({
        "provider":"telegram", "placement":"cloud", "target":{"audience":"personal"}
    }))
    .is_err());
    assert!(serde_json::from_value::<ActorLinkCodeCreateRequest>(json!({
        "provider":"telegram", "placement":"cloud", "accountId":"bot"
    }))
    .is_err());
    assert!(serde_json::from_value::<BindCodeCreateRequest>(json!({
        "provider":"telegram", "placement":"cloud", "spaceId":"space", "surfaceId":"group"
    }))
    .is_err());
    assert!(serde_json::from_value::<IdentityCodeStatusResponse>(json!({"claim":{}})).is_err());
    assert!(!MANAGEMENT_TARGETS.contains(&"/app/messaging/actor/link-claim/confirm"));
    assert!(!MANAGEMENT_TARGETS.contains(&"/app/messaging/actor/link-claim/status"));
}

#[test]
fn user_profile_is_a_cloud_account_domain() {
    use app_facade_api::routing::{route_policy_for_target, ExecutionSelector};
    use app_facade_api::user::{
        CommitAvatarRequest, PrepareAvatarRequest, ProfileUpdateRequest, UserProfile,
        REQUEST_TARGETS,
    };

    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let domain = &manifest["domains"]["user"];
    assert_eq!(domain["contract"], "mhome.user.profile.v1");
    assert_eq!(domain["owner"], "cloudAccount");
    assert_eq!(
        domain["requestTargets"],
        serde_json::to_value(REQUEST_TARGETS).unwrap()
    );
    for target in REQUEST_TARGETS {
        let policy = route_policy_for_target(target).unwrap();
        assert_eq!(policy.execution, ExecutionSelector::Cloud, "{target}");
    }

    let schema: Value =
        serde_json::from_str(include_str!("../schema/user-profile.v1.schema.json")).unwrap();
    let valid = |definition: &str, value: Value| {
        jsonschema::validator_for(&schema["$defs"][definition])
            .unwrap()
            .is_valid(&value)
    };
    let profile = UserProfile {
        name: "Ada".to_string(),
        email: "ada@example.com".to_string(),
        avatar_url: None,
        avatar_expires_at_ms: None,
    };
    assert!(jsonschema::validator_for(&schema)
        .unwrap()
        .is_valid(&serde_json::to_value(&profile).unwrap()));
    assert!(valid("profile", serde_json::to_value(&profile).unwrap()));
    assert!(valid(
        "profile",
        serde_json::json!({
            "name": "Ada",
            "email": "ada@example.com",
            "avatarUrl": null,
            "avatarExpiresAtMs": null
        })
    ));
    assert!(valid(
        "profileUpdateRequest",
        serde_json::to_value(ProfileUpdateRequest {
            name: "Ada".to_string()
        })
        .unwrap()
    ));
    assert!(valid(
        "prepareAvatarRequest",
        serde_json::to_value(PrepareAvatarRequest {
            content_type: "image/png".to_string()
        })
        .unwrap()
    ));
    assert!(valid(
        "commitAvatarRequest",
        serde_json::to_value(CommitAvatarRequest {
            object_key: "users/account/avatar/object".to_string()
        })
        .unwrap()
    ));
    assert!(valid("profileGetRequest", serde_json::json!({})));
    assert!(valid("clearAvatarRequest", serde_json::json!({})));
    assert!(!valid(
        "prepareAvatarRequest",
        serde_json::json!({"contentType": "image/gif"})
    ));
    assert!(!valid(
        "profileUpdateRequest",
        serde_json::json!({"name": "Ada", "email": "extra"})
    ));
    assert!(serde_json::from_value::<ProfileUpdateRequest>(
        serde_json::json!({"name": "Ada", "email": "extra"})
    )
    .is_err());
}

#[test]
fn switching_active_has_no_delivery_registration_receipt() {
    let frame: Value =
        serde_json::from_str(include_str!("../fixtures/route-update.response.json")).unwrap();
    let mut body = frame["body"].clone();
    for detail in [
        app_facade_api::ResponseDetail::Full,
        app_facade_api::ResponseDetail::Essential,
    ] {
        let result = serde_json::to_value(
            app_facade_api::response::present("/app/messaging/route/update", body.clone(), detail)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(result["status"], "success");
        let route_data = match result["data"].as_str() {
            Some(yaml) => serde_yaml::from_str::<Value>(yaml).unwrap(),
            None => result["data"].clone(),
        };
        assert_eq!(route_data["route"]["spaceId"], "scope-1");
        assert_eq!(route_data["route"]["clientId"], body["route"]["clientId"]);
    }
    body["applicationProblem"] = serde_json::json!({"code":"OBSOLETE","message":"old"});
    assert!(serde_json::from_value::<RouteUpdateResponse>(body).is_err());
}
