use artifact_api::{
    encode_proxy_token, ArtifactDelivery, ArtifactKind, ArtifactProxyPolicy, ArtifactReference,
    ArtifactReferenceErrorKind, ArtifactSessionAccess, ArtifactSessionSignalAction, ArtifactUri,
    CloseArtifactSessionRequest, CloseArtifactSessionResponse, DeleteArtifactRequest,
    HostTlsIdentity, HostTlsPublicKey, MediaReference, ProxyArtifactMetadata,
    ProxyArtifactReference, RegisterArtifactProxyRequest, RegisterArtifactProxyResponse,
    RenewArtifactSessionRequest, RenewArtifactSessionResponse, ResolveArtifactResponse,
    SignalArtifactSessionRequest, SignalArtifactSessionResponse, StoredArtifactUri,
    MAX_PROXY_INLINE_BYTES, MAX_SESSION_SIGNAL_CANDIDATES,
};
use serde_json::{json, Value};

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

    // ArtifactUri & MediaReference accept proxy URIs; StoredArtifactUri & DeleteArtifactRequest reject them.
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
    assert!(
        serde_json::from_value::<DeleteArtifactRequest>(json!({"uri": proxy_uri_str})).is_err()
    );

    // Space ownership mismatch surfaces a stable SpaceMismatch kind.
    let err = ArtifactReference::parse(&proxy_uri_str)
        .unwrap()
        .ensure_space("tenant-a", "space-b")
        .unwrap_err();
    assert_eq!(err.kind(), ArtifactReferenceErrorKind::SpaceMismatch);
    assert!(err.is_space_mismatch());

    // Legacy v3 is rejected everywhere.
    let v3 = proxy_uri_str.replace("//v4/", "//v3/");
    assert!(ArtifactReference::parse(&v3).is_err());
    assert!(v3.parse::<ArtifactUri>().is_err());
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
            x: "a".repeat(43),
            y: "b".repeat(43),
        },
    };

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
        lease: "lease_2".to_string(),
        expires_at_unix_ms: 1_000,
        renew_after_unix_ms: 1_001,
        hub_id: "hub-1".to_string(),
        hub_generation: "gen-1".to_string(),
    };
    assert!(bad_renew.validate().is_err());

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

    // SignalArtifactSessionRequest enforces candidate batch cap and IP-literal direct UDP candidates.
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
