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
