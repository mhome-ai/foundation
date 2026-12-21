use core_api::{ErrorResponse, ExceptionCode, ExternalCoreError, HttpPayloadResponse};
use serde_json::{json, Value};

#[test]
fn http_responses_preserve_status_and_every_json_body_shape() {
    for status_code in [200, 201, 400, 401, 403, 404, 409, 413, 429, 500, 503] {
        for body in [
            Value::Null,
            json!("text"),
            json!([1, 2]),
            json!({"error":"busy"}),
        ] {
            let response = HttpPayloadResponse { status_code, body };
            let wire = serde_json::to_value(&response).unwrap();
            assert_eq!(wire["statusCode"], status_code);
            assert_eq!(
                serde_json::from_value::<HttpPayloadResponse>(wire).unwrap(),
                response
            );
        }
    }
}

#[test]
fn domain_errors_preserve_details_across_external_wire() {
    let original = ErrorResponse::new(ExceptionCode::BadRequest, "invalid action")
        .with_details(json!({"issues":[{"field":"volume"}]}));
    let external = ExternalCoreError::from(original.clone());
    let wire = serde_json::to_vec(&external).unwrap();
    let decoded: ExternalCoreError = serde_json::from_slice(&wire).unwrap();
    assert_eq!(ErrorResponse::from(decoded), original);
}

#[test]
fn external_protocol_version_matches_manifest() {
    let manifest: Value = serde_json::from_str(include_str!("../manifest/core.v1.json")).unwrap();
    fn find_version(value: &Value) -> Option<u64> {
        match value {
            Value::Object(fields) => fields
                .get("externalProtocolVersion")
                .and_then(Value::as_u64)
                .or_else(|| fields.values().find_map(find_version)),
            Value::Array(values) => values.iter().find_map(find_version),
            _ => None,
        }
    }
    assert_eq!(
        find_version(&manifest),
        Some(core_api::EXTERNAL_CORE_PROTOCOL_VERSION as u64)
    );
}

#[test]
fn webhook_json_is_json_and_other_bodies_are_exact_utf8_text() {
    use core_api::webhook::decode_body;
    for content_type in [
        "application/json",
        "Application/Problem+Json; charset=utf-8",
    ] {
        assert_eq!(decode_body(content_type, b"null").unwrap(), Value::Null);
        assert_eq!(
            decode_body(content_type, br#"{"volume":12}"#).unwrap(),
            json!({"volume":12})
        );
        assert!(decode_body(content_type, b"{bad").is_err());
    }
    for content_type in ["", "text/xml", "text/plain"] {
        let xml = "<event>音量 &amp; music</event>\n";
        assert_eq!(
            decode_body(content_type, xml.as_bytes()).unwrap(),
            json!(xml)
        );
        assert_eq!(decode_body(content_type, b"").unwrap(), json!(""));
        assert_eq!(
            decode_body(content_type, br#"{"volume":12}"#).unwrap(),
            json!("{\"volume\":12}")
        );
        assert!(decode_body(content_type, &[0xff]).is_err());
    }
}

#[test]
fn token_retrieval_carries_the_original_session_and_rejects_endpoint_only_requests() {
    use core_api::client_identity::{AuthenticatedClient, ClientPrincipal};
    use core_api::{AuthenticatedSession, ServiceCoreInput};
    let id = "ac:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5I";
    let client = AuthenticatedClient {
        principal: ClientPrincipal::User {
            user_id: "alice".into(),
        },
        app_client_id: Some(id.into()),
        credential_id: Some("issued-id".into()),
    };
    let input = ServiceCoreInput::IssueLocalSessionToken {
        session: AuthenticatedSession {
            tenant_id: "tenant".into(),
            space_id: "space".into(),
            is_test: true,
            client: client.clone(),
        },
    };
    let wire = serde_json::to_value(input).unwrap();
    let ServiceCoreInput::IssueLocalSessionToken { session } =
        serde_json::from_value(wire).unwrap()
    else {
        panic!("lost session")
    };
    assert_eq!(session.client, client);
    assert_eq!(session.tenant_id, "tenant");
    assert_eq!(session.space_id, "space");
    assert!(session.is_test);
    let legacy = serde_json::json!({"IssueLocalSessionToken": {
        "tenant_id": "tenant", "space_id": "space", "user_id": "alice", "app_client_id": id
    }});
    assert!(serde_json::from_value::<ServiceCoreInput>(legacy).is_err());
}
