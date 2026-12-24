use artifact_api::{
    ArtifactReadResult, ArtifactUri, PrepareArtifactReadsRequest, PreparedArtifactRead,
};

const IMAGE: &str = "meowlink://artifact/v5/tenant/scope/proxy/direct/EREREREREREREREREREREQ/IiIiIiIiIiIiIiIiIiIiIg/eyJrIjoiaSIsIm0iOiJpbWFnZS93ZWJwIiwiYiI6eyJtYXhCeXRlcyI6MjYyMTQ0LCJtaW1lVHlwZXMiOlsiaW1hZ2Uvd2VicCIsImltYWdlL2pwZWciXX19";

#[test]
fn selection_is_scoped_bounded_and_deduplicated() {
    let uri: ArtifactUri = IMAGE.parse().unwrap();
    let mut request = PrepareArtifactReadsRequest {
        uris: vec![uri.clone(); 32],
    };
    assert_eq!(
        request.selection("tenant", "scope").unwrap(),
        vec![uri.clone()]
    );
    assert!(request.selection("tenant", "other").is_err());
    request.uris.push(uri.clone());
    assert!(request.selection("tenant", "scope").is_err());
    assert!(IMAGE
        .replace("/direct/", "/inline/")
        .parse::<ArtifactUri>()
        .is_err());
    let result = ArtifactReadResult::Ready(PreparedArtifactRead {
        uri,
        url: "https://localhost/example".into(),
        lease: "private".into(),
    });
    assert!(!format!("{result:?}").contains("private"));
    let wire = serde_json::to_value(&result).unwrap();
    assert_eq!(wire["status"], "ready");
    assert_eq!(
        serde_json::from_value::<ArtifactReadResult>(wire).unwrap(),
        result
    );
}

#[test]
fn limits_do_not_substitute_for_exact_length_or_content_type() {
    let meta = IMAGE
        .parse::<ArtifactUri>()
        .unwrap()
        .as_proxy()
        .unwrap()
        .metadata()
        .clone();
    assert!(meta.size_bytes().is_none());
    for (max_bytes, mime) in [
        (0, "image/webp"),
        (1048577, "image/webp"),
        (10, "image/svg+xml"),
        (1, "image/png"),
    ] {
        assert!(meta
            .clone()
            .with_bounded_read(artifact_api::BoundedRead {
                max_bytes,
                mime_types: vec![mime.into()]
            })
            .is_err());
    }
}

#[test]
fn cancellation_is_bounded_and_registration_failures_are_unambiguous() {
    use artifact_api::{
        CancelArtifactReadsRequest, RegisterArtifactProxyResults, RegistrationOutcome,
    };
    let id = "read_EREREREREREREREREREREQ_31".to_owned();
    let check = |ids| CancelArtifactReadsRequest { ids }.validate().is_ok();
    assert!(check(vec![id.clone(); 32]));
    assert!(!check(vec![]));
    assert!(!check(vec![id.clone(); 33]));
    for bad in ["32", "01", "-1", "z", ""] {
        assert!(!check(vec![id.replace("_31", &format!("_{bad}"))]));
    }
    let mut wire = serde_json::json!({"items":[{"uri": IMAGE},{"problem":{"code":"NOT_FOUND"}}]});
    let results: RegisterArtifactProxyResults = serde_json::from_value(wire.clone()).unwrap();
    assert!(matches!(
        results.items[0],
        RegistrationOutcome::Registered(_)
    ));
    assert!(matches!(
        results.items[1],
        RegistrationOutcome::Failed { .. }
    ));
    assert_eq!(serde_json::to_value(results).unwrap(), wire);
    wire["items"][1]["uri"] = IMAGE.into();
    assert!(serde_json::from_value::<RegisterArtifactProxyResults>(wire).is_err());
}

#[test]
fn registration_checks_metadata_against_the_full_read_bound() {
    let validate = |max_bytes: u64, mime, policy| {
        serde_json::from_value::<artifact_api::RegisterArtifactProxyItem>(serde_json::json!({
            "proxy": {"source": "media", "path": "/preview", "variant": "thumb", "policy": policy,
                "kind": "IMAGE", "mimeType": "image/jpeg", "sizeBytes": 2048},
            "bounded": {"maxBytes": max_bytes, "mimeTypes": [mime]}
        }))
        .unwrap()
        .metadata()
    };
    assert!(validate(4096, "image/jpeg", "direct").is_ok());
    assert!(validate(1024, "image/jpeg", "direct").is_err());
    assert!(validate(4096, "image/png", "direct").is_err());
    assert!(validate(4096, "audio/mpeg", "direct").is_err());
    assert!(validate(4096, "image/jpeg", "inline").is_err());
}
