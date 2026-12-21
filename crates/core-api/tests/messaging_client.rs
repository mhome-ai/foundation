use core_api::{
    client_object_id::{personal_messaging_client_id, shared_messaging_client_id},
    messaging::{MessagingBinding, MessagingClientQuery, MessagingClientResult},
    RecipientId,
};
use serde_json::{json, Value};
use std::collections::HashSet;

fn vectors() -> Value {
    serde_json::from_str(include_str!(
        "../fixtures/messaging-client.conformance.json"
    ))
    .unwrap()
}

fn address(personal: bool, field: &str) -> RecipientId {
    vectors()["recipientCases"][usize::from(!personal)][field]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

fn original(personal: bool) -> String {
    let base = address(personal, "base");
    if personal {
        personal_messaging_client_id("T", "ref-1", &base)
    } else {
        shared_messaging_client_id("T", "ref-1", &base)
    }
    .unwrap()
}

#[test]
fn separates_conversation_from_receipt_for_each_current_generation() {
    let fixtures = vectors();
    assert_eq!(fixtures["contract"], "mhome.messaging.client.v1");
    let cases = fixtures["deliveryCases"].as_array().unwrap();
    let mut seen = HashSet::new();
    for case in cases {
        let name = case["id"].as_str().unwrap();
        assert!(seen.insert(name));
        let personal = case["personal"].as_bool().unwrap();
        let id = original(personal);
        let space = case["space"].as_str().unwrap();
        let tenant = case["tenant"].as_str().unwrap_or("T");
        let generation = if case["rebound"] == true {
            "ref-2"
        } else {
            "ref-1"
        };
        let current = if case["revoked"] == true || case["served"] == false {
            None
        } else if personal {
            Some(MessagingBinding::Personal {
                link_id: generation,
                member: case["member"].as_bool().unwrap(),
                active_space: case["active"].as_str(),
            })
        } else {
            Some(MessagingBinding::Shared {
                binding_id: generation,
                bound_space: case["bound"].as_str().unwrap(),
                grant: case["groupGrant"].as_bool().unwrap(),
            })
        };
        for field in ["base", "first", "second"] {
            let addr = address(personal, field);
            assert_eq!(
                current.is_some_and(|b| b.permits_delivery(tenant, space, &id, &addr)),
                case["receive"].as_bool().unwrap(),
                "{name} {field}"
            );
            assert_eq!(
                current.is_some_and(|b| b.permits_conversation(tenant, space, &id, &addr)),
                case["operate"].as_bool().unwrap(),
                "{name} {field}"
            );
        }
    }
    assert_eq!(seen.len(), 14);
}

#[test]
fn cannot_substitute_address_kind_space_or_id() {
    let binding = MessagingBinding::Personal {
        link_id: "ref-1",
        member: true,
        active_space: Some("H"),
    };
    let private = address(true, "first");
    let id = original(true);
    for space in ["", " H", "H\n", &"a".repeat(257)] {
        assert!(!binding.permits_delivery("T", space, &id, &private));
    }
    assert!(!binding.permits_delivery("T", "H", &id, &address(false, "first")));
    assert!(!binding.permits_delivery("T", "H", &original(false), &private));
    assert!(!binding.permits_delivery(
        "T",
        "H",
        &id,
        &"m:p:telegram:Ym90:b3RoZXI".parse().unwrap()
    ));
}

fn query(clients: &[&str], users: &[&str], broadcast: bool) -> MessagingClientQuery {
    serde_json::from_value(json!({"clientIds":clients, "userIds":users, "includeSpace":broadcast}))
        .unwrap()
}

fn support() -> core_api::messaging::MessagingClientSupport {
    core_api::messaging::MessagingClientSupport {
        display_name: "Telegram".into(),
        notification: true,
        dialog: false,
    }
}

#[test]
fn successful_rows_require_explicit_channel_support_without_inferring_from_the_provider() {
    for personal in [true, false] {
        let expected = result(personal);
        let mut wire = serde_json::to_value(&expected).unwrap();
        assert_eq!(
            wire["support"],
            json!({"displayName":"Telegram","notification":true,"dialog":false})
        );
        assert_eq!(
            serde_json::from_value::<MessagingClientResult>(wire.clone()).unwrap(),
            expected
        );
        let key = original(personal);
        wire["support"]["displayName"] = json!("  ");
        assert!(query(&[&key], &[], false)
            .validate_results(&[serde_json::from_value(wire.clone()).unwrap()])
            .is_err());
        wire.as_object_mut().unwrap().remove("support");
        assert!(serde_json::from_value::<MessagingClientResult>(wire).is_err());
    }
}

fn result(personal: bool) -> MessagingClientResult {
    let client_id = original(personal);
    let recipient = address(personal, "base");
    if personal {
        MessagingClientResult::Personal {
            support: support(),
            client_id,
            recipient,
            user_id: "U".into(),
        }
    } else {
        MessagingClientResult::Shared {
            support: support(),
            client_id,
            recipient,
        }
    }
}

#[test]
fn closed_batch_wire_and_strict_selection() {
    let id = original(true);
    let mixed = query(&[&id], &["U"], true);
    assert!(mixed.validate().is_ok());
    for bad in [
        query(&[], &[], false),
        query(&[&id, &id], &[], true),
        query(&["mc:bad"], &[], true),
        query(&["a:space"], &[], false),
        query(&[], &["U", "U"], true),
        query(&[], &[" U"], true),
    ] {
        assert!(bad.validate().is_err());
    }
    for bad in [
        json!({"clientIds":[],"userIds":[]}),
        json!({"clientIds":[],"userIds":[],"includeSpace":true,"space":"W"}),
    ] {
        assert!(serde_json::from_value::<MessagingClientQuery>(bad).is_err());
    }
    for bad in [
        json!({"status":"personal","clientId":id,"recipient":address(true,"base")}),
        json!({"status":"shared","clientId":id,"recipient":address(false,"base"),"userId":"U"}),
        json!({"status":"not_found","clientId":id,"activeSpace":"W"}),
        json!({"status":"missing","clientId":id}),
    ] {
        assert!(serde_json::from_value::<MessagingClientResult>(bad).is_err());
    }
    for status in ["not_found", "not_hosted", "unavailable"] {
        let json = json!({"status":status,"clientId":id});
        let item: MessagingClientResult = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&item).unwrap(), json);
        mixed.validate_results(&[item, result(false)]).unwrap();
    }
    assert!(mixed.validate_results(&[result(false)]).is_err());
    assert!(mixed
        .validate_results(&[result(true), result(true)])
        .is_err());
    mixed
        .validate_results(&[result(false), result(true)])
        .unwrap();
}

#[test]
fn no_inferred_group_no_duplicate_route_and_no_thread_as_base() {
    let user = query(&[], &["U"], false);
    user.validate_results(&[]).unwrap();
    user.validate_results(&[result(true)]).unwrap();
    assert!(user.validate_results(&[result(false)]).is_err());
    assert!(query(&[], &["V"], false)
        .validate_results(&[result(true)])
        .is_err());
    assert!(query(&[&original(true)], &[], false)
        .validate_results(&[result(true), result(false)])
        .is_err());
    let all = query(&[], &[], true);
    for item in [
        MessagingClientResult::NotFound {
            client_id: original(true),
        },
        MessagingClientResult::NotHosted {
            client_id: original(true),
        },
        MessagingClientResult::Unavailable {
            client_id: "bad".into(),
        },
        MessagingClientResult::Shared {
            support: support(),
            client_id: original(false),
            recipient: address(true, "base"),
        },
        MessagingClientResult::Shared {
            support: support(),
            client_id: original(false),
            recipient: address(false, "first"),
        },
        MessagingClientResult::Personal {
            support: support(),
            client_id: original(true),
            recipient: address(true, "first"),
            user_id: "U".into(),
        },
        MessagingClientResult::Personal {
            support: support(),
            client_id: original(true),
            recipient: address(true, "base"),
            user_id: "".into(),
        },
    ] {
        assert!(all.validate_results(&[item]).is_err());
    }
    let duplicate = MessagingClientResult::Personal {
        support: support(),
        client_id: original(false),
        recipient: address(true, "base"),
        user_id: "V".into(),
    };
    assert!(all.validate_results(&[result(true), duplicate]).is_err());
}

#[test]
fn membership_removal_is_a_one_way_batch_of_typed_space_memberships() {
    let example: Value = serde_json::from_str(include_str!(
        "../fixtures/messaging-membership-removal.json"
    ))
    .unwrap();
    let event: core_api::ExternalCoreEvent = serde_json::from_value(example.clone()).unwrap();
    assert_eq!(
        event.kind,
        core_api::ExternalCoreEventKind::MessagingRelationshipsRequested
    );
    assert!(!event.expects_response);
    assert_eq!(event.payload.as_object().unwrap().len(), 1);
    let removed: Vec<core_api::SpaceMembership> =
        serde_json::from_value(event.payload["removedMemberships"].clone()).unwrap();
    assert_eq!(
        removed,
        ["alice", "bob"].map(|user| core_api::SpaceMembership {
            tenant_id: "tenant".into(),
            space_id: "office".into(),
            user_id: user.into(),
        })
    );
    assert!(
        serde_json::from_value::<core_api::messaging::MessagingRelationshipApply>(
            event.payload.clone()
        )
        .is_err()
    );
    assert_eq!(serde_json::to_value(event).unwrap(), example);
}

#[test]
fn local_group_settings_require_the_original_client_and_an_explicit_apply_outcome() {
    use core_api::messaging::{
        IngressBindingUpdate, IngressBindingUpdateResult, MessagingGroupBinding,
        MessagingIngressOperation,
    };
    let id = shared_messaging_client_id("tenant", "binding", &address(false, "base")).unwrap();
    let mut input = json!({"resourceId":"r","spaceId":"space","userId":"owner",
        "conversationId":"group","projections":{"dialog":{"enabled":false}}});
    assert!(serde_json::from_value::<IngressBindingUpdate>(input.clone()).is_err());
    input["clientId"] = json!(id);
    let operation =
        MessagingIngressOperation::BindingUpdate(serde_json::from_value(input.clone()).unwrap());
    assert_eq!(
        serde_json::from_str::<Value>(&operation.payload().unwrap()).unwrap(),
        input
    );

    let mut group = json!({"bindingId":"binding","conversationId":"group","tenantId":"tenant",
        "spaceId":"space","boundByUserId":"owner","createdAtMs":1,"projections":{}});
    for invalid in [Value::Null, json!(-1), json!("1")] {
        group["dialogGeneration"] = invalid;
        assert!(serde_json::from_value::<MessagingGroupBinding>(group.clone()).is_err());
    }
    group["dialogGeneration"] = json!(2);
    let parsed: MessagingGroupBinding = serde_json::from_value(group).unwrap();
    assert_eq!(parsed.dialog_generation, 2);

    let projections = json!({"dialog":{"enabled":false}});
    assert!(serde_json::from_value::<IngressBindingUpdateResult>(
        json!({"projections":projections})
    )
    .is_err());
    for refreshed in [false, true] {
        let receipt = json!({"projections":projections, "refreshed":refreshed});
        let parsed: IngressBindingUpdateResult = serde_json::from_value(receipt.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), receipt);
    }
}

#[test]
fn local_lookup_uses_only_core_members_and_never_accepts_a_forged_scope() {
    use core_api::messaging::HostMessagingClientQuery;
    let id = original(true);
    let mut request = HostMessagingClientQuery {
        tenant_id: "T".into(),
        space_id: "H".into(),
        member_ids: vec!["U".into()],
        query: query(&[&id], &["U"], true),
    };
    request
        .validate_results(&[result(true), result(false)])
        .unwrap();
    assert!(request.validate_results(&[]).is_err());
    let mut json = serde_json::to_value(&request).unwrap();
    json["payload"] = json!("private");
    assert!(serde_json::from_value::<HostMessagingClientQuery>(json).is_err());
    request.member_ids.push("U".into());
    assert!(request.validate().is_err());
    request.member_ids.clear();
    assert!(request.validate().is_err());
    request.query.user_ids.clear();
    request.validate().unwrap();
    assert!(request.validate_results(&[result(true)]).is_err());
    request
        .validate_results(&[MessagingClientResult::NotFound { client_id: id }])
        .unwrap();
    request.space_id.clear();
    assert!(request.validate().is_err());
}
