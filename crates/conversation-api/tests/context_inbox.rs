use conversation_api::execution::{
    wire::{self, Envelope, Payload},
    *,
};
use serde_json::Value;

fn corpus() -> Value {
    serde_json::from_str(include_str!("../fixtures/context-inbox/conformance.json")).unwrap()
}
fn fixture(name: &str) -> Value {
    corpus()["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .unwrap()["value"]
        .clone()
}
fn snapshot() -> ContextSnapshot {
    serde_json::from_value(fixture("snapshot")).unwrap()
}
fn boundary() -> ContextBoundary {
    serde_json::from_value(fixture("personal-boundary")).unwrap()
}
fn invocation() -> InvocationContext {
    serde_json::from_value(
        fixture("enqueue-owner-prepared")["payload"]["payload"]["command"]["context"].clone(),
    )
    .unwrap()
}
fn typed_valid(definition: &str, value: &Value) -> bool {
    macro_rules! valid {
        ($ty:ty) => {
            serde_json::from_value::<$ty>(value.clone()).is_ok_and(|v| v.validate().is_ok())
        };
    }
    match definition {
        "context_snapshot" => valid!(ContextSnapshot),
        "context_boundary" => valid!(ContextBoundary),
        "context_cursor" => valid!(ContextCursor),
        "envelope" => Envelope::decode_json(&value.to_string()).is_ok(),
        _ => panic!("unhandled corpus definition {definition}"),
    }
}
#[test]
fn shared_corpus_agrees_with_rust_and_json_schema() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/execution/envelope.v2.schema.json")).unwrap();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for case in corpus()[group].as_array().unwrap() {
            let definition = case["definition"].as_str().unwrap();
            let mut selected = schema.clone();
            selected["$ref"] = format!("#/$defs/{definition}").into();
            assert_eq!(
                jsonschema::validator_for(&selected)
                    .unwrap()
                    .is_valid(&case["value"]),
                expected,
                "schema: {}",
                case["name"]
            );
            assert_eq!(
                typed_valid(definition, &case["value"]),
                expected,
                "Rust: {}",
                case["name"]
            );
        }
    }
}
#[test]
fn standalone_context_schema_matches_execution_embedding() {
    let schema: Value = serde_json::from_str(include_str!(
        "../schema/execution/context-inbox.v1.schema.json"
    ))
    .unwrap();
    let envelope: Value =
        serde_json::from_str(include_str!("../schema/execution/envelope.v2.schema.json")).unwrap();
    for (name, value) in schema["$defs"].as_object().unwrap() {
        assert_eq!(value, &envelope["$defs"][name], "{name}");
    }
}
#[test]
fn private_context_never_enters_other_users_spaces_or_group_history() {
    let authority = snapshot().authority;
    let original = invocation();
    assert!(authority.validate_for(&original).is_ok());
    let mut changed = original.clone();
    changed.space.tenant_id = Some("other-tenant".into());
    assert!(authority.validate_for(&changed).is_err());
    changed = original.clone();
    changed.actor = Actor::user("other-user", None);
    changed.surface_id = ConversationSurface::client_personal("other-user").unwrap();
    assert!(authority.validate_for(&changed).is_err());
    changed = original;
    changed.surface_id = ConversationSurface::client_group("family").unwrap();
    assert!(authority.validate_for(&changed).is_err());
    assert!(
        ContextAuthority {
            audience: ContextAudience::Space,
            ..authority
        }
        .validate_for(&changed)
        .is_ok()
    );
}
#[test]
fn private_messaging_snapshot_requires_independent_owner_evidence() {
    let owner = UserId::new("alice");
    let mut authority = snapshot().authority;
    authority.audience = ContextAudience::User {
        user_id: owner.clone(),
    };
    let key = ThreadKey {
        scope: invocation().space,
        surface_id: ConversationSurface::messaging_personal(
            "telegram",
            "account",
            "alice-chat",
            None,
        )
        .unwrap(),
        thread_id: invocation().thread_id,
    };
    assert!(authority.validate_for_thread(&key, None).is_err());
    assert!(authority.validate_for_thread(&key, Some(&owner)).is_ok());
    for invalid in ["", " ", "alice\n", "bob"] {
        assert!(
            authority
                .validate_for_thread(&key, Some(&UserId::new(invalid)))
                .is_err()
        );
    }
    for foreign in [
        SpaceContext {
            space_id: "other-home".into(),
            ..key.scope.clone()
        },
        SpaceContext {
            tenant_id: Some("other-tenant".into()),
            ..key.scope.clone()
        },
    ] {
        assert!(
            authority
                .validate_for_thread(
                    &ThreadKey {
                        scope: foreign,
                        ..key.clone()
                    },
                    Some(&owner)
                )
                .is_err()
        );
    }
    // An input claiming a matching actor does not establish the independently stored owner.
    let mut claimed = invocation();
    claimed.surface_id = key.surface_id.clone();
    claimed.actor = Actor::user("alice", None);
    assert!(authority.validate_for(&claimed).is_ok());
    assert!(authority.validate_for_thread(&key, None).is_err());
}
#[test]
fn encoded_personal_owners_and_group_privacy_remain_enforced() {
    let authority = snapshot().authority;
    let ContextAudience::User { user_id: owner } = &authority.audience else {
        panic!("personal fixture")
    };
    let mut key = ThreadKey {
        scope: invocation().space,
        surface_id: invocation().surface_id,
        thread_id: invocation().thread_id,
    };
    for surface in [
        ConversationSurface::client_personal(owner.as_str()).unwrap(),
        ConversationSurface::node("pod", "pod-id", "endpoint", owner.as_str()).unwrap(),
    ] {
        key.surface_id = surface;
        assert!(authority.validate_for_thread(&key, None).is_ok());
        assert!(authority.validate_for_thread(&key, Some(owner)).is_ok());
        assert!(
            authority
                .validate_for_thread(&key, Some(&UserId::new("other-user")))
                .is_err()
        );
    }
    for surface in [
        ConversationSurface::client_group("family").unwrap(),
        ConversationSurface::messaging_group("telegram", "account", "family-chat", None).unwrap(),
    ] {
        key.surface_id = surface;
        assert!(authority.validate_for_thread(&key, None).is_err());
        assert!(authority.validate_for_thread(&key, Some(owner)).is_err());
    }
    assert!(
        ContextAuthority {
            audience: ContextAudience::Space,
            ..authority
        }
        .validate_for_thread(&key, None)
        .is_ok()
    );
}
#[test]
fn owner_prepared_steering_preserves_each_inputs_boundary_and_order() {
    let context = invocation();
    let input = SteeringInput {
        request_id: "first".into(),
        actor: context.actor.clone(),
        message: Message::text(MessageRole::User, "hello"),
        context_boundary: Some(boundary()),
    };
    let mut later = input.clone();
    later.request_id = "second".into();
    later.context_boundary.as_mut().unwrap().sequence += 1;
    assert!(
        AgentCommand::Steer {
            context: context.clone(),
            inputs: vec![input.clone(), later.clone()]
        }
        .validate_context_inputs()
        .is_ok()
    );
    assert!(
        AgentCommand::Steer {
            context: context.clone(),
            inputs: vec![later.clone(), input.clone()]
        }
        .validate_context_inputs()
        .is_err()
    );
    later.context_boundary = None;
    assert!(
        AgentCommand::Steer {
            context,
            inputs: vec![input, later]
        }
        .validate_context_inputs()
        .is_err()
    );
}
#[test]
fn owner_attaches_facts_after_wire_admission_and_preserves_them_in_private_storage() {
    let envelope = Envelope::decode_json(wire::ENQUEUE_FIXTURE).unwrap();
    let Payload::Command(request) = envelope.payload else {
        panic!("command")
    };
    let mut command: AgentCommand = request.command.into();
    let AgentCommand::Enqueue {
        context_boundary, ..
    } = &mut command
    else {
        panic!("enqueue")
    };
    assert!(context_boundary.is_none());
    *context_boundary = Some(boundary());
    assert!(command.validate_context_inputs().is_ok());
    let AgentCommand::Enqueue {
        context,
        message,
        options,
        context_boundary,
    } = command
    else {
        unreachable!()
    };
    let queued = QueuedRun {
        context,
        message,
        options,
        context_boundary,
    };
    let decoded =
        stored::queued_run::from_str(&stored::queued_run::to_string(&queued).unwrap()).unwrap();
    assert_eq!(decoded, queued);
    assert_eq!(
        decoded
            .context_boundary
            .unwrap()
            .snapshot
            .context
            .home_timezone,
        "Asia/Shanghai"
    );
}
#[test]
fn durable_events_have_no_context_consumption_receipt() {
    let event = DurableEvent {
        id: "event".into(),
        sequence: 1,
        context: invocation(),
        event: AgentEvent::Started,
    };
    assert_eq!(
        stored::event::from_str(&stored::event::to_string(&event).unwrap()).unwrap(),
        event
    );
    let mut canonical = serde_json::to_value(&event).unwrap();
    canonical["context_receipt"] = Value::Null;
    assert!(serde_json::from_value::<DurableEvent>(canonical).is_err());
    let mut stored: Value =
        serde_json::from_str(&stored::event::to_string(&event).unwrap()).unwrap();
    stored["context_receipt"] = Value::Null;
    assert!(stored::event::from_str(&stored.to_string()).is_err());
}
#[test]
fn duplicate_fields_and_trailing_documents_are_rejected() {
    let raw = wire::ENQUEUE_FIXTURE;
    assert!(Envelope::decode_json(&format!("{raw} {{}}")).is_err());
    let duplicate = raw.replacen("\"version\": 2", "\"version\": 2, \"version\": 2", 1);
    assert_ne!(duplicate, raw);
    assert!(Envelope::decode_json(&duplicate).is_err());
}
