use app_facade_api::{authorization, delegation::DelegatedCall};
use core_api::{
    client_identity::ClientPrincipal,
    space_access::{SpaceAccessFacts, SpaceMemberRole},
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    principal: ClientPrincipal,
    member_role: Option<SpaceMemberRole>,
    tenant_id: String,
    space_id: String,
    target: String,
    allowed: bool,
}

#[test]
fn shared_decision_matrix() {
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("../fixtures/authorization/decisions.json")).unwrap();
    for case in cases {
        let facts = SpaceAccessFacts {
            principal: &case.principal,
            tenant_id: &case.tenant_id,
            space_id: &case.space_id,
            member_role: case.member_role,
        };
        assert_eq!(
            authorization::required(&case.target).is_some_and(|policy| policy.allows(&facts)),
            case.allowed,
            "{}",
            case.name
        );
    }
}

#[test]
fn manifest_and_delegation_are_strict() {
    assert_eq!(
        authorization::manifest().contract_version,
        env!("CARGO_PKG_VERSION")
    );
    assert!(!authorization::allows_service("/app/hub/restart"));
    assert_eq!(
        authorization::required("/app/behavior/history/list"),
        Some(authorization::OperationPolicy::SpaceRead)
    );
    assert!(authorization::allows_service("/app/artifact/internal/read"));
    assert!(authorization::required("/app/plugin/unknown").is_none());
    assert!(serde_json::from_value::<DelegatedCall>(
        serde_json::json!({"control":{"mode":"direct"},"input":{}})
    )
    .is_err());
    assert!(serde_json::from_value::<DelegatedCall>(serde_json::json!({"authority":{"kind":"caller"},"call":{"control":{"mode":"direct"},"input":{}}})).is_err());
}

#[test]
fn current_conversation_and_talk_routes_are_all_declared() {
    for target in conversation_api::talk::REQUEST_TARGETS {
        assert!(
            authorization::required(target).is_some(),
            "Missing Talk policy: {target}"
        );
    }
    for target in [
        "/app/artifact/upload/start",
        "/app/artifact/upload/complete",
        "/app/artifact/upload/cancel",
    ] {
        assert_eq!(
            authorization::required(target),
            Some(authorization::OperationPolicy::SpaceWrite)
        );
    }
    for target in [
        "/app/hub/content/get",
        "/app/hub/content/connect",
        "/app/artifact/read/cancel",
        "/app/artifact/read/prepare",
        "/app/artifact/session/renew",
        "/app/artifact/session/close",
    ] {
        assert_eq!(
            authorization::required(target),
            Some(authorization::OperationPolicy::SpaceRead),
            "Artifact session policy: {target}"
        );
        assert!(
            !authorization::allows_service(target),
            "Artifact session routes must never be service operations: {target}"
        );
    }
    for target in [
        "/app/system/hosts/claim",
        "/app/widget/state/get",
        "/app/widget/brief/list",
        "/app/device/brief/list",
        "/app/entity/brief/list",
        "/integration/fix",
        "/scope/list",
        "/scope/get",
        "/scope/agent/get",
        "/scope/location/list",
        "/scope/preference/get",
    ] {
        assert!(
            authorization::required(target).is_none(),
            "Retired policy: {target}"
        );
    }
}

#[test]
fn delegated_wire_schema_and_rust_agree_on_authority() {
    use serde_json::{json, Value};
    let schema: Value =
        serde_json::from_str(include_str!("../schema/delegated-call.v1.schema.json")).unwrap();
    let call_schema: Value =
        serde_json::from_str(include_str!("../schema/facade-call.v1.schema.json")).unwrap();
    let validator = jsonschema::options()
        .with_resource(
            "https://schemas.mhome.ai/app-facade/facade-call.v1.schema.json",
            jsonschema::Resource::from_contents(call_schema).unwrap(),
        )
        .build(&schema)
        .unwrap();
    let call = json!({"control":{"mode":"direct"},"input":{}});
    for authority in [
        json!({"kind":"service"}),
        json!({"kind":"caller","principal":{"kind":"user","userId":"u"}}),
        json!({"kind":"caller","principal":{"kind":"space","tenantId":"t","spaceId":"s"}}),
    ] {
        let wire = json!({"authority":authority,"call":call});
        let typed: DelegatedCall = serde_json::from_value(wire.clone()).unwrap();
        assert!(validator.is_valid(&wire));
        assert_eq!(serde_json::to_value(typed).unwrap(), wire);
    }
    for wire in [
        call.clone(),
        json!({"authority":{"kind":"caller"},"call":call}),
        json!({"authority":{"kind":"service","principal":{"kind":"user","userId":"owner"}},"call":call}),
        json!({"authority":{"kind":"service"},"call":call,"invocation":{}}),
    ] {
        assert!(!validator.is_valid(&wire));
        assert!(serde_json::from_value::<DelegatedCall>(wire).is_err());
    }
}

#[test]
fn quickword_has_one_read_and_one_direct_write() {
    use authorization::OperationPolicy;
    assert_eq!(
        authorization::required("/app/quickword/list"),
        Some(OperationPolicy::SpaceRead)
    );
    assert_eq!(
        authorization::required("/app/quickword/run"),
        Some(OperationPolicy::SpaceWrite)
    );
    assert_eq!(authorization::required("/app/quickword/brief/list"), None);
    for target in [
        "/quickword/standard/list",
        "/quickword/standard/listRelatedAutomations",
    ] {
        assert_eq!(authorization::required(target), None, "{target}");
    }
}

#[test]
fn dashboard_summary_lists_use_canonical_paths_without_aliases() {
    assert_eq!(authorization::required("/app/dashboard/list"), None);
    for resource in ["canvas", "card"] {
        assert_eq!(
            authorization::required(&format!("/app/dashboard/{resource}/list")),
            Some(authorization::OperationPolicy::SpaceRead)
        );
        assert_eq!(
            authorization::required(&format!("/app/dashboard/{resource}/brief/list")),
            None
        );
    }
}

#[test]
fn dashboard_layout_read_is_space_read() {
    assert_eq!(
        authorization::required("/app/dashboard/canvas/layout/get"),
        authorization::required("/app/dashboard/card/list")
    );
    assert!(authorization::required("/app/dashboard/canvas/layout/get").is_some());
}

#[test]
fn widget_presentation_uses_space_reads_and_retires_the_old_controllers() {
    for target in [
        "/app/presentation/widget/list",
        "/app/presentation/widget/names/get",
        "/app/presentation/widget/defaults/get",
    ] {
        assert_eq!(
            authorization::required(target),
            Some(authorization::OperationPolicy::SpaceRead)
        );
    }
    for target in [
        "/widget/list",
        "/widget/names",
        "/widget/default/get",
        "/widget/circadian/list",
    ] {
        assert!(authorization::required(target).is_none());
    }
}

#[test]
fn obsolete_widget_mutations_are_not_public_targets() {
    for target in ["/app/widget/upsert", "/ui/widgetCard/create"] {
        assert!(authorization::required(target).is_none());
    }
    for target in [
        "/app/widget/data/create",
        "/app/widget/button/create",
        "/app/widget/circadian/create",
        "/app/dashboard/card/add",
        "/app/dashboard/card/widget/create",
    ] {
        assert_eq!(
            authorization::required(target),
            Some(authorization::OperationPolicy::SpaceWrite)
        );
    }
}

#[test]
fn room_has_only_the_canonical_public_facades() {
    for target in [
        "/app/room/list",
        "/app/room/create",
        "/app/room/rename",
        "/app/room/delete",
        "/app/room/reorder",
        "/app/room/devices/move",
    ] {
        assert_eq!(
            app_facade_api::routing::route_policy_for_target(target)
                .unwrap()
                .execution,
            app_facade_api::routing::ExecutionSelector::SpaceMode,
            "{target}"
        );
    }
    for target in [
        "/room/list",
        "/room/get",
        "/room/save",
        "/room/delete",
        "/room/reorder",
        "/room/moveDevice",
        "/room/removeDevices",
    ] {
        assert!(
            authorization::required(target).is_none(),
            "Retired Room policy: {target}"
        );
    }
    assert_eq!(
        authorization::required("/app/room/list"),
        Some(authorization::OperationPolicy::SpaceRead)
    );
    for target in [
        "/app/room/create",
        "/app/room/rename",
        "/app/room/delete",
        "/app/room/reorder",
        "/app/room/devices/move",
    ] {
        assert_eq!(
            authorization::required(target),
            Some(authorization::OperationPolicy::SpaceWrite)
        );
    }
}

#[test]
fn all_legacy_widget_requests_are_retired_and_runtime_control_is_a_write() {
    for target in [
        "/widget/create",
        "/widget/data/update",
        "/widget/button/trigger",
        "/widget/setting/update",
        "/widget/circadian/save",
        "/widget/circadian/updateConfig",
        "/widget/circadian/delete",
        "/widget/history/list",
        "/widget/batchDelete",
    ] {
        assert_eq!(authorization::required(target), None, "{target}");
    }
    assert_eq!(
        authorization::required("/app/widget/circadian/runtime/update"),
        Some(authorization::OperationPolicy::SpaceWrite)
    );
    assert!(app_facade_api::response::is_acknowledgement(
        "/app/widget/circadian/runtime/update"
    ));
}

#[test]
fn manual_card_sync_is_retired_without_removing_program_control_or_entity_presentation() {
    assert_eq!(authorization::required("/twin/getTwinAutomation"), None);
    assert_eq!(
        authorization::required("/app/presentation/automation/generated/run"),
        Some(authorization::OperationPolicy::SpaceWrite)
    );
    assert_eq!(
        authorization::required("/app/presentation/entity/get"),
        Some(authorization::OperationPolicy::SpaceRead)
    );
}

#[test]
fn migrated_business_controllers_have_no_independent_authorization_entries() {
    for target in [
        "/core/restart",
        "/integration/disconnect",
        "/integration/composite/refresh",
        "/integration/providerEnv/refresh",
        "/integration/entity/getHistory",
        "/integration/install",
        "/integration/model/get",
        "/integration/uninstall",
        "/kg/entityAutomationRelation/get",
        "/schedule/list",
        "/twin/batchDisable",
        "/twin/batchGetLatest",
        "/twin/batchUpsert",
        "/twin/getHistory",
        "/ui/canvas/delete",
        "/ui/canvas/getContent",
        "/ui/canvas/list",
        "/ui/canvas/reorder",
        "/ui/canvas/save",
        "/ui/card/batchDelete",
        "/ui/card/batchMove",
        "/ui/card/copy",
        "/ui/card/delete",
        "/ui/card/move",
        "/ui/card/update",
        "/ui/card/layout/organize",
        "/ui/card/layout/update",
    ] {
        assert_eq!(authorization::required(target), None, "{target}");
    }
    for target in [
        "/app/dashboard/canvas/layout/get",
        "/app/device/enable",
        "/app/device/disable",
        "/app/entity/history/list",
        "/app/integration/install",
        "/app/hub/restart",
    ] {
        assert!(authorization::required(target).is_some(), "{target}");
    }
}

#[test]
fn inspire_discovery_is_retired_without_removing_automation_configuration_or_sharing() {
    for target in [
        "/inspire/getDetail",
        "/inspire/batchGet",
        "/inspire/premade/rank",
        "/app/inspire/search",
        "/app/inspire/verify",
    ] {
        assert_eq!(authorization::required(target), None, "{target}");
    }
    for target in [
        "/app/presentation/automation/overview/init",
        "/app/presentation/automation/overview/save",
        "/app/presentation/automation/share",
    ] {
        assert!(authorization::required(target).is_some(), "{target}");
    }
}

#[test]
fn general_entity_reads_share_space_read_policy() {
    for target in [
        "/app/entity/list",
        "/app/entity/detail/get",
        "/app/entity/state/get",
        "/app/entity/history/list",
    ] {
        assert_eq!(
            authorization::required(target),
            Some(authorization::OperationPolicy::SpaceRead)
        );
    }
}

#[test]
fn device_identity_lookup_is_space_read_and_old_catalog_is_not_public() {
    assert_eq!(
        authorization::required("/app/device/source/resolve"),
        authorization::required("/app/device/list")
    );
    assert!(authorization::required("/app/device/source/resolve").is_some());
    assert!(authorization::required("/app/integration/entity/list").is_none());
}

#[test]
fn execution_records_are_read_only_but_stopping_requires_write() {
    use authorization::OperationPolicy::{SpaceRead, SpaceWrite};
    for target in [
        "/app/automation/diagnostic/get",
        "/app/automation/instance/list",
    ] {
        assert_eq!(authorization::required(target), Some(SpaceRead));
    }
    assert_eq!(
        authorization::required("/app/automation/instance/stop"),
        Some(SpaceWrite)
    );
}

#[test]
fn entity_extension_reads_and_owner_changes_have_distinct_authority() {
    use app_facade_api::routing::{route_policy_for_target, ExecutionSelector};
    for (target, policy) in [
        (
            "/app/entity/extension/get",
            authorization::OperationPolicy::SpaceRead,
        ),
        (
            "/app/entity/extension/candidates",
            authorization::OperationPolicy::SpaceRead,
        ),
        (
            "/app/entity/extension/list",
            authorization::OperationPolicy::SpaceRead,
        ),
        (
            "/app/entity/extension/change",
            authorization::OperationPolicy::SpaceManage,
        ),
        (
            "/app/entity/extension/associate",
            authorization::OperationPolicy::SpaceManage,
        ),
    ] {
        assert_eq!(authorization::required(target), Some(policy));
        assert_eq!(
            route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::SpaceMode
        );
    }
    assert_eq!(
        authorization::required("/app/entity/extension/default/set"),
        None
    );
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    assert_eq!(
        manifest["domains"]["entityExtensions"]["requestTargets"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
}

#[test]
fn person_directory_voice_and_tts_voice_targets_have_exact_policies_routing_and_no_recording() {
    use app_facade_api::{
        recording,
        routing::{route_policy_for_target, ExecutionSelector},
        FacadeResponse,
    };
    use authorization::OperationPolicy::{SpaceRead, SpaceWrite};

    let person_targets = [
        ("/app/person/directory/list", SpaceRead),
        ("/app/person/directory/create", SpaceWrite),
        ("/app/person/directory/get", SpaceRead),
        ("/app/person/update", SpaceWrite),
        ("/app/person/clusters/link", SpaceWrite),
        ("/app/person/face/unlink", SpaceWrite),
        ("/app/person/voice/gate/get", SpaceWrite),
        ("/app/person/voice/gate/set", SpaceWrite),
        ("/app/person/voice/get", SpaceWrite),
        ("/app/person/voice/save", SpaceWrite),
        ("/app/person/voice/consent", SpaceWrite),
        ("/app/person/voice/delete", SpaceWrite),
        ("/app/person/voice/transcribe", SpaceWrite),
    ];
    let tts_voice_targets = [
        ("/app/agent/llm/tts/voice/status", SpaceRead),
        ("/app/agent/llm/tts/voice/default", SpaceWrite),
        ("/app/agent/llm/tts/voice/enroll", SpaceWrite),
        ("/app/agent/llm/tts/voice/preview", SpaceWrite),
        ("/app/agent/llm/tts/voice/cache/purge", SpaceWrite),
    ];

    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let person_manifest_targets: Vec<&str> = manifest["domains"]["person"]["requestTargets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let llm_manifest_targets: Vec<&str> = manifest["domains"]["agentLlm"]["requestTargets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();

    let sensitive_input = serde_json::json!({
        "personId": "h:12345678-1234-4abc-8abc-123456789abc",
        "audioBase64": "UklGRiQAAABXQVZF",
        "refTranscript": "private voice transcript",
        "localConsentConfirmed": true
    });
    let outcome = FacadeResponse::success(serde_json::json!({
        "audioBase64": "UklGRiQAAABXQVZF",
        "text": "private voice transcript"
    }));

    for (target, policy) in person_targets {
        assert_eq!(authorization::required(target), Some(policy), "{target}");
        assert!(!authorization::allows_service(target), "{target}");
        assert_eq!(
            route_policy_for_target(target).unwrap().execution,
            if target == app_facade_api::person::UPDATE {
                ExecutionSelector::SpaceMode
            } else {
                ExecutionSelector::Hub
            },
            "{target}"
        );
        assert!(
            !recording::selected(target),
            "Person/voice target must not be recorded in household logs: {target}"
        );
        assert!(
            recording::project(target, &sensitive_input, &outcome).is_none(),
            "Person/voice payload must never project into household logs: {target}"
        );
        assert!(
            person_manifest_targets.contains(&target),
            "Missing from app-facade.v1.json person.requestTargets: {target}"
        );
    }

    for (target, policy) in tts_voice_targets {
        assert_eq!(authorization::required(target), Some(policy), "{target}");
        assert!(!authorization::allows_service(target), "{target}");
        assert_eq!(
            route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::SpaceMode,
            "{target}"
        );
        assert!(
            !recording::selected(target),
            "TTS voice target must not be recorded in household logs: {target}"
        );
        assert!(
            recording::project(target, &sensitive_input, &outcome).is_none(),
            "TTS voice payload must never project into household logs: {target}"
        );
        assert!(
            llm_manifest_targets.contains(&target),
            "Missing from app-facade.v1.json agentLlm.requestTargets: {target}"
        );
    }

    // Retired VoiceProfile bypass paths must remain denied.
    for retired in [
        "/llm/voice/list",
        "/llm/voice/enroll",
        "/llm/voice/byok/save",
        "/llm/voice/binding/set",
        "/llm/voice/delete",
        "/llm/voice/preview",
        "/llm/voice/transcribe",
        "/app/agent/llm/voice/list",
        "/app/person/unknown",
        "/app/agent/llm/tts/voice/unknown",
    ] {
        assert_eq!(
            authorization::required(retired),
            None,
            "Retired or undeclared target must be denied: {retired}"
        );
    }
}

#[test]
fn capability_has_one_invoke_policy_for_both_encodings() {
    assert_eq!(
        authorization::required("/app/capability/invoke"),
        Some(authorization::OperationPolicy::SpaceWrite)
    );
    assert!(authorization::required("/app/capability/invoke/json").is_none());
}
