use app_facade_api::person::ClusterAssign;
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
        routing::{route_policy_for_target, ExecutionSelector::*},
    };
    for (op, execution, permission) in [
        ("list", SpaceMode, SpaceRead),
        ("batch-get", SpaceMode, SpaceRead),
        ("me", SpaceMode, SpaceRead),
        ("create", SpaceMode, SpaceWrite),
        ("rename", SpaceMode, SpaceWrite),
        ("delete", Cloud, SpaceWrite),
        ("clusters/assign", Hub, SpaceWrite),
        ("clusters/list", Hub, SpaceRead),
        ("backup/export", Hub, SpaceWrite),
        ("reset", Hub, SpaceWrite),
    ] {
        let target = format!("/app/person/{op}");
        assert_eq!(
            route_policy_for_target(&target).unwrap().execution,
            execution
        );
        assert_eq!(required(&target), Some(permission));
    }
}

#[test]
fn profiles_exclude_account_and_evidence_fields_and_require_canonical_revisions() {
    use serde_json::{json, Value};
    let schema: Value =
        serde_json::from_str(include_str!("../schema/person.v1.schema.json")).unwrap();
    let check = |name: &str| jsonschema::validator_for(&schema["$defs"][name]).unwrap();
    let id = "h:00112233-4455-6677-8899-aabbccddeeff";
    let mut profile = json!({"id":id,"name":"同名","revision":"1","member":true,"hasFaces":false});
    let valid = check("Profile");
    assert!(valid.is_valid(&profile));
    for key in ["userId", "joinKey", "shortCode", "samples", "email"] {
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
    assert!(check("ProfileCreateInput").is_valid(&json!({"name":"🐾".repeat(80)})));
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
