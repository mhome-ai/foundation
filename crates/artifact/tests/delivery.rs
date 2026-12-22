use artifact_api::{
    ArtifactDeliveryOptions, ArtifactDeliveryRoute, ArtifactDeliveryTransport, ArtifactNativeRoute,
    ArtifactUriRequest, DeleteArtifactRequest, ExternalResolveArtifactRequest, HostTlsPublicKey,
    ResolveArtifactRequest,
};
use serde_json::json;

const VALID_P256_X: &str = "axfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpY";
const VALID_P256_Y: &str = "T-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU";

#[test]
fn delivery_is_resolve_only_and_omission_preserves_the_old_request() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/artifact-resolve.conformance.json"
    ))
    .unwrap();
    let uri = fixture["valid"][0]["value"]["uri"].as_str().unwrap();
    let old = json!({"uri": uri});
    let parsed: ResolveArtifactRequest = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(parsed.delivery, None);
    assert_eq!(serde_json::to_value(parsed).unwrap(), old);
    let delete_schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/artifact-delete-request.v1.schema.json"
    ))
    .unwrap();
    let validator = jsonschema::validator_for(&delete_schema).unwrap();
    assert!(validator.is_valid(&old));
    assert!(serde_json::from_value::<ArtifactUriRequest>(old.clone()).is_ok());
    assert!(serde_json::from_value::<ExternalResolveArtifactRequest>(old).is_ok());

    for (route, expected) in [
        ("local", ArtifactDeliveryRoute::Local),
        ("cloud", ArtifactDeliveryRoute::Cloud),
    ] {
        let input = json!({"uri": uri, "delivery": {"transport": "https", "route": route}});
        let parsed: ResolveArtifactRequest = serde_json::from_value(input.clone()).unwrap();
        let options = parsed.delivery.clone().unwrap();
        assert_eq!(options.transport(), ArtifactDeliveryTransport::Https);
        assert_eq!(options, ArtifactDeliveryOptions::Https { route: expected });
        assert_eq!(serde_json::to_value(parsed).unwrap(), input);
        assert!(!validator.is_valid(&input));
        assert!(serde_json::from_value::<DeleteArtifactRequest>(input).is_err());
    }

    let proxy_uri = fixture["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "request-native-auto-proxy-direct")
        .unwrap()["value"]["uri"]
        .as_str()
        .unwrap();
    let proxy_delete = json!({"uri": proxy_uri});
    assert!(!validator.is_valid(&proxy_delete));
    assert!(serde_json::from_value::<DeleteArtifactRequest>(proxy_delete.clone()).is_err());
    assert!(serde_json::from_value::<ExternalResolveArtifactRequest>(proxy_delete).is_err());

    for (route, expected) in [
        ("auto", ArtifactNativeRoute::Auto),
        ("local", ArtifactNativeRoute::Local),
        ("p2p", ArtifactNativeRoute::P2p),
    ] {
        let input = json!({
            "uri": proxy_uri,
            "delivery": {
                "transport": "native",
                "route": route,
                "clientKey": {
                    "x": VALID_P256_X,
                    "y": VALID_P256_Y
                }
            }
        });
        let parsed: ResolveArtifactRequest = serde_json::from_value(input.clone()).unwrap();
        let options = parsed.delivery.clone().unwrap();
        assert_eq!(options.transport(), ArtifactDeliveryTransport::Native);
        assert_eq!(
            options,
            ArtifactDeliveryOptions::Native {
                route: expected,
                client_key: HostTlsPublicKey {
                    x: VALID_P256_X.to_string(),
                    y: VALID_P256_Y.to_string(),
                },
            }
        );
        assert!(parsed.reference().unwrap().is_proxy());
        assert_eq!(serde_json::to_value(parsed).unwrap(), input);
    }
}
