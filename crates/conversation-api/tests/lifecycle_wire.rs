use conversation_api::execution::wire::{LifecycleMessage, LifecyclePayload};
use serde_json::{Value, json};

fn corpus() -> Value {
    serde_json::from_str(include_str!("../fixtures/lifecycle/conformance.json")).unwrap()
}

fn fixture(name: &str) -> LifecycleMessage {
    let fixtures = corpus();
    let value = &fixtures["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .unwrap()["value"];
    LifecycleMessage::decode_json(&value.to_string()).unwrap()
}

#[test]
fn shared_corpus_agrees_with_schema_and_rust_and_serializes_canonically() {
    let schema = jsonschema::validator_for(
        &serde_json::from_str::<Value>(include_str!(
            "../schema/execution/lifecycle.v1.schema.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let fixtures = corpus();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for case in fixtures[group].as_array().unwrap() {
            let value = &case["value"];
            let name = &case["name"];
            assert_eq!(schema.is_valid(value), expected, "schema: {name}");
            let parsed = LifecycleMessage::decode_json(&value.to_string());
            assert_eq!(parsed.is_ok(), expected, "Rust: {name}: {parsed:?}");
            if let Ok(message) = parsed {
                assert_eq!(serde_json::to_value(message).unwrap(), *value, "{name}");
            }
        }
    }
}

#[test]
fn every_command_accepts_only_its_terminal_response_kinds() {
    let names = [
        "drain-process",
        "freeze-space",
        "release-space",
        "quiesced",
        "released",
        "rejected",
        "uncertain-writes",
        "internal-error",
    ];
    for command in names {
        let request = fixture(command);
        for response in names {
            let reply = fixture(response);
            let expected = match command {
                "drain-process" | "freeze-space" => matches!(
                    response,
                    "quiesced" | "rejected" | "uncertain-writes" | "internal-error"
                ),
                "release-space" => matches!(
                    response,
                    "released" | "rejected" | "uncertain-writes" | "internal-error"
                ),
                _ => false,
            };
            assert_eq!(
                reply
                    .validate_response_to(&request, "agent-session-3")
                    .is_ok(),
                expected,
                "{command} -> {response}"
            );
        }
    }
}

#[test]
fn old_sessions_and_unrelated_requests_cannot_complete_pending_work() {
    let request = fixture("freeze-space");
    let reply = fixture("quiesced");
    assert!(
        reply
            .validate_response_to(&request, "agent-session-4")
            .is_err()
    );
    assert!(request.validate_for_session("agent-session-4").is_err());
    assert!(request.validate_for_session("agent-session-3").is_ok());

    let mut wrong_request = request.clone();
    wrong_request.request_id = "another-control".into();
    assert!(
        reply
            .validate_response_to(&wrong_request, "agent-session-3")
            .is_err()
    );

    let mut stale_reply = reply.clone();
    stale_reply.agent_session_id = "agent-session-2".into();
    assert!(
        stale_reply
            .validate_response_to(&request, "agent-session-3")
            .is_err()
    );

    let mut stale_request = request.clone();
    stale_request.agent_session_id = "agent-session-2".into();
    assert!(
        reply
            .validate_response_to(&stale_request, "agent-session-3")
            .is_err()
    );
}

#[test]
fn typed_messages_are_revalidated_before_accepting_a_reply() {
    let mut request = fixture("freeze-space");
    let mut reply = fixture("quiesced");
    reply.version = 2;
    assert!(
        reply
            .validate_response_to(&request, "agent-session-3")
            .is_err()
    );
    reply.version = 1;
    let LifecyclePayload::FreezeSpace { maintenance } = &mut request.payload else {
        panic!("expected freeze fixture");
    };
    maintenance.generation = 0;
    assert!(
        reply
            .validate_response_to(&request, "agent-session-3")
            .is_err()
    );
}

#[test]
fn raw_decode_rejects_duplicate_fields_and_trailing_documents() {
    let message = serde_json::to_string(&fixture("drain-process")).unwrap();
    assert!(LifecycleMessage::decode_json(&format!("{message} {{}}")).is_err());
    let duplicate = message.replacen("\"version\":1", "\"version\":1,\"version\":1", 1);
    assert!(LifecycleMessage::decode_json(&duplicate).is_err());
    let mut value = serde_json::to_value(fixture("freeze-space")).unwrap();
    value["payload"]["maintenance"] = json!({"space_id":"home"});
    assert!(LifecycleMessage::decode_json(&value.to_string()).is_err());
}
