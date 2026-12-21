use app_facade_api::{
    authorization::{self, OperationPolicy},
    media_session::*,
    recording,
    routing::{self, ExecutionSelector},
};
use serde_json::{json, Value};

#[test]
fn media_session_targets_enforce_routing_authority_and_recording_exclusion() {
    for target in TARGETS {
        assert_eq!(
            routing::route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::SpaceMode,
            "{target}"
        );
        let expected = if *target == DESCRIBE_TARGET {
            OperationPolicy::SpaceRead
        } else {
            OperationPolicy::SpaceWrite
        };
        assert_eq!(authorization::required(target), Some(expected), "{target}");
        assert!(!authorization::allows_service(target), "{target}");
        assert!(!recording::selected(target), "{target}");
    }
    for target in PLAYGROUND_TARGETS {
        assert_eq!(
            routing::route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::Hub,
            "{target}"
        );
        let expected = if *target == PLAYGROUND_DESCRIBE_TARGET {
            OperationPolicy::SpaceRead
        } else {
            OperationPolicy::SpaceManage
        };
        assert_eq!(authorization::required(target), Some(expected), "{target}");
        assert!(!authorization::allows_service(target), "{target}");
        assert!(!recording::selected(target), "{target}");
    }
}

#[test]
fn media_session_dtos_and_schema_reject_legacy_or_internal_fields() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/media-session.v1.schema.json")).unwrap();
    let validate = |def: &str, value: &Value| {
        let mut root = schema.clone();
        root["$ref"] = json!(format!("#/$defs/{def}"));
        jsonschema::validator_for(&root).unwrap().is_valid(value)
    };

    let prepare = json!({
        "deviceId": "matter.device:c1:cam1",
        "requestId": "req-1",
        "videoMaxWidth": 240,
        "videoMaxHeight": 240,
        "videoMaxFrameRate": 24,
        "videoTargetBitrateBps": 300000,
        "videoMaxBitrateBps": 400000
    });
    assert!(validate("PrepareInput", &prepare));
    let parsed: PrepareMediaSessionInput = serde_json::from_value(prepare.clone()).unwrap();
    assert_eq!(parsed.device_id, "matter.device:c1:cam1");
    assert_eq!(parsed.request_id, "req-1");

    // Reject obsolete receiveAudio, sourceCapability, supportsPrepare, and foreign scope fields.
    for key in ["receiveAudio", "sourceCapability", "spaceId", "scopeId"] {
        let mut bad = prepare.clone();
        bad[key] = json!(false);
        assert!(!validate("PrepareInput", &bad), "{key}");
        assert!(serde_json::from_value::<PrepareMediaSessionInput>(bad).is_err());
    }

    let prepared = json!({
        "sessionHandle": "mh_opaque_1",
        "candidateMode": "trickle",
        "supportedReceiveMedia": ["video", "audio"],
        "supportedSendMedia": ["audio"],
        "audioDuplexMode": "fullDuplex"
    });
    assert!(validate("PrepareOutput", &prepared));
    assert_eq!(
        serde_json::from_value::<PrepareMediaSessionOutput>(prepared)
            .unwrap()
            .candidate_mode,
        IceCandidateMode::Trickle
    );

    let describe = json!({
        "available": true,
        "supportsVideoTranscode": true,
        "candidateMode": "completeSdp"
    });
    assert!(validate("DescribeOutput", &describe));
    let mut bad_describe = describe.clone();
    bad_describe["supportsPrepare"] = json!(true);
    assert!(!validate("DescribeOutput", &bad_describe));
    assert!(serde_json::from_value::<DescribeMediaOutput>(bad_describe).is_err());

    let eligibility = json!({"liveVideo": true});
    assert!(validate("MediaEligibility", &eligibility));
    let parsed_elig: MediaEligibility = serde_json::from_value(eligibility).unwrap();
    assert_eq!(parsed_elig.live_video, Some(true));
    assert_eq!(parsed_elig.listen_audio, None);
}
