use core_api::client_identity::{AuthenticatedClient, ClientIdentityError, ClientPrincipal};
use serde_json::json;

fn space_client() -> AuthenticatedClient {
    serde_json::from_value(json!({
        "appClientId": "ac:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5I", "credentialId": "enrollment-2",
        "principal": {"kind": "space", "tenantId": "tenant", "spaceId": "space"}
    }))
    .unwrap()
}

#[test]
fn space_client_has_no_acting_user_and_cannot_switch_target() {
    let client = space_client();
    assert_eq!(client.user_id(), None);
    assert!(client.is_space_client());
    assert!(client.validate_for("tenant", "space").is_ok());
    assert_eq!(
        client.validate_for("tenant", "other"),
        Err(ClientIdentityError::SpaceMismatch)
    );
    assert_eq!(
        client.validate_for("other", "space"),
        Err(ClientIdentityError::SpaceMismatch)
    );
}

#[test]
fn personal_pod_keeps_user_authority_without_a_separate_pod_principal() {
    let client = AuthenticatedClient {
        app_client_id: Some("ac:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5I".into()),
        credential_id: Some("enrollment-2".into()),
        principal: ClientPrincipal::User {
            user_id: "user".into(),
        },
    };
    assert_eq!(client.user_id(), Some("user"));
    assert!(!client.is_space_client());
    // Membership authorization is separate; identity does not pin a user to
    // the Space selected during Pod setup.
    assert!(client.validate_for("tenant", "space").is_ok());
    assert!(client.validate_for("tenant", "another-space").is_ok());
}

#[test]
fn missing_kind_or_legacy_user_field_never_selects_a_user_fallback() {
    for principal in [
        json!({"userId":"user"}),
        json!({"kind":"space","tenantId":"tenant","spaceId":"space","userId":"owner"}),
        json!({"kind":"core","tenantId":"tenant","spaceId":"space"}),
    ] {
        assert!(serde_json::from_value::<AuthenticatedClient>(json!({
            "appClientId":"ac:cfOg8uuJesXVgPuMG1deZLmd_5edf5U5yXtHNAe6S5I", "credentialId":"enrollment", "principal":principal
        }))
        .is_err());
    }
}

#[test]
fn a_space_client_requires_an_enrollment_and_canonical_app_client_id() {
    let mut client = space_client();
    client.credential_id = None;
    assert_eq!(
        client.validate_for("tenant", "space"),
        Err(ClientIdentityError::MissingEnrollment)
    );
    client.credential_id = Some("enrollment".into());
    for invalid in [
        "",
        "C:peer:socket",
        "a:",
        "a:device",
        "ac:device",
        "mc:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "ac:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB",
        "a:a:device",
        "a:p:device",
        "a:device\n",
    ] {
        client.app_client_id = Some(invalid.into());
        assert_eq!(
            client.validate_for("tenant", "space"),
            Err(ClientIdentityError::InvalidIdentifier)
        );
    }
}

#[test]
fn re_enrollment_changes_credential_without_changing_installation_identity() {
    let previous = space_client();
    let mut current = previous.clone();
    current.credential_id = Some("new-enrollment".into());
    assert_eq!(previous.app_client_id, current.app_client_id);
    assert_ne!(previous, current);
    assert_eq!(
        serde_json::to_value(&current).unwrap()["credentialId"],
        "new-enrollment"
    );
}

#[test]
fn empty_user_or_credential_never_becomes_an_anonymous_or_internal_actor() {
    let mut client = space_client();
    client.principal = ClientPrincipal::User {
        user_id: String::new(),
    };
    assert_eq!(
        client.validate_for("tenant", "space"),
        Err(ClientIdentityError::InvalidIdentifier)
    );
    client.principal = ClientPrincipal::User {
        user_id: "user".into(),
    };
    client.credential_id = Some(" ".into());
    assert_eq!(
        client.validate_for("tenant", "space"),
        Err(ClientIdentityError::InvalidIdentifier)
    );
    client.credential_id = None;
    assert!(client.validate_for("tenant", "space").is_ok());
    assert_eq!(
        client.validate_for("", "space"),
        Err(ClientIdentityError::InvalidIdentifier)
    );
}

#[test]
fn space_catalog_survives_new_devices_and_re_enrollment() {
    let first = space_client();
    let mut second = first.clone();
    second.app_client_id = Some("ac:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into());
    second.credential_id = Some("another-enrollment".into());
    assert_eq!(
        first.conversation_surface("tenant", "space"),
        second.conversation_surface("tenant", "space")
    );
    second.credential_id = Some("after-factory-reset".into());
    assert_eq!(
        first.conversation_surface("tenant", "space"),
        second.conversation_surface("tenant", "space")
    );
    second.credential_id = None;
    assert_eq!(
        second.conversation_surface("tenant", "space"),
        Err(ClientIdentityError::MissingEnrollment)
    );
    assert_eq!(
        first.conversation_surface("tenant", "other"),
        Err(ClientIdentityError::SpaceMismatch)
    );
}

#[test]
fn personal_clients_share_user_catalog_without_joining_space_group() {
    let mut client = space_client();
    let group = client.conversation_surface("tenant", "space").unwrap();
    client.principal = ClientPrincipal::User {
        user_id: "alice".into(),
    };
    let personal = client.conversation_surface("tenant", "space").unwrap();
    client.app_client_id = Some("ac:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into());
    assert_eq!(
        personal,
        client.conversation_surface("tenant", "space").unwrap()
    );
    assert_ne!(personal, group);
    client.principal = ClientPrincipal::User {
        user_id: "bob".into(),
    };
    assert_ne!(
        personal,
        client.conversation_surface("tenant", "space").unwrap()
    );
}

#[test]
fn external_session_wire_carries_the_verified_principal_and_rejects_legacy_user_sessions() {
    let session = core_api::AuthenticatedSession {
        tenant_id: "tenant".into(),
        space_id: "space".into(),
        client: space_client(),
        is_test: false,
    };
    let value = serde_json::to_value(&session).unwrap();
    assert_eq!(value["client"]["principal"]["kind"], "space");
    assert!(value.get("userId").is_none());
    let decoded: core_api::AuthenticatedSession = serde_json::from_value(value).unwrap();
    assert_eq!(decoded.client, session.client);
    assert!(
        serde_json::from_value::<core_api::AuthenticatedSession>(json!({
            "tenantId":"tenant", "spaceId":"space", "userId":"owner", "isTest":false
        }))
        .is_err()
    );
}

#[test]
fn web_user_has_no_endpoint_and_cannot_claim_an_enrollment_or_space_principal() {
    let wire = json!({"principal":{"kind":"user","userId":"user"}});
    let mut client: AuthenticatedClient = serde_json::from_value(wire.clone()).unwrap();
    assert!(client.validate_for("tenant", "space").is_ok());
    assert_eq!(serde_json::to_value(&client).unwrap(), wire);
    client.credential_id = Some("enrollment".to_owned());
    assert_eq!(
        client.validate_for("tenant", "space"),
        Err(ClientIdentityError::InvalidIdentifier)
    );

    let mut space = space_client();
    space.app_client_id = None;
    assert_eq!(
        space.validate_for("tenant", "space"),
        Err(ClientIdentityError::InvalidIdentifier)
    );
    space.credential_id = None;
    assert!(space.validate_for("tenant", "space").is_err());
}

#[test]
fn local_registration_carries_the_session_without_login_inputs() {
    let request = core_api::RegisterLocalAppClientRequest {
        ws_id: "ws".into(),
        client_source: "pod".into(),
        session: core_api::AuthenticatedSession {
            tenant_id: "tenant".into(),
            space_id: "space".into(),
            client: space_client(),
            is_test: false,
        },
    };
    let mut wire = serde_json::to_value(&request).unwrap();
    assert_eq!(
        wire,
        json!({"ws_id":"ws","client_source":"pod","session":request.session})
    );
    wire["auth_request"] = json!({"token":"injected","deviceId":"replaced"});
    assert!(serde_json::from_value::<core_api::RegisterLocalAppClientRequest>(wire).is_err());
}

#[test]
fn hub_login_accepts_native_inputs_without_identity_overrides() {
    let request = json!({
        "token":"token","source":"local","clientSource":"ios","spaceId":"space",
        "tenantId":"tenant","hubId":"hub","deviceId":"c8b7a301-3b80-4bf0-8023-5660fad27015"
    });
    assert!(serde_json::from_value::<core_api::AuthRequest>(request.clone()).is_ok());
    for key in ["userId", "principal", "appClientId", "credentialId"] {
        let mut forged = request.clone();
        forged[key] = json!("override");
        assert!(serde_json::from_value::<core_api::AuthRequest>(forged).is_err());
    }
    for (source, device) in [
        ("ios", "phone"),
        ("android", "phone"),
        ("macos", "desktop"),
        ("linux", "desktop"),
        ("windows", "desktop"),
        ("pod", "pod"),
    ] {
        assert_eq!(
            core_api::MwsSource::native_device_type(source),
            Some(device)
        );
    }
    for source in ["web", "pwa", " ios", "IOS", "messaging", "unknown", ""] {
        assert_eq!(core_api::MwsSource::native_device_type(source), None);
    }
}
