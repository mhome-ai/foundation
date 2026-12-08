use conversation_api::execution::{
    wire::{Envelope, Payload},
    *,
};
use serde_json::{Value, json};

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
fn update() -> ContextUpdate {
    serde_json::from_value(fixture("clear-memory")).unwrap()
}
fn invocation() -> InvocationContext {
    serde_json::from_value(
        fixture("enqueue-boundary")["payload"]["payload"]["command"]["context"].clone(),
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
        "context_update" => valid!(ContextUpdate),
        "context_boundary" => valid!(ContextBoundary),
        "context_cursor" => valid!(ContextCursor),
        "context_receipt" => valid!(ContextReceipt),
        "operational_context_delta" => valid!(OperationalContextDelta),
        "envelope" => Envelope::decode_json(&value.to_string()).is_ok(),
        _ => panic!("unhandled corpus definition {definition}"),
    }
}

#[test]
fn shared_corpus_agrees_with_rust_and_json_schema() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/execution/envelope.v1.schema.json")).unwrap();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for case in corpus()[group].as_array().unwrap() {
            let definition = case["definition"].as_str().unwrap();
            let mut selected = schema.clone();
            selected["$ref"] = format!("#/$defs/{definition}").into();
            let validator = jsonschema::validator_for(&selected).unwrap();
            assert_eq!(
                validator.is_valid(&case["value"]),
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
        serde_json::from_str(include_str!("../schema/execution/envelope.v1.schema.json")).unwrap();
    for (name, value) in schema["$defs"].as_object().unwrap() {
        assert_eq!(value, &envelope["$defs"][name], "{name}");
    }
}

#[test]
fn cumulative_update_replaces_changed_sections_and_preserves_all_others() {
    let base = snapshot();
    let next = update().apply_to(&base).unwrap();
    assert!(next.context.memory.is_empty());
    let mut expected = base.context.clone();
    expected.memory.clear();
    assert_eq!(next.context, expected);
    assert_eq!(next.cursor.sequence, 3);
    assert_eq!(base.context.memory, "Do not change the nursery lights.");
    let mut jump = update();
    jump.to.sequence = 1000;
    assert_eq!(jump.apply_to(&base).unwrap().cursor.sequence, 1000);
}

#[test]
fn update_rejects_wrong_authority_base_epoch_and_order_without_mutating_base() {
    let base = snapshot();
    for case in 0..6 {
        let mut delta = update();
        match case {
            0 => delta.authority.space.space_id = "other-home".into(),
            1 => {
                delta.authority.audience = ContextAudience::User {
                    user_id: "other-user".into(),
                }
            }
            2 => delta.from.sequence = 1,
            3 => delta.to.epoch = "new-epoch".into(),
            4 => delta.to.sequence = delta.from.sequence,
            5 => delta.to.sequence = 1,
            _ => unreachable!(),
        }
        assert!(delta.apply_to(&base).is_err(), "case {case}");
    }
    assert_eq!(base, snapshot());
}

#[test]
fn changed_generation_requires_payload_and_same_generation_cannot_change_values() {
    let mut delta = update();
    delta.delta.memory = None;
    assert!(delta.apply_to(&snapshot()).is_err());
    delta = update();
    delta.delta.generation.memory = snapshot().generation.memory;
    assert!(delta.apply_to(&snapshot()).is_err());
    delta.delta.memory = Some(snapshot().context.memory);
    assert!(delta.apply_to(&snapshot()).is_ok());
}

#[test]
fn timezone_and_units_are_atomic_including_explicit_empty_units() {
    let delta: ContextUpdate = serde_json::from_value(fixture("atomic-home-update")).unwrap();
    let next = delta.apply_to(&snapshot()).unwrap();
    assert_eq!(next.context.home_timezone, "America/New_York");
    assert!(next.context.display_units.is_empty());
    assert_eq!(next.context.user_space, "Home: New York");
    let mut same_generation = delta.clone();
    same_generation.delta.generation.user_space = snapshot().generation.user_space;
    same_generation.delta.user_space = Some(snapshot().context.user_space);
    assert!(same_generation.apply_to(&snapshot()).is_err());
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
    let shared = ContextAuthority {
        audience: ContextAudience::Space,
        ..authority
    };
    assert!(shared.validate_for(&changed).is_ok());
}

#[test]
fn receipts_allow_exact_retries_and_coalesced_gaps_but_reject_backdating() {
    let old = boundary().receipt();
    assert!(old.validate_after(&old).is_ok());
    let mut next = old.clone();
    next.sequence += 10;
    assert!(next.validate_after(&old).is_ok());
    next.cursor.sequence += 1;
    assert!(next.validate_after(&old).is_ok());
    assert!(old.validate_after(&next).is_err());
    next.sequence = old.sequence;
    assert!(next.validate_after(&old).is_err());
    next.sequence += 1;
    next.cursor.epoch = "restart".into();
    assert!(next.validate_after(&old).is_err());
}

#[test]
fn passive_context_command_cannot_carry_execution_or_recovery_metadata() {
    let value = fixture("passive-context-update");
    let initial = fixture("enqueue-boundary");
    for key in [
        "llm_plan",
        "context_generation",
        "base_checkpoint",
        "abandoned_run_id",
    ] {
        let mut changed = value.clone();
        changed["payload"]["payload"][key] = match key {
            "base_checkpoint" => {
                json!({"object_key":"object", "sha256":"a".repeat(64), "format_version":8})
            }
            "abandoned_run_id" => json!("old-run"),
            _ => initial["payload"]["payload"][key].clone(),
        };
        assert!(
            Envelope::decode_json(&changed.to_string()).is_err(),
            "{key}"
        );
    }
}

#[test]
fn boundary_generation_must_match_the_frozen_dispatch_generation() {
    let mut value = fixture("enqueue-boundary");
    value["payload"]["payload"]["context_generation"]["memory"] = "future-value".into();
    assert!(Envelope::decode_json(&value.to_string()).is_err());
}

#[test]
fn steering_keeps_each_inputs_boundary_and_rejects_reordered_or_mixed_batches() {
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
    let good = AgentCommand::Steer {
        context: context.clone(),
        inputs: vec![input.clone(), later.clone()],
    };
    assert!(good.validate_context_inputs().is_ok());
    let bad = AgentCommand::Steer {
        context: context.clone(),
        inputs: vec![later.clone(), input.clone()],
    };
    assert!(bad.validate_context_inputs().is_err());
    later.context_boundary = None;
    let mixed = AgentCommand::Steer {
        context,
        inputs: vec![input, later],
    };
    assert!(mixed.validate_context_inputs().is_err());
}

#[test]
fn event_and_commit_receipts_must_agree_and_survive_private_storage() {
    let context = invocation();
    let key = ThreadKey {
        scope: context.space,
        surface_id: context.surface_id,
        thread_id: context.thread_id,
    };
    let event = DurableEvent {
        id: "event".into(),
        sequence: 1,
        context: invocation(),
        event: AgentEvent::Started,
        context_receipt: Some(boundary().receipt()),
    };
    let stored = stored::event::to_string(&event).unwrap();
    assert_eq!(stored::event::from_str(&stored).unwrap(), event);
    let mut commit = ThreadCommit {
        fencing_token: Some(1),
        checkpoint: Checkpoint {
            format_version: 8,
            bytes: vec![],
        },
        history: HistoryMutation::Append(vec![]),
        acknowledge_event: None,
        event: Some(event),
        recovery_context: Some(invocation()),
        context_receipt: Some(boundary().receipt()),
    };
    assert!(commit.validate_context_receipt(&key, None).is_ok());
    let mut wrong_key = key.clone();
    wrong_key.scope.space_id = "different-home".into();
    assert!(commit.validate_context_receipt(&wrong_key, None).is_err());
    let mut wrong_route = commit.clone();
    wrong_route.recovery_context.as_mut().unwrap().thread_id = "different-thread".into();
    assert!(wrong_route.validate_context_receipt(&key, None).is_err());
    let mut local = commit.clone();
    local.event = None;
    local.recovery_context = None;
    assert!(local.validate_context_receipt(&key, None).is_ok());
    assert!(local.validate_context_receipt(&wrong_key, None).is_err());
    commit.context_receipt.as_mut().unwrap().sequence += 1;
    assert!(commit.validate_context_receipt(&key, None).is_err());
    commit.context_receipt = None;
    assert!(commit.validate_context_receipt(&key, None).is_err());
}

fn private_receipt_commit() -> ThreadCommit {
    ThreadCommit {
        fencing_token: Some(1),
        checkpoint: Checkpoint {
            format_version: 8,
            bytes: vec![],
        },
        history: HistoryMutation::Append(vec![]),
        acknowledge_event: None,
        event: None,
        recovery_context: None,
        context_receipt: Some(boundary().receipt()),
    }
}

#[test]
fn idle_messaging_receipt_requires_an_independent_matching_owner() {
    let mut commit = private_receipt_commit();
    let owner = UserId::new("alice");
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
    let receipt = commit.context_receipt.as_mut().unwrap();
    receipt.authority.audience = ContextAudience::User {
        user_id: "bob".into(),
    };
    assert!(commit.validate_context_receipt(&key, None).is_err());
    assert!(commit.validate_context_receipt(&key, Some(&owner)).is_err());
    commit.context_receipt.as_mut().unwrap().authority.audience = ContextAudience::User {
        user_id: owner.clone(),
    };
    assert!(commit.validate_context_receipt(&key, None).is_err());
    assert!(commit.validate_context_receipt(&key, Some(&owner)).is_ok());
    for invalid in ["", " ", "alice\n"] {
        assert!(
            commit
                .validate_context_receipt(&key, Some(&UserId::new(invalid)))
                .is_err()
        );
    }
    let mut wrong_space = key.clone();
    wrong_space.scope.space_id = "other-space".into();
    assert!(
        commit
            .validate_context_receipt(&wrong_space, Some(&owner))
            .is_err()
    );
    let mut wrong_tenant = key;
    wrong_tenant.scope.tenant_id = Some("other-tenant".into());
    assert!(
        commit
            .validate_context_receipt(&wrong_tenant, Some(&owner))
            .is_err()
    );
}

#[test]
fn messaging_event_and_recovery_claims_cannot_supply_the_thread_owner() {
    let owner = UserId::new("alice");
    let mut context = invocation();
    context.surface_id =
        ConversationSurface::messaging_personal("telegram", "account", "alice-chat", None).unwrap();
    let key = ThreadKey {
        scope: context.space.clone(),
        surface_id: context.surface_id.clone(),
        thread_id: context.thread_id.clone(),
    };
    for claimed_user in ["alice", "bob"] {
        context.actor = Actor::user(claimed_user, None);
        for (has_event, has_recovery) in [(true, false), (false, true), (true, true)] {
            let mut commit = private_receipt_commit();
            commit.context_receipt.as_mut().unwrap().authority.audience = ContextAudience::User {
                user_id: claimed_user.into(),
            };
            commit.event = has_event.then(|| DurableEvent {
                id: "event".into(),
                sequence: 1,
                context: context.clone(),
                event: AgentEvent::Started,
                context_receipt: commit.context_receipt.clone(),
            });
            commit.recovery_context = has_recovery.then(|| context.clone());
            assert!(commit.validate_context_receipt(&key, None).is_err());
            assert_eq!(
                commit.validate_context_receipt(&key, Some(&owner)).is_ok(),
                claimed_user == "alice",
            );
            // Correct owner evidence must not mask a conflicting event/recovery actor.
            if claimed_user == "alice" {
                if let Some(event) = &mut commit.event {
                    event.context.actor = Actor::user("bob", None);
                }
                if let Some(recovery) = &mut commit.recovery_context {
                    recovery.actor = Actor::user("bob", None);
                }
                assert!(commit.validate_context_receipt(&key, Some(&owner)).is_err());
            }
        }
    }
}

#[test]
fn encoded_personal_owners_and_group_privacy_remain_enforced() {
    let mut commit = private_receipt_commit();
    let ContextAudience::User { user_id: owner } = commit
        .context_receipt
        .as_ref()
        .unwrap()
        .authority
        .audience
        .clone()
    else {
        panic!("expected personal fixture")
    };
    let mut key = ThreadKey {
        scope: invocation().space,
        surface_id: ConversationSurface::client_personal(owner.as_str()).unwrap(),
        thread_id: invocation().thread_id,
    };
    for surface in [
        key.surface_id.clone(),
        ConversationSurface::node("pod", "pod-id", "endpoint", owner.as_str()).unwrap(),
    ] {
        key.surface_id = surface;
        assert!(commit.validate_context_receipt(&key, None).is_ok());
        assert!(commit.validate_context_receipt(&key, Some(&owner)).is_ok());
        assert!(
            commit
                .validate_context_receipt(&key, Some(&UserId::new("other-user")))
                .is_err()
        );
    }
    for surface in [
        ConversationSurface::client_group("family").unwrap(),
        ConversationSurface::messaging_group("telegram", "account", "family-chat", None).unwrap(),
    ] {
        key.surface_id = surface;
        assert!(commit.validate_context_receipt(&key, None).is_err());
        assert!(commit.validate_context_receipt(&key, Some(&owner)).is_err());
    }
    commit.context_receipt.as_mut().unwrap().authority.audience = ContextAudience::Space;
    assert!(commit.validate_context_receipt(&key, None).is_ok());
    key.surface_id =
        ConversationSurface::messaging_personal("telegram", "account", "personal-chat", None)
            .unwrap();
    assert!(commit.validate_context_receipt(&key, None).is_ok());
    commit.context_receipt = None;
    assert!(commit.validate_context_receipt(&key, None).is_ok());
}

#[test]
fn legacy_admission_stays_readable_without_synthesizing_a_context_boundary() {
    let envelope = Envelope::decode_json(wire::ENQUEUE_FIXTURE).unwrap();
    let Payload::Command(request) = envelope.payload else {
        panic!("expected command")
    };
    let AgentCommand::Enqueue {
        context_boundary, ..
    } = request.command
    else {
        panic!("expected enqueue")
    };
    assert!(context_boundary.is_none());
}

#[test]
fn queued_runtime_input_keeps_its_exact_snapshot_through_private_storage() {
    let envelope = Envelope::decode_json(&fixture("enqueue-boundary").to_string()).unwrap();
    let Payload::Command(request) = envelope.payload else {
        panic!("expected command")
    };
    let AgentCommand::Enqueue {
        context,
        message,
        options,
        context_boundary,
    } = request.command
    else {
        panic!("expected enqueue")
    };
    let queued = QueuedRun {
        context,
        message,
        options,
        context_boundary,
    };
    let encoded = stored::queued_run::to_string(&queued).unwrap();
    let decoded = stored::queued_run::from_str(&encoded).unwrap();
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
fn cloud_event_receipt_cannot_acknowledge_another_authority() {
    let mut value = fixture("checkpoint-coupled-receipt");
    assert!(Envelope::decode_json(&value.to_string()).is_ok());
    value["payload"]["payload"]["event"]["context_receipt"]["authority"]["space"]["space_id"] =
        "another-space".into();
    assert!(Envelope::decode_json(&value.to_string()).is_err());
}

#[test]
fn duplicate_fields_and_trailing_documents_are_not_valid_context_envelopes() {
    let raw = fixture("passive-context-update").to_string();
    assert!(Envelope::decode_json(&format!("{raw} {{}}")).is_err());
    let duplicate = raw.replacen("\"sequence\":5", "\"sequence\":5,\"sequence\":5", 1);
    assert!(Envelope::decode_json(&duplicate).is_err());
}
