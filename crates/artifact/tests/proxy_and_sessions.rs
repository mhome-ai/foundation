use artifact_api::{
    encode_proxy_token, is_direct_only_proxy_mime, ArtifactDelivery, ArtifactKind,
    ArtifactProxyPolicy, ArtifactReference, ArtifactReferenceErrorKind, ArtifactSessionAccess,
    ArtifactSessionSignalAction, ArtifactUri, ArtifactUriRequest, CloseArtifactSessionRequest,
    CloseArtifactSessionResponse, DeleteArtifactRequest, ExternalResolveArtifactRequest,
    HostTlsIdentity, HostTlsPublicKey, MediaReference, ProxyArtifactMetadata,
    ProxyArtifactReference, PutArtifactResponse, RegisterArtifactProxyRequest,
    RegisterArtifactProxyResponse, RenewArtifactSessionRequest, RenewArtifactSessionResponse,
    ResolveArtifactRequest, ResolveArtifactResponse, SignalArtifactSessionRequest,
    SignalArtifactSessionResponse, StoredArtifactUri, StoredMediaReference,
    StoredResolveArtifactResponse, MAX_PROXY_INLINE_BYTES, MAX_SESSION_SIGNAL_CANDIDATES,
    MAX_SESSION_SIGNAL_CANDIDATE_BYTES,
};
use serde_json::{json, Value};

const VALID_P256_X: &str = "axfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpY";
const VALID_P256_Y: &str = "T-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU";

fn rust_accepts_proxy_or_session(operation: &str, definition: &str, value: Value) -> bool {
    match (operation, definition) {
        ("proxy-register", "request") => {
            serde_json::from_value::<RegisterArtifactProxyRequest>(value)
                .is_ok_and(|v| v.validate().is_ok())
        }
        ("proxy-register", "response") => {
            serde_json::from_value::<RegisterArtifactProxyResponse>(value)
                .is_ok_and(|v| v.validate().is_ok())
        }
        ("session-renew", "request") => {
            serde_json::from_value::<RenewArtifactSessionRequest>(value)
                .is_ok_and(|v| v.validate().is_ok())
        }
        ("session-renew", "response") => {
            serde_json::from_value::<RenewArtifactSessionResponse>(value)
                .is_ok_and(|v| v.validate().is_ok())
        }
        ("session-close", "request") => {
            serde_json::from_value::<CloseArtifactSessionRequest>(value)
                .is_ok_and(|v| v.validate().is_ok())
        }
        ("session-close", "response") => {
            serde_json::from_value::<CloseArtifactSessionResponse>(value).is_ok()
        }
        ("session-signal", "request") => {
            serde_json::from_value::<SignalArtifactSessionRequest>(value)
                .is_ok_and(|v| v.validate().is_ok())
        }
        ("session-signal", "response") => {
            serde_json::from_value::<SignalArtifactSessionResponse>(value)
                .is_ok_and(|v| v.validate().is_ok())
        }
        _ => panic!("unknown message {operation}/{definition}"),
    }
}

#[test]
fn proxy_and_session_fixtures_match_rust_and_published_schemas() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for operation in [
        "proxy-register",
        "session-renew",
        "session-close",
        "session-signal",
    ] {
        let schema: Value = serde_json::from_slice(
            &std::fs::read(root.join(format!("schema/artifact-{operation}.v1.schema.json")))
                .unwrap(),
        )
        .unwrap();
        let fixture: Value = serde_json::from_slice(
            &std::fs::read(root.join(format!("fixtures/artifact-{operation}.conformance.json")))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(fixture["schemaVersion"], 1);
        for (section, expected) in [("valid", true), ("invalid", false)] {
            for case in fixture[section].as_array().unwrap() {
                let definition = case["definition"].as_str().unwrap();
                let mut selected = schema.clone();
                selected.as_object_mut().unwrap().remove("oneOf");
                selected["$ref"] = format!("#/$defs/{definition}").into();
                let validator = jsonschema::validator_for(&selected).unwrap();
                assert_eq!(
                    validator.is_valid(&case["value"]),
                    expected,
                    "schema {operation} {}",
                    case["name"]
                );
                assert_eq!(
                    rust_accepts_proxy_or_session(operation, definition, case["value"].clone()),
                    expected,
                    "Rust {operation} {}",
                    case["name"]
                );
            }
        }
    }
}

#[test]
fn stored_vs_proxy_uri_types_enforce_boundary_and_space_isolation() {
    let proxy = ProxyArtifactReference::new(
        "tenant-a",
        "space-a",
        ArtifactProxyPolicy::Direct,
        encode_proxy_token([0x11; 16]),
        encode_proxy_token([0x22; 16]),
        ProxyArtifactMetadata::video("video/mp4", Some(4096), Some((1920, 1080)), Some(5000))
            .unwrap(),
    )
    .unwrap();
    let proxy_uri_str = proxy.uri().unwrap();

    // ArtifactUri & MediaReference accept proxy URIs; stored-only types reject them.
    let parsed_any: ArtifactUri = proxy_uri_str.parse().unwrap();
    assert!(parsed_any.as_proxy().is_some());
    assert!(parsed_any.as_stored().is_none());
    let media_ref = MediaReference {
        uri: parsed_any.clone(),
    };
    assert!(media_ref
        .validate("tenant-a", "space-a", ArtifactKind::Video)
        .unwrap()
        .is_proxy());
    assert!(media_ref
        .validate_stored("tenant-a", "space-a", ArtifactKind::Video)
        .is_err());
    assert!(media_ref
        .validate("tenant-a", "space-b", ArtifactKind::Video)
        .unwrap_err()
        .is_space_mismatch());

    assert!(proxy_uri_str.parse::<StoredArtifactUri>().is_err());
    assert!(serde_json::from_value::<StoredMediaReference>(json!({"uri": proxy_uri_str})).is_err());
    assert!(
        serde_json::from_value::<DeleteArtifactRequest>(json!({"uri": proxy_uri_str})).is_err()
    );
    assert!(serde_json::from_value::<ExternalResolveArtifactRequest>(
        json!({"uri": proxy_uri_str})
    )
    .is_err());
    assert!(serde_json::from_value::<PutArtifactResponse>(json!({
        "uri": proxy_uri_str,
        "kind": "VIDEO",
        "mimeType": "video/mp4",
        "sizeBytes": 4096
    }))
    .is_err());

    // Space ownership mismatch surfaces a stable SpaceMismatch kind.
    let err = ArtifactReference::parse(&proxy_uri_str)
        .unwrap()
        .ensure_space("tenant-a", "space-b")
        .unwrap_err();
    assert_eq!(err.kind(), ArtifactReferenceErrorKind::SpaceMismatch);
    assert!(err.is_space_mismatch());

    // Legacy v3 is rejected everywhere.
    let v3 = proxy_uri_str.replace("/artifact/v5/", "/artifact/v3/");
    assert!(ArtifactReference::parse(&v3).is_err());
    assert!(v3.parse::<ArtifactUri>().is_err());
}

#[test]
fn invalid_reference_corpus_is_rejected_across_all_wire_wrappers_and_schemas() {
    let corpus: Value = serde_json::from_str(include_str!(
        "../fixtures/artifact-reference.conformance.json"
    ))
    .unwrap();
    let delete_schema: Value = serde_json::from_str(include_str!(
        "../schema/artifact-delete-request.v1.schema.json"
    ))
    .unwrap();
    let media_schema: Value =
        serde_json::from_str(include_str!("../schema/media-reference.v1.schema.json")).unwrap();
    let resolve_schema: Value =
        serde_json::from_str(include_str!("../schema/artifact-resolve.v1.schema.json")).unwrap();
    let delete_validator = jsonschema::validator_for(&delete_schema).unwrap();
    let media_validator = jsonschema::validator_for(&media_schema).unwrap();
    let resolve_validator = jsonschema::validator_for(&resolve_schema).unwrap();

    // Cases whose defect lives strictly inside the opaque base64url metadata JSON payload
    // (handled by semantic metadata validation rather than outer URI regex).
    let metadata_only_cases = [
        "file-with-video-mime",
        "image-with-duration",
        "javascript-unsafe-size",
        "oversized-image-dimension",
        "reordered-metadata",
        "duplicate-metadata-field",
        "proxy-inline-over-1mib",
        "proxy-inline-missing-size",
        "proxy-inline-video-forbidden",
        "proxy-half-dimensions",
        "proxy-inline-subtitle-vtt-forbidden",
        "proxy-inline-hls-manifest-forbidden",
        "proxy-inline-dash-manifest-forbidden",
    ];

    for case in corpus["invalid"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let uri = case["uri"].as_str().unwrap();
        let wire = json!({ "uri": uri });

        // Rust rejects 100% of invalid URIs across every wire wrapper.
        assert!(
            serde_json::from_value::<DeleteArtifactRequest>(wire.clone()).is_err(),
            "DeleteArtifactRequest must reject {name}"
        );
        assert!(
            serde_json::from_value::<StoredMediaReference>(wire.clone()).is_err(),
            "StoredMediaReference must reject {name}"
        );
        assert!(
            serde_json::from_value::<MediaReference>(wire.clone()).is_err(),
            "MediaReference must reject {name}"
        );
        assert!(
            !serde_json::from_value::<ResolveArtifactRequest>(wire.clone())
                .is_ok_and(|req| req.reference().is_ok()),
            "ResolveArtifactRequest must reject {name}"
        );

        // Every lexical URI violation is rejected directly by JSON Schema.
        if !metadata_only_cases.contains(&name) {
            assert!(
                !delete_validator.is_valid(&wire),
                "delete schema must reject lexical violation {name}"
            );
            assert!(
                !media_validator.is_valid(&wire),
                "media-reference schema must reject lexical violation {name}"
            );
            assert!(
                !resolve_validator.is_valid(&wire),
                "resolve schema must reject lexical violation {name}"
            );
        } else if name.starts_with("proxy-") {
            assert!(
                !delete_validator.is_valid(&wire),
                "delete schema must reject proxy URI {name}"
            );
        }
    }
}

#[test]
fn direct_only_proxy_classification_blocks_video_subtitles_and_segment_manifests() {
    for (kind, mime) in [
        (ArtifactKind::Video, "video/mp4"),
        (ArtifactKind::File, "text/vtt"),
        (ArtifactKind::File, "text/srt"),
        (ArtifactKind::File, "application/x-subrip"),
        (ArtifactKind::File, "text/x-ass"),
        (ArtifactKind::File, "application/ttml+xml"),
        (ArtifactKind::File, "application/vnd.apple.mpegurl"),
        (ArtifactKind::File, "application/x-mpegurl"),
        (ArtifactKind::File, "application/dash+xml"),
        (ArtifactKind::File, "application/mp4"),
    ] {
        assert!(
            is_direct_only_proxy_mime(kind, mime),
            "{mime} must be classified direct-only"
        );
        let meta = ProxyArtifactMetadata::new(kind, mime, Some(256), None, None, None).unwrap();
        assert!(meta
            .validate_for_policy(ArtifactProxyPolicy::Direct)
            .is_ok());
        assert!(meta
            .validate_for_policy(ArtifactProxyPolicy::Inline)
            .is_err());
    }
    // Ordinary finite poster images and JSON sidecars remain allowed under inline.
    assert!(!is_direct_only_proxy_mime(
        ArtifactKind::Image,
        "image/jpeg"
    ));
    assert!(!is_direct_only_proxy_mime(
        ArtifactKind::File,
        "application/json"
    ));
}

#[test]
fn cross_field_session_and_proxy_invariants_are_enforced_in_rust() {
    let proxy = ProxyArtifactReference::new(
        "tenant",
        "space",
        ArtifactProxyPolicy::Direct,
        encode_proxy_token([0x11; 16]),
        encode_proxy_token([0x22; 16]),
        ProxyArtifactMetadata::video("video/mp4", Some(1024), None, None).unwrap(),
    )
    .unwrap();
    let host = HostTlsIdentity {
        host_id: "host-1".to_string(),
        public_key: HostTlsPublicKey {
            x: VALID_P256_X.to_string(),
            y: VALID_P256_Y.to_string(),
        },
    };
    assert!(host.validate().is_ok());

    // Off-curve and non-canonical P-256 keys are rejected.
    for (x, y) in [
        ("a".repeat(43), "b".repeat(43)),
        ("A".repeat(43), "A".repeat(43)),
        (VALID_P256_X.to_string(), "A".repeat(43)),
    ] {
        assert!(HostTlsPublicKey { x, y }.validate().is_err());
    }

    // StoredResolveArtifactResponse rejects proxy session delivery.
    let valid_session = ResolveArtifactResponse::for_proxy(
        &proxy,
        None,
        ArtifactDelivery::Session {
            session_id: "sess_1".to_string(),
            lease: "super-secret-lease-token".to_string(),
            expires_at_unix_ms: 2_000,
            renew_after_unix_ms: 1_000,
            hub_id: "hub-1".to_string(),
            hub_generation: "gen-1".to_string(),
            host_identity: host.clone(),
            access: ArtifactSessionAccess::Seekable,
            local_url: Some("https://192.168.1.10:8443/artifacts/sessions/sess_1".to_string()),
        },
    )
    .unwrap();
    assert!(StoredResolveArtifactResponse::try_from(valid_session.clone()).is_err());
    assert!(!format!("{valid_session:?}").contains("super-secret-lease-token"));

    // renewAfterUnixMs must be strictly less than expiresAtUnixMs.
    let bad_window = ResolveArtifactResponse::for_proxy(
        &proxy,
        None,
        ArtifactDelivery::Session {
            session_id: "sess_1".to_string(),
            lease: "lease_1".to_string(),
            expires_at_unix_ms: 1_000,
            renew_after_unix_ms: 1_000,
            hub_id: "hub-1".to_string(),
            hub_generation: "gen-1".to_string(),
            host_identity: host.clone(),
            access: ArtifactSessionAccess::Seekable,
            local_url: None,
        },
    );
    assert!(bad_window.is_err());

    let bad_renew = RenewArtifactSessionResponse {
        session_id: "sess_1".to_string(),
        lease: "secret-lease-2".to_string(),
        expires_at_unix_ms: 1_000,
        renew_after_unix_ms: 1_001,
        hub_id: "hub-1".to_string(),
        hub_generation: "gen-1".to_string(),
    };
    assert!(bad_renew.validate().is_err());
    assert!(!format!("{bad_renew:?}").contains("secret-lease-2"));

    // localUrl must be non-empty HTTPS without whitespace.
    let bad_local_url = ResolveArtifactResponse::for_proxy(
        &proxy,
        None,
        ArtifactDelivery::Session {
            session_id: "sess_1".to_string(),
            lease: "lease_1".to_string(),
            expires_at_unix_ms: 2_000,
            renew_after_unix_ms: 1_000,
            hub_id: "hub-1".to_string(),
            hub_generation: "gen-1".to_string(),
            host_identity: host,
            access: ArtifactSessionAccess::Seekable,
            local_url: Some("https://".to_string()),
        },
    );
    assert!(bad_local_url.is_err());

    // RegisterArtifactProxyRequest rejects query overflow, encoded control/traversal, and inline > 1 MiB.
    let mut big_query = std::collections::BTreeMap::new();
    for i in 0..33 {
        big_query.insert(format!("k{i}"), "v".to_string());
    }
    let bad_query = RegisterArtifactProxyRequest {
        source: "media_server".to_string(),
        path: "/item".to_string(),
        query: Some(big_query),
        variant: "original".to_string(),
        policy: ArtifactProxyPolicy::Inline,
        kind: ArtifactKind::File,
        mime_type: "application/json".to_string(),
        size_bytes: Some(MAX_PROXY_INLINE_BYTES),
        width: None,
        height: None,
        duration_millis: None,
    };
    assert!(bad_query.validate().is_err());

    // Multibyte UTF-8 query key/value limits count Unicode characters (matching JSON Schema maxLength).
    let register_schema: Value = serde_json::from_str(include_str!(
        "../schema/artifact-proxy-register.v1.schema.json"
    ))
    .unwrap();
    let register_validator = jsonschema::validator_for(&register_schema).unwrap();
    for (k_chars, v_chars, expected) in [(128, 512, true), (129, 1, false), (1, 513, false)] {
        let mut q = serde_json::Map::new();
        q.insert("猫".repeat(k_chars), "狗".repeat(v_chars).into());
        let wire = json!({
            "source": "media_server",
            "path": "/item",
            "query": q,
            "variant": "original",
            "policy": "direct",
            "kind": "FILE",
            "mimeType": "text/plain",
            "sizeBytes": 16
        });
        assert_eq!(register_validator.is_valid(&wire), expected);
        assert_eq!(
            serde_json::from_value::<RegisterArtifactProxyRequest>(wire)
                .is_ok_and(|r| r.validate().is_ok()),
            expected
        );
    }

    for bad_path in [
        "/a%2e%2e/b",
        "/a%23frag",
        "/a%3fq=1",
        "/a%00null",
        "/a%2",
        "/a\\b",
    ] {
        let req = RegisterArtifactProxyRequest {
            source: "media_server".to_string(),
            path: bad_path.to_string(),
            query: None,
            variant: "original".to_string(),
            policy: ArtifactProxyPolicy::Direct,
            kind: ArtifactKind::File,
            mime_type: "text/vtt".to_string(),
            size_bytes: Some(128),
            width: None,
            height: None,
            duration_millis: None,
        };
        assert!(req.validate().is_err(), "path must fail: {bad_path}");
    }

    // SignalArtifactSessionRequest enforces candidate batch cap, exact 1024/1025 byte boundary,
    // IP-literal direct UDP candidates, and redacted Debug output.
    let signal_schema: Value = serde_json::from_str(include_str!(
        "../schema/artifact-session-signal.v1.schema.json"
    ))
    .unwrap();
    let signal_validator = jsonschema::validator_for(&signal_schema).unwrap();
    let base_prefix = "candidate:1 1 udp 2122252543 192.168.1.10 54321 typ host ext ";
    let exact_1024 = format!(
        "{base_prefix}{}",
        "x".repeat(MAX_SESSION_SIGNAL_CANDIDATE_BYTES - base_prefix.len())
    );
    let over_1025 = format!("{exact_1024}x");
    assert_eq!(exact_1024.len(), 1_024);
    assert_eq!(over_1025.len(), 1_025);
    for (cand, expected) in [(&exact_1024, true), (&over_1025, false)] {
        let wire = json!({
            "sessionId": "sess_1",
            "hubId": "hub-1",
            "hubGeneration": "gen-1",
            "iceGeneration": 1,
            "sequence": 1,
            "action": {
                "type": "CANDIDATE",
                "candidates": [cand]
            }
        });
        assert_eq!(signal_validator.is_valid(&wire), expected);
        assert_eq!(
            serde_json::from_value::<SignalArtifactSessionRequest>(wire)
                .is_ok_and(|r| r.validate().is_ok()),
            expected
        );
    }

    let offer = SignalArtifactSessionRequest {
        session_id: "sess_1".to_string(),
        hub_id: "hub-1".to_string(),
        hub_generation: "gen-1".to_string(),
        ice_generation: 1,
        sequence: 1,
        action: ArtifactSessionSignalAction::Offer {
            ufrag: "secret-ufrag".to_string(),
            pwd: "secret-ice-password-0123456789".to_string(),
            candidates: vec![exact_1024],
            end_of_candidates: false,
        },
    };
    let offer_dbg = format!("{offer:?}");
    assert!(!offer_dbg.contains("secret-ufrag"));
    assert!(!offer_dbg.contains("secret-ice-password"));
    assert!(!offer_dbg.contains("192.168.1.10"));

    let signal_resp = SignalArtifactSessionResponse {
        session_id: "sess_1".to_string(),
        hub_id: "hub-1".to_string(),
        hub_generation: "gen-1".to_string(),
        ice_generation: 1,
        last_sequence: 1,
        remote_ufrag: Some("remote-ufrag".to_string()),
        remote_pwd: Some("remote-ice-password-0123456789".to_string()),
        candidates: vec!["candidate:1 1 udp 2122252543 192.168.1.2 49000 typ host".to_string()],
        end_of_candidates: false,
    };
    let resp_dbg = format!("{signal_resp:?}");
    assert!(!resp_dbg.contains("remote-ufrag"));
    assert!(!resp_dbg.contains("remote-ice-password"));
    assert!(!resp_dbg.contains("192.168.1.2"));

    let overflow_candidates = vec![
        "candidate:1 1 udp 2122252543 192.168.1.10 54321 typ host"
            .to_string();
        MAX_SESSION_SIGNAL_CANDIDATES + 1
    ];
    let overflow_req = SignalArtifactSessionRequest {
        session_id: "sess_1".to_string(),
        hub_id: "hub-1".to_string(),
        hub_generation: "gen-1".to_string(),
        ice_generation: 1,
        sequence: 1,
        action: ArtifactSessionSignalAction::Candidate {
            candidates: overflow_candidates,
            end_of_candidates: false,
        },
    };
    assert!(overflow_req.validate().is_err());

    for bad_candidate in [
        "candidate:1 1 udp 2122252543 host.local 54321 typ host",
        "candidate:1 1 udp 0 192.168.1.10 54321 typ host",
        "candidate:1 1 udp 2122252543 192.168.1.10 0 typ host",
        "candidate:1 1 udp 2122252543 192.168.1.10 54321 typ relay",
        "1 1 udp 2122252543 192.168.1.10 54321 typ host",
    ] {
        let req = SignalArtifactSessionRequest {
            session_id: "sess_1".to_string(),
            hub_id: "hub-1".to_string(),
            hub_generation: "gen-1".to_string(),
            ice_generation: 1,
            sequence: 1,
            action: ArtifactSessionSignalAction::Candidate {
                candidates: vec![bad_candidate.to_string()],
                end_of_candidates: false,
            },
        };
        assert!(
            req.validate().is_err(),
            "candidate must fail: {bad_candidate}"
        );
    }

    // Explicit null on optional proxy/session fields is rejected.
    assert!(serde_json::from_value::<ProxyArtifactMetadata>(
        json!({"k": "v", "m": "video/mp4", "s": null})
    )
    .is_err());
    assert!(
        serde_json::from_value::<SignalArtifactSessionResponse>(json!({
            "sessionId": "sess_1",
            "hubId": "hub-1",
            "hubGeneration": "gen-1",
            "iceGeneration": 1,
            "lastSequence": 0,
            "remoteUfrag": null
        }))
        .is_err()
    );
}

#[test]
fn renewal_request_debug_hides_both_lease_and_retry_identifier() {
    let request = RenewArtifactSessionRequest {
        session_id: "sess_1".into(),
        hub_id: "hub-1".into(),
        hub_generation: "gen-1".into(),
        lease: "secret-lease".into(),
        renewal_id: "0123456789abcdef0123456789abcdef".into(),
    };
    let debug = format!("{request:?}");
    assert!(!debug.contains(&request.lease));
    assert!(!debug.contains(&request.renewal_id));
}

#[test]
fn object_only_control_messages_reject_positional_json_arrays() {
    assert!(
        serde_json::from_value::<RenewArtifactSessionRequest>(json!([
            "sess_1",
            "hub-1",
            "gen-1",
            "lease-1",
            "0123456789abcdef0123456789abcdef"
        ]))
        .is_err()
    );
    assert!(
        serde_json::from_value::<RenewArtifactSessionResponse>(json!([
            "sess_1", "lease-2", 2000, 1000, "hub-1", "gen-1"
        ]))
        .is_err()
    );
    assert!(
        serde_json::from_value::<CloseArtifactSessionRequest>(json!(["sess_1", "hub-1", "gen-1"]))
            .is_err()
    );
    assert!(serde_json::from_value::<CloseArtifactSessionResponse>(json!([])).is_err());
    assert!(
        serde_json::from_value::<SignalArtifactSessionRequest>(json!([
            "sess_1",
            "hub-1",
            "gen-1",
            1,
            1,
            {"type": "POLL", "ackSequence": 0}
        ]))
        .is_err()
    );
    assert!(
        serde_json::from_value::<SignalArtifactSessionResponse>(json!([
            "sess_1",
            "hub-1",
            "gen-1",
            1,
            0,
            null,
            null,
            [],
            false
        ]))
        .is_err()
    );
    assert!(
        serde_json::from_value::<RegisterArtifactProxyRequest>(json!([
            "media_server",
            "/item",
            null,
            "original",
            "direct",
            "VIDEO",
            "video/mp4",
            null,
            null,
            null,
            null
        ]))
        .is_err()
    );
    assert!(serde_json::from_value::<RegisterArtifactProxyResponse>(json!([
        "meowlink://artifact/v5/t/s/proxy/direct/EREREREREREREREREREREQ/IiIiIiIiIiIiIiIiIiIiIg/eyJrIjoidiIsIm0iOiJ2aWRlby9tcDQifQ"
    ]))
    .is_err());
    assert!(serde_json::from_value::<ResolveArtifactRequest>(json!([
        "meowlink://artifact/v5/t/s/proxy/direct/EREREREREREREREREREREQ/IiIiIiIiIiIiIiIiIiIiIg/eyJrIjoidiIsIm0iOiJ2aWRlby9tcDQifQ",
        null
    ]))
    .is_err());
    assert!(serde_json::from_value::<ArtifactUriRequest>(json!([
        "meowlink://artifact/v5/tenant/scope/std/auto/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/eyJrIjoiZiIsIm0iOiJhcHBsaWNhdGlvbi9wZGYiLCJzIjozMH0"
    ]))
    .is_err());
    assert!(serde_json::from_value::<MediaReference>(json!([
        "meowlink://artifact/v5/tenant/scope/std/auto/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/eyJrIjoiZiIsIm0iOiJhcHBsaWNhdGlvbi9wZGYiLCJzIjozMH0"
    ]))
    .is_err());
    assert!(serde_json::from_value::<StoredMediaReference>(json!([
        "meowlink://artifact/v5/tenant/scope/std/auto/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/eyJrIjoiZiIsIm0iOiJhcHBsaWNhdGlvbi9wZGYiLCJzIjozMH0"
    ]))
    .is_err());
}
