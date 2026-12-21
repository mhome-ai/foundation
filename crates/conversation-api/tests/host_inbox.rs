use conversation_api::execution::{
    AgentCommand,
    wire::{InboxDependency, InboxMessage, InboxPayload},
};
use serde_json::Value;

fn corpus() -> Value {
    serde_json::from_str(include_str!("../fixtures/host-inbox/conformance.json")).unwrap()
}

fn fixture(name: &str) -> InboxMessage {
    let value = corpus()["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()["value"]
        .clone();
    InboxMessage::decode_json(&value.to_string()).unwrap()
}

#[test]
fn shared_corpus_matches_rust_schema_and_canonical_roundtrip() {
    let schema = jsonschema::validator_for(
        &serde_json::from_str::<Value>(include_str!(
            "../schema/execution/host-inbox.v2.schema.json"
        ))
        .unwrap(),
    )
    .unwrap();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for case in corpus()[group].as_array().unwrap() {
            let value = &case["value"];
            let parsed = InboxMessage::decode_json(&value.to_string());
            assert_eq!(schema.is_valid(value), expected, "schema: {}", case["name"]);
            assert_eq!(
                parsed.is_ok(),
                expected,
                "Rust: {}: {parsed:?}",
                case["name"]
            );
            if let Ok(parsed) = parsed {
                assert_eq!(
                    serde_json::to_value(parsed).unwrap(),
                    *value,
                    "{}",
                    case["name"]
                );
            }
        }
    }
}

#[test]
fn embedded_execution_definitions_do_not_drift() {
    let schema: Value = serde_json::from_str(include_str!(
        "../schema/execution/host-inbox.v2.schema.json"
    ))
    .unwrap();
    let envelope: Value =
        serde_json::from_str(include_str!("../schema/execution/envelope.v2.schema.json")).unwrap();
    for (name, value) in schema["$defs"].as_object().unwrap() {
        if !name.starts_with("inbox_") {
            assert_eq!(value, &envelope["$defs"][name], "{name}");
        }
    }
}

#[test]
fn shared_dependency_names_match_storage_and_wire_spelling() {
    let schema: Value = serde_json::from_str(include_str!(
        "../schema/execution/host-inbox.v2.schema.json"
    ))
    .unwrap();
    let names: Vec<_> = InboxDependency::BASELINE
        .iter()
        .map(|section| section.key())
        .collect();
    assert_eq!(
        serde_json::to_value(&names).unwrap(),
        schema["$defs"]["inbox_dependency"]["oneOf"][0]["enum"]
    );
    for section in InboxDependency::BASELINE {
        assert_eq!(serde_json::to_value(&section).unwrap(), section.key());
    }
}

#[test]
fn freshness_check_requires_a_matching_previous_snapshot_and_session() {
    let mut request = fixture("check-freshness");
    request.validate_for_session("agent-session-1").unwrap();
    assert!(request.validate_for_session("other-session").is_err());
    fixture("refreshed")
        .validate_response_to(&request, "agent-session-1")
        .unwrap();
    let InboxPayload::Refresh {
        previous: Some(previous),
        refresh_all,
        dependencies,
        ..
    } = &mut request.payload
    else {
        panic!("expected a warm refresh");
    };
    assert!(!*refresh_all && dependencies.is_empty());
    previous.authority.space.space_id = "other-space".into();
    assert!(request.validate().is_err());
}

#[test]
fn only_storage_and_fact_requests_have_responses_never_notifications() {
    let names = [
        "notify",
        "load",
        "loaded",
        "refresh",
        "refreshed",
        "commit",
        "committed",
        "spill",
        "stored",
        "failed",
    ];
    for request_name in names {
        for response_name in names {
            let request = fixture(request_name);
            let response = fixture(response_name);
            let expected = matches!(
                (request_name, response_name),
                ("load", "loaded" | "failed")
                    | ("refresh", "refreshed" | "failed")
                    | ("commit", "committed" | "failed")
                    | ("spill", "stored" | "failed")
            );
            assert_eq!(
                response
                    .validate_response_to(&request, "agent-session-1")
                    .is_ok(),
                expected,
                "{request_name} -> {response_name}"
            );
        }
    }
    let value = serde_json::to_value(fixture("notify").payload).unwrap();
    assert!(serde_json::from_value::<AgentCommand>(value).is_err());
}

#[test]
fn stale_sessions_and_unrelated_requests_cannot_complete_preparation() {
    let request = fixture("load");
    let mut reply = fixture("loaded");
    assert!(
        reply
            .validate_response_to(&request, "another-session")
            .is_err()
    );
    reply.request_id = "another-request".into();
    assert!(
        reply
            .validate_response_to(&request, "agent-session-1")
            .is_err()
    );
    reply = fixture("loaded");
    reply.agent_session_id = "old-session".into();
    assert!(
        reply
            .validate_response_to(&request, "agent-session-1")
            .is_err()
    );
}

#[test]
fn another_users_or_spaces_snapshot_cannot_enter_a_thread() {
    for kind in ["loaded", "refreshed"] {
        for field in ["user", "space"] {
            let mut reply = fixture(kind);
            let snapshot = match &mut reply.payload {
                InboxPayload::Loaded { state } => state.snapshot.as_mut().unwrap(),
                InboxPayload::Refreshed { snapshot } => snapshot,
                _ => unreachable!(),
            };
            if field == "space" {
                snapshot.authority.space.space_id = "other-space".into();
            } else {
                snapshot.authority.audience = conversation_api::execution::ContextAudience::User {
                    user_id: "other-user".into(),
                };
            }
            let request = fixture(if kind == "loaded" { "load" } else { "refresh" });
            assert!(
                reply
                    .validate_response_to(&request, "agent-session-1")
                    .is_err()
            );
        }
    }
}

#[test]
fn private_notifications_cannot_target_a_group_or_another_owner() {
    let mut notification = fixture("notify");
    let InboxPayload::Notify { target, .. } = &mut notification.payload else {
        unreachable!()
    };
    target.surface_id = conversation_api::ConversationSurface::client_group("group").unwrap();
    assert!(notification.validate().is_err());
    let InboxPayload::Notify { target, .. } = &mut notification.payload else {
        unreachable!()
    };
    target.surface_id =
        conversation_api::ConversationSurface::client_personal("other-user").unwrap();
    assert!(notification.validate().is_err());
}

#[test]
fn commit_and_refresh_revalidate_their_input_authority() {
    for name in ["commit", "refresh"] {
        let mut request = fixture(name);
        let context = match &mut request.payload {
            InboxPayload::Commit { context, .. } | InboxPayload::Refresh { context, .. } => context,
            _ => unreachable!(),
        };
        context.space.space_id = "other-space".into();
        assert!(request.validate().is_err());
    }
}

#[test]
fn spill_is_bound_to_durable_thread_authority_without_requiring_a_live_run() {
    let request = fixture("spill");
    let value = serde_json::to_value(&request).unwrap();
    assert!(value["payload"].get("dispatch_id").is_none());
    assert!(value["payload"].get("context").is_none());
    assert!(
        fixture("stored")
            .validate_response_to(&request, "agent-session-1")
            .is_ok()
    );
    // Storage authorization must still independently verify this target; shape grants no access.
    assert!(request.validate_for_session("old-session").is_err());
}

#[test]
fn raw_decode_rejects_trailing_documents_duplicate_fields_and_nested_unknowns() {
    let request = serde_json::to_string(&fixture("load")).unwrap();
    assert!(InboxMessage::decode_json(&format!("{request} {{}}")).is_err());
    assert!(
        InboxMessage::decode_json(&request.replacen(
            "\"version\":2",
            "\"version\":2,\"version\":2",
            1
        ))
        .is_err()
    );
    let mut value = serde_json::to_value(fixture("load")).unwrap();
    value["payload"]["context"]["actor"]["extra"] = true.into();
    assert!(InboxMessage::decode_json(&value.to_string()).is_err());
    let notify = serde_json::to_string(&fixture("notify")).unwrap();
    let duplicate = notify.replace(
        "\"space_metadata\":\"token-hot\"",
        "\"space_metadata\":\"first\",\"space_metadata\":\"second\"",
    );
    assert!(InboxMessage::decode_json(&duplicate).is_err());
}

#[test]
fn connection_dependencies_are_distinct_and_bounded_without_broad_aliases() {
    use conversation_api::execution::wire::MAX_INBOX_DEPENDENCIES;
    let mut notification = fixture("notify");
    let InboxPayload::Notify { changes, .. } = &mut notification.payload else {
        unreachable!()
    };
    changes.clear();
    for n in 0..MAX_INBOX_DEPENDENCIES {
        changes.insert(
            InboxDependency::IntegrationConnection(format!("connection-{n}")),
            "token".into(),
        );
    }
    let raw = serde_json::to_string(&notification).unwrap();
    assert_eq!(InboxMessage::decode_json(&raw).unwrap(), notification);
    let InboxPayload::Notify { changes, .. } = &mut notification.payload else {
        unreachable!()
    };
    changes.insert(InboxDependency::SpaceMetadata, "token".into());
    assert!(notification.validate().is_err());
    assert!(InboxMessage::decode_json(&serde_json::to_string(&notification).unwrap()).is_err());

    for key in [
        "home",
        "space_integrations",
        "integration_connection:",
        "integration_connection:../a",
    ] {
        assert!(InboxDependency::parse(key).is_err(), "{key}");
    }
    assert!(
        InboxDependency::IntegrationConnection("bad/id".into())
            .validate()
            .is_err()
    );
}
