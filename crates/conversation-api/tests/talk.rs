use conversation_api::talk::*;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn decode<T: DeserializeOwned>(body: Value) {
    serde_json::from_value::<T>(body).unwrap();
}

#[test]
fn talk_fixtures_match_schema_and_rust_without_extending_chat() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let schema: Value =
        serde_json::from_str(include_str!("../schema/pod-talk.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/targets.v1.json")).unwrap();
    assert_eq!(
        manifest["podTalk"]["requestTargets"],
        serde_json::json!(REQUEST_TARGETS)
    );
    assert_eq!(
        manifest["podTalk"]["eventTargets"],
        serde_json::json!([CHANGED])
    );
    for file in std::fs::read_dir(root.join("fixtures/talk")).unwrap() {
        let file = file.unwrap();
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(file.path()).unwrap()).unwrap();
        let errors: Vec<_> = validator
            .iter_errors(&value)
            .map(|e| e.to_string())
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", file.path().display());
        let target = value["target"].as_str().unwrap();
        assert!(!conversation_api::is_conversation_request_target(target));
        let body = value["body"].clone();
        assert!(encoded_payload_fits(
            &body,
            if target == CHANGED {
                CHANGED_BYTES
            } else {
                FRAME_BYTES
            }
        ));
        match (target, value["direction"].as_str().unwrap()) {
            (VIEW_GET, "request") => decode::<ViewGet>(body),
            (VIEW_GET, "response") => decode::<View>(body),
            (TURN_SUBMIT, "request") => decode::<TurnSubmit>(body),
            (TURN_SUBMIT, "response") => decode::<Receipt>(body),
            (REQUEST_GET, "request") => decode::<RequestGet>(body),
            (REQUEST_GET, "response") => decode::<RequestResult>(body),
            (REQUEST_CANCEL, "request") => decode::<RequestCancel>(body),
            (REQUEST_CANCEL, "response") => decode::<conversation_api::RequestCancelResponse>(body),
            (REPLY_READ, "request") => decode::<ReplyRead>(body),
            (REPLY_READ, "response") => decode::<Reply>(body),
            (INTERACTION_ANSWER, "request") => decode::<InteractionAnswer>(body),
            (INTERACTION_ANSWER, "response") => decode::<AnswerReceipt>(body),
            (AUDIO_START, "request") => decode::<AudioStart>(body),
            (AUDIO_START, "response") => decode::<UploadGrant>(body),
            (AUDIO_TRANSCRIBE, "request") => decode::<AudioTranscribe>(body),
            (AUDIO_TRANSCRIBE, "response") => decode::<Transcript>(body),
            (SPEECH_PREPARE, "request") => decode::<SpeechPrepare>(body),
            (SPEECH_PREPARE, "response") => decode::<Speech>(body),
            (MEDIA_RESOLVE, "request") => decode::<MediaResolve>(body),
            (MEDIA_RESOLVE, "response") => {
                let media: ResolvedMedia = serde_json::from_value(body).unwrap();
                media.validate().unwrap();
            }
            (CHANGED, "event") => decode::<Changed>(body),
            _ => panic!("unexpected Talk fixture"),
        }
    }
}

#[test]
fn talk_and_chat_media_boundaries_reject_proxy_and_legacy_uris() {
    use artifact_api::{
        ArtifactProxyPolicy, ProxyArtifactMetadata, ProxyArtifactReference, encode_proxy_token,
    };
    let proxy_uri = ProxyArtifactReference::new(
        "tenant",
        "space",
        ArtifactProxyPolicy::Direct,
        encode_proxy_token([0x11; 16]),
        encode_proxy_token([0x22; 16]),
        ProxyArtifactMetadata::audio("audio/wav", Some(1024), Some(1_000)).unwrap(),
    )
    .unwrap()
    .uri()
    .unwrap();
    let v3_uri = proxy_uri.replace("/artifact/v5/", "/artifact/v3/");

    for uri in [&proxy_uri, &v3_uri] {
        assert!(
            serde_json::from_value::<AudioTranscribe>(serde_json::json!({
                "ownerId": "core:1",
                "operationId": "op-1",
                "uri": uri
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<Speech>(serde_json::json!({
                "operationId": "op-1",
                "uri": uri,
                "textOnlyReason": null
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<MediaResolve>(serde_json::json!({
                "ownerId": "core:1",
                "uri": uri
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<conversation_api::MediaSource>(serde_json::json!({
                "kind": "artifact",
                "uri": uri
            }))
            .is_err()
        );
    }
}

#[test]
fn resolved_media_enforces_pod_talk_byte_and_duration_bounds_with_schema_parity() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/pod-talk.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let sha = "a".repeat(64);

    let make_envelope = |size_bytes: usize, duration_millis: Option<u64>| {
        let meta = artifact_api::ArtifactMetadata::audio("audio/wav", size_bytes, duration_millis)
            .unwrap();
        let uri = artifact_api::StoredArtifactReference::with_policy(
            "tenant",
            "space",
            sha.clone(),
            meta,
            artifact_api::ArtifactPolicy::MAN_TMP,
            Some("operation".to_string()),
        )
        .unwrap()
        .uri()
        .unwrap();
        let mut descriptor = serde_json::json!({
            "uri": uri,
            "kind": "AUDIO",
            "mimeType": "audio/wav",
            "sizeBytes": size_bytes,
            "identity": "man",
            "retention": "tmp",
            "expiresAtUnixMs": 1_800_000_000_000u64,
            "delivery": {
                "type": "SIGNED_URL",
                "url": "https://core.example/audio/read",
                "expiresAtUnixMs": 1_800_000_000_000u64
            }
        });
        if let Some(duration) = duration_millis {
            descriptor["durationMillis"] = serde_json::json!(duration);
        }
        serde_json::json!({
            "target": MEDIA_RESOLVE,
            "direction": "response",
            "body": {
                "descriptor": descriptor,
                "sha256": sha
            }
        })
    };

    for (size_bytes, duration_millis) in [
        (44usize, Some(1)),
        (SPEECH_BYTES, Some(SPEECH_DURATION_MS as u64)),
    ] {
        let envelope = make_envelope(size_bytes, duration_millis);
        assert!(
            validator.is_valid(&envelope),
            "valid boundary {size_bytes}/{duration_millis:?}"
        );
        let media: ResolvedMedia = serde_json::from_value(envelope["body"].clone()).unwrap();
        media.validate().unwrap();
    }

    for (name, size_bytes, duration_millis) in [
        ("below-wav-header-min", 43usize, Some(1_000)),
        ("above-speech-bytes-max", SPEECH_BYTES + 1, Some(1_000)),
        ("missing-duration", 32_044usize, None),
        (
            "above-speech-duration-max",
            32_044usize,
            Some(SPEECH_DURATION_MS as u64 + 1),
        ),
    ] {
        let envelope = make_envelope(size_bytes, duration_millis);
        assert!(!validator.is_valid(&envelope), "schema must reject {name}");
        let media: ResolvedMedia = serde_json::from_value(envelope["body"].clone()).unwrap();
        assert!(media.validate().is_err(), "Rust must reject {name}");
    }
}
