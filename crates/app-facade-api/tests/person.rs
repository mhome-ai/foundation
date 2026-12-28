use app_facade_api::person::{
    ClusterAssign, FormalPersonKind, ProfileCreateInput, ProfileUpdateInput, ProfileView,
    VoiceAssetView, VoiceConsentInput, VoiceDeleteInput, VoiceGetOutput, VoiceSaveInput,
};
#[test]
fn assignment_requires_the_exact_card_epoch_revision_and_photo() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/person.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema["$defs"]["ClusterAssign"]).unwrap();
    let valid = serde_json::json!({"id":"group","personId":"h:00112233-4455-6677-8899-aabbccddeeff","expectedPersonRevision":"3","expectedEpoch":"epoch","expectedRevision":"4","representativeSampleId":"photo"});
    assert!(validator.is_valid(&valid));
    assert!(serde_json::from_value::<ClusterAssign>(valid.clone()).is_ok());
    let mut invalid = valid;
    invalid
        .as_object_mut()
        .unwrap()
        .remove("representativeSampleId");
    assert!(!validator.is_valid(&invalid));
    assert!(serde_json::from_value::<ClusterAssign>(invalid).is_err());
}

#[test]
fn camera_references_and_internal_counters_are_not_app_operations() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let targets = manifest["domains"]["person"]["requestTargets"]
        .as_array()
        .unwrap();
    for removed in ["/app/person/status", "/app/person/summary-images/batch-get"] {
        assert!(!targets.iter().any(|v| v == removed));
        assert!(app_facade_api::authorization::required(removed).is_none());
    }
    for target in targets {
        assert!(app_facade_api::authorization::required(target.as_str().unwrap()).is_some());
    }
}

#[test]
fn cluster_page_contains_complete_cards_or_scoped_failures() {
    use serde_json::json;
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/person.v1.schema.json")).unwrap();
    let check = jsonschema::validator_for(&schema["$defs"]["ClusterPage"]).unwrap();
    let card = json!({"requestedId":"a","found":true,"resource":{"id":"a","personId":"h:00112233-4455-6677-8899-aabbccddeeff","kind":"known","name":"Sam","revision":"1","representativeSampleId":"photo"}});
    let bad = json!({"requestedId":"b","found":false,"reason":"unavailable","problem":{"code":"RESOURCE_UNAVAILABLE","message":"failed","details":{"requestedId":"b"}}});
    let page = json!({"epoch":"e","items":[card,bad],"nextCursor":"b"});
    assert!(check.is_valid(&page));
    let dto: app_facade_api::person::ClusterPage = serde_json::from_value(page.clone()).unwrap();
    assert_eq!(serde_json::to_value(dto).unwrap(), page);
    assert!(check.is_valid(&json!({"epoch":"e","items":[bad],"nextCursor":null})));
    for invalid in [
        card["resource"].clone(),
        json!({"requestedId":"a","found":true}),
        json!({"requestedId":"a","found":false,"reason":"unavailable"}),
        json!({"requestedId":"a","found":false,"reason":"unavailable","problem":bad["problem"],"resource":card["resource"]}),
    ] {
        assert!(!check.is_valid(&json!({"epoch":"e","items":[invalid],"nextCursor":null})));
    }
}

#[test]
fn formal_person_routes_and_permissions_are_independent_of_recognition() {
    use app_facade_api::{
        authorization::{required, OperationPolicy::*},
        person::requires_personal_user,
        routing::{route_policy_for_target, ExecutionSelector::*},
    };
    for (op, execution, permission, personal_only) in [
        ("list", SpaceMode, SpaceRead, false),
        ("batch-get", SpaceMode, SpaceRead, false),
        ("me", SpaceMode, SpaceRead, false),
        ("create", SpaceMode, SpaceWrite, false),
        ("rename", SpaceMode, SpaceWrite, false),
        ("update", SpaceMode, SpaceWrite, false),
        ("delete", Cloud, SpaceWrite, false),
        ("clusters/assign", Hub, SpaceWrite, false),
        ("clusters/list", Hub, SpaceRead, false),
        ("backup/export", Hub, SpaceWrite, false),
        ("reset", Hub, SpaceWrite, false),
        ("directory/list", Hub, SpaceRead, false),
        ("directory/get", Hub, SpaceRead, false),
        ("directory/create", Hub, SpaceWrite, false),
        ("voice/get", Hub, SpaceWrite, true),
        ("voice/transcribe", Hub, SpaceWrite, true),
        ("voice/gate/get", Hub, SpaceWrite, true),
        ("voice/gate/set", Hub, SpaceWrite, true),
        ("voice/save", Hub, SpaceWrite, true),
        ("voice/consent", Hub, SpaceWrite, true),
        ("voice/delete", Hub, SpaceWrite, true),
    ] {
        let target = format!("/app/person/{op}");
        assert_eq!(
            route_policy_for_target(&target).unwrap().execution,
            execution,
            "{target}"
        );
        assert_eq!(required(&target), Some(permission), "{target}");
        assert_eq!(requires_personal_user(&target), personal_only, "{target}");
    }
}

#[test]
fn profiles_exclude_account_and_evidence_fields_and_require_canonical_revisions() {
    use serde_json::{json, Value};
    let schema: Value =
        serde_json::from_str(include_str!("../schema/person.v1.schema.json")).unwrap();
    let check = |name: &str| jsonschema::validator_for(&schema["$defs"][name]).unwrap();
    let id = "h:00112233-4455-6677-8899-aabbccddeeff";
    let mut profile = json!({
        "id": id,
        "name": "同名",
        "kind": "known",
        "aliases": ["小名"],
        "revision": "1",
        "member": true,
        "hasFaces": false,
        "hasVoice": true
    });
    let valid = check("Profile");
    assert!(valid.is_valid(&profile));
    let parsed: ProfileView = serde_json::from_value(profile.clone()).unwrap();
    assert_eq!(parsed.kind, FormalPersonKind::Known);
    assert!(parsed.has_voice);

    let virtual_profile = json!({
        "id": id,
        "name": "语音播报员",
        "kind": "virtual",
        "aliases": ["播报"],
        "revision": "2",
        "member": false,
        "hasFaces": false,
        "hasVoice": true
    });
    assert!(valid.is_valid(&virtual_profile));

    let mut bad_kind = profile.clone();
    bad_kind["kind"] = json!("unknown");
    assert!(!valid.is_valid(&bad_kind));

    for key in [
        "userId",
        "joinKey",
        "shortCode",
        "samples",
        "email",
        "refTranscript",
        "audioUri",
    ] {
        profile[key] = json!("private");
        assert!(!valid.is_valid(&profile));
        profile.as_object_mut().unwrap().remove(key);
    }
    assert!(check("ProfileDeleteInput").is_valid(&json!({"id":id,"expectedRevision":"1"})));
    assert!(!check("ProfileDeleteInput").is_valid(&json!({"id":id})));
    assert!(!check("ProfileDeleteInput")
        .is_valid(&json!({"id":id,"expectedRevision":"1","force":true})));
    assert!(check("ProfileDeleteOutput").is_valid(&json!({"id":id})));
    assert!(app_facade_api::authorization::required("/app/person/clusters/name").is_none());
    let rename = check("ProfileRenameInput");
    assert!(rename.is_valid(&json!({"id":id,"name":"李","expectedRevision":"3"})));
    for rev in [
        json!(3),
        json!(""),
        json!("0"),
        json!("03"),
        json!("10000000000000000000"),
    ] {
        assert!(!rename.is_valid(&json!({"id":id,"name":"李","expectedRevision":rev})));
    }
    for name in [
        "".to_owned(),
        " \u{a0}".to_owned(),
        "A ".to_owned(),
        "🐾".repeat(81),
    ] {
        assert!(!check("ProfileCreateInput").is_valid(&json!({"name":name})));
    }
    let create = check("ProfileCreateInput");
    assert!(create.is_valid(&json!({"name":"🐾".repeat(80)})));
    let create_virtual = json!({"name":"家务管家","kind":"virtual","aliases":["管家","小喵"]});
    assert!(create.is_valid(&create_virtual));
    let parsed_create: ProfileCreateInput = serde_json::from_value(create_virtual).unwrap();
    assert_eq!(parsed_create.kind, Some(FormalPersonKind::Virtual));
    for kind in [json!({"virtual":null}), json!({"known":null})] {
        let malformed = json!({"name":"Bad","kind":kind});
        assert!(!create.is_valid(&malformed));
        assert!(serde_json::from_value::<ProfileCreateInput>(malformed).is_err());
    }
    assert!(!create.is_valid(&json!({"name":"Bad","kind":"unknown"})));
    assert!(!create.is_valid(&json!({"name":"Bad","kind":null})));
    assert!(
        serde_json::from_value::<ProfileCreateInput>(json!({"name":"Bad","kind":null})).is_err()
    );
    assert!(
        serde_json::from_value::<ProfileCreateInput>(json!({"name":"Bad","aliases":null})).is_err()
    );
    assert!(!create.is_valid(
        &json!({"name":"Bad","aliases":(0..17).map(|i| format!("a{i}")).collect::<Vec<_>>()})
    ));

    let update = check("ProfileUpdateInput");
    let valid_update = json!({"id":id,"expectedRevision":"2","aliases":["老妈","Mom"]});
    assert!(update.is_valid(&valid_update));
    let parsed_update: ProfileUpdateInput = serde_json::from_value(valid_update).unwrap();
    assert_eq!(parsed_update.aliases.unwrap().len(), 2);
    // Profile kind is immutable after creation and rejected by both JSON Schema and Rust DTO.
    assert!(!update.is_valid(&json!({"id":id,"expectedRevision":"2","kind":"virtual"})));
    assert!(serde_json::from_value::<ProfileUpdateInput>(
        json!({"id":id,"expectedRevision":"2","kind":"virtual"})
    )
    .is_err());
    assert!(!update.is_valid(&json!({"id":id,"expectedRevision":"2"})));
    assert!(!update.is_valid(&json!({"id":id,"expectedRevision":"2","aliases":null})));
    assert!(serde_json::from_value::<ProfileUpdateInput>(
        json!({"id":id,"expectedRevision":"2","aliases":null})
    )
    .is_err());
    assert!(serde_json::from_value::<ProfileUpdateInput>(
        json!({"id":id,"expectedRevision":"2","name":null})
    )
    .is_err());

    let list = check("ProfileListInput");
    assert!(list.is_valid(&json!({})));
    assert!(!list.is_valid(&json!({"cursor":id})));
    assert!(!list.is_valid(&json!({"limit":10})));
    let batch = check("ProfileBatchGetInput");
    assert!(batch.is_valid(&json!({"ids":vec![id; 101]})));
    for invalid in [
        json!({}),
        json!({"id":id}),
        json!({"ids":[]}),
        json!({"ids":[id,"x"]}),
        json!({"ids":[id],"cursor":id}),
    ] {
        assert!(!batch.is_valid(&invalid));
    }
}

#[test]
fn voice_asset_schemas_require_artifact_v5_and_explicit_consent() {
    use serde_json::{json, Value};
    let schema: Value =
        serde_json::from_str(include_str!("../schema/person.v1.schema.json")).unwrap();
    let check = |name: &str| {
        jsonschema::validator_for(&json!({
            "$schema": schema["$schema"],
            "$defs": schema["$defs"],
            "$ref": format!("#/$defs/{name}")
        }))
        .unwrap()
    };
    let person_id = "h:00112233-4455-6677-8899-aabbccddeeff";
    let asset_id = "v:11223344-5566-4777-8888-99aabbccddee";
    let sha = "a".repeat(64);
    let tmp_ref = artifact_api::StoredArtifactReference::with_policy(
        "t",
        "s",
        &sha,
        artifact_api::ArtifactMetadata::audio("audio/wav", 204_800, Some(6_500)).unwrap(),
        artifact_api::ArtifactPolicy::AUTO_TMP,
        None,
    )
    .unwrap();
    let tmp_uri = tmp_ref.uri().unwrap();
    let man_ref = artifact_api::StoredArtifactReference::with_policy(
        "t",
        "s",
        &sha,
        artifact_api::ArtifactMetadata::audio("audio/wav", 204_800, Some(6_500)).unwrap(),
        artifact_api::ArtifactPolicy::MAN_STD,
        Some("person-voice-11223344-5566-4777-8888-99aabbccddee".to_owned()),
    )
    .unwrap();
    let man_uri = man_ref.uri().unwrap();
    assert_eq!(
        artifact_api::StoredArtifactReference::parse(&tmp_uri).unwrap(),
        tmp_ref
    );
    assert_eq!(
        artifact_api::StoredArtifactReference::parse(&man_uri).unwrap(),
        man_ref
    );
    let proxy_uri = "meowlink://artifact/v5/t/s/proxy/direct/aaaaaaaaaaaaaaaaaaaaaa/bbbbbbbbbbbbbbbbbbbbbb/eyJrIjoiYSJ9";

    let save = check("VoiceSaveInput");
    let valid_save = json!({
        "personId": person_id,
        "audioUri": tmp_uri,
        "expectedRevision": "0",
        "refTranscript": "今天天气真好，欢迎回到家里。",
        "localConsentConfirmed": true,
        "cloudConsentConfirmed": false
    });
    assert!(save.is_valid(&valid_save));
    let parsed_save: VoiceSaveInput = serde_json::from_value(valid_save.clone()).unwrap();
    assert!(parsed_save.local_consent_confirmed);
    assert!(
        artifact_api::StoredArtifactReference::parse(&parsed_save.audio_uri).is_ok(),
        "audioUri fixture must satisfy StoredArtifactReference::parse"
    );

    assert_eq!(parsed_save.expected_revision, "0");
    let mut missing = valid_save.clone();
    missing.as_object_mut().unwrap().remove("expectedRevision");
    assert!(!save.is_valid(&missing));
    assert!(serde_json::from_value::<VoiceSaveInput>(missing).is_err());
    for invalid in ["", "01", "-1", "+1"] {
        let mut bad = valid_save.clone();
        bad["expectedRevision"] = json!(invalid);
        assert!(!save.is_valid(&bad));
    }
    // Reject explicit null in both schema and Rust DTO.
    for null_field in ["cloudConsentConfirmed", "expectedRevision"] {
        let mut with_null = valid_save.clone();
        with_null[null_field] = json!(null);
        assert!(!save.is_valid(&with_null), "{null_field}");
        assert!(
            serde_json::from_value::<VoiceSaveInput>(with_null).is_err(),
            "{null_field}"
        );
    }

    // Reject inline audioBase64, proxy URIs, unconfirmed local consent, and empty transcripts.
    assert!(!save.is_valid(&json!({
        "personId": person_id,
        "expectedRevision": "0",
        "audioBase64": "AAAA",
        "refTranscript": "hello",
        "localConsentConfirmed": true
    })));
    assert!(!save.is_valid(&json!({
        "personId": person_id,
        "expectedRevision": "0",
        "audioUri": proxy_uri,
        "refTranscript": "hello",
        "localConsentConfirmed": true
    })));
    assert!(!save.is_valid(&json!({
        "personId": person_id,
        "expectedRevision": "0",
        "audioUri": tmp_uri,
        "refTranscript": "hello",
        "localConsentConfirmed": false
    })));
    assert!(!save.is_valid(&json!({
        "personId": person_id,
        "expectedRevision": "0",
        "audioUri": tmp_uri,
        "refTranscript": "  padded  ",
        "localConsentConfirmed": true
    })));

    let view = json!({
        "personId": person_id,
        "assetId": asset_id,
        "revision": "1",
        "audioUri": man_uri,
        "mimeType": "audio/wav",
        "durationMs": 6500,
        "byteLength": 204800,
        "sourceSha256": sha,
        "refTranscript": "今天天气真好，欢迎回到家里。",
        "localConsentConfirmed": true,
        "cloudConsentConfirmed": false,
        "createdAtMs": 1735200000000_u64,
        "updatedAtMs": 1735200000000_u64
    });
    assert!(check("VoiceAssetView").is_valid(&view));
    let parsed_view: VoiceAssetView = serde_json::from_value(view.clone()).unwrap();
    assert_eq!(parsed_view.asset_id, asset_id);
    assert!(artifact_api::StoredArtifactReference::parse(&parsed_view.audio_uri).is_ok());

    let get_out = check("VoiceGetOutput");
    assert!(get_out.is_valid(&json!({"voice": view, "revision":"1"})));
    for revision in ["0", "2"] {
        let empty = json!({"voice": null, "revision": revision});
        assert!(get_out.is_valid(&empty));
        let parsed: VoiceGetOutput = serde_json::from_value(empty).unwrap();
        assert!(parsed.voice.is_none());
        assert_eq!(parsed.revision, revision);
    }
    for invalid in [json!({}), json!({"voice": null}), json!({"revision":"0"})] {
        assert!(!get_out.is_valid(&invalid));
        assert!(serde_json::from_value::<VoiceGetOutput>(invalid).is_err());
    }

    let consent = check("VoiceConsentInput");
    let valid_consent = json!({
        "personId": person_id,
        "expectedRevision": "1",
        "cloudConsentConfirmed": true
    });
    assert!(consent.is_valid(&valid_consent));
    assert!(serde_json::from_value::<VoiceConsentInput>(valid_consent).is_ok());
    assert!(!consent.is_valid(&json!({"personId": person_id, "expectedRevision": "1"})));
    assert!(serde_json::from_value::<VoiceConsentInput>(json!({
        "personId": person_id,
        "expectedRevision": "1",
        "cloudConsentConfirmed": null
    }))
    .is_err());
    assert!(serde_json::from_value::<VoiceConsentInput>(json!({
        "personId": person_id,
        "expectedRevision": "1",
        "localConsentConfirmed": null
    }))
    .is_err());

    let delete_in = check("VoiceDeleteInput");
    let valid_delete = json!({"personId": person_id, "expectedRevision": "2"});
    assert!(delete_in.is_valid(&valid_delete));
    assert!(serde_json::from_value::<VoiceDeleteInput>(valid_delete).is_ok());
    assert!(!delete_in.is_valid(&json!({"personId": person_id})));
    assert!(check("VoiceDeleteOutput").is_valid(&json!({"personId": person_id})));

    // Verify no voice endpoint appears in household recording manifest.
    let recording: Value =
        serde_json::from_str(include_str!("../manifest/recording.v1.json")).unwrap();
    let rec_str = recording.to_string();
    for target in app_facade_api::person::VOICE_TARGETS {
        assert!(
            !rec_str.contains(target),
            "voice target leaked into recording manifest: {target}"
        );
    }
}

#[test]
fn assignment_requires_both_versions_the_epoch_and_the_reviewed_photo() {
    use app_facade_api::person::ClusterAssign;
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/person.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema["$defs"]["ClusterAssign"]).unwrap();
    let valid = serde_json::json!({"id":"g","expectedEpoch":"e","expectedRevision":"3","representativeSampleId":"photo",
        "personId":"h:708a23b0-639f-44e1-a92c-b14b88d748ae","expectedPersonRevision":"9"});
    assert!(validator.is_valid(&valid));
    let input: ClusterAssign = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(serde_json::to_value(input).unwrap(), valid);
    for key in valid.as_object().unwrap().keys() {
        let mut partial = valid.clone();
        partial.as_object_mut().unwrap().remove(key);
        assert!(!validator.is_valid(&partial));
        assert!(serde_json::from_value::<ClusterAssign>(partial).is_err());
    }
    for (key, value) in [
        ("personId", "h:wrong"),
        ("expectedPersonRevision", "0"),
        ("representativeSampleId", ""),
        ("userId", "u"),
    ] {
        let mut invalid = valid.clone();
        invalid[key] = serde_json::json!(value);
        assert!(!validator.is_valid(&invalid));
    }
}

#[test]
fn me_takes_no_identity_and_returns_only_a_formal_base_reference() {
    use serde_json::{json, Value};
    let schema: Value =
        serde_json::from_str(include_str!("../schema/person.v1.schema.json")).unwrap();
    let input = jsonschema::validator_for(&schema["$defs"]["ProfileMeInput"]).unwrap();
    assert!(input.is_valid(&json!({})));
    for invalid in [
        json!(null),
        json!([]),
        json!({"userId":"u"}),
        json!({"spaceId":"s"}),
        json!({"principal":{}}),
    ] {
        assert!(!input.is_valid(&invalid));
    }
    let output = jsonschema::validator_for(&schema["$defs"]["ProfileMeOutput"]).unwrap();
    let value = json!({"_type":"EntityRef","type":"Person","id":"h:00112233-4455-6677-8899-aabbccddeeff","source":{"integrationId":"base"},"context":{}});
    assert!(output.is_valid(&value));
    serde_json::from_str::<app_facade_api::object_reference::ObjectReference>(&value.to_string())
        .unwrap()
        .validate()
        .unwrap();
    for (key, bad) in [
        ("userId", json!("u")),
        ("type", json!("Room")),
        ("id", json!("me")),
        ("source", json!({})),
        ("context", json!({"alias":"me"})),
    ] {
        let mut wrong = value.clone();
        wrong[key] = bad;
        assert!(!output.is_valid(&wrong));
    }
}
