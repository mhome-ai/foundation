// SPDX-License-Identifier: Apache-2.0
use serde_json::{json, Value};

#[test]
fn layout_shape_is_one_level_and_requires_all_profiles() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let rect = json!({"x":0,"y":0,"w":1,"h":1});
    let profiles = json!({"sm":rect,"md":rect,"lg":rect});
    let member = json!({"cardId":"lamp","layouts":profiles});
    let mut document = json!({"schemaVersion":2,"items":[{"kind":"combo","id":"group","layouts":profiles,"members":[member,{"cardId":"motion","layouts":profiles}]}]});
    assert!(validator.is_valid(&document));
    // Micro coupling: w=1 requires h=1 for cards and combo members.
    let tall_narrow = json!({"x":0,"y":0,"w":1,"h":2});
    let invalid_card = json!({"schemaVersion":2,"items":[{"kind":"card","cardId":"c1","layouts":{"sm":tall_narrow,"md":rect,"lg":rect}}]});
    assert!(!validator.is_valid(&invalid_card));
    // Collections require w >= 2.
    let wide_rect = json!({"x":0,"y":0,"w":2,"h":2});
    let valid_col = json!({"schemaVersion":2,"items":[{"kind":"collection","id":"collection-1","blueprintId":"basic.device.collection.lights","scope":{"kind":"space"},"layouts":{"sm":wide_rect,"md":wide_rect,"lg":wide_rect}}]});
    assert!(validator.is_valid(&valid_col));
    let invalid_col = json!({"schemaVersion":2,"items":[{"kind":"collection","id":"collection-1","blueprintId":"basic.device.collection.lights","scope":{"kind":"space"},"layouts":profiles}]});
    assert!(!validator.is_valid(&invalid_col));
    // Atomic card max width is 4.
    let atomic_max = json!({"x":0,"y":0,"w":4,"h":1});
    let valid_atomic = json!({"schemaVersion":2,"items":[{"kind":"card","cardId":"c1","layouts":{"sm":wide_rect,"md":wide_rect,"lg":atomic_max}}]});
    assert!(validator.is_valid(&valid_atomic));
    let atomic_overflow = json!({"x":0,"y":0,"w":5,"h":1});
    let invalid_atomic = json!({"schemaVersion":2,"items":[{"kind":"card","cardId":"c1","layouts":{"sm":wide_rect,"md":wide_rect,"lg":atomic_overflow}}]});
    assert!(!validator.is_valid(&invalid_atomic));
    // Container max width is 12 (lg).
    let lg_full = json!({"x":0,"y":0,"w":12,"h":1});
    let valid_lg = json!({"schemaVersion":2,"items":[{"kind":"collection","id":"collection-2","blueprintId":"basic.device.collection.lights","scope":{"kind":"space"},"layouts":{"sm":wide_rect,"md":wide_rect,"lg":lg_full}}]});
    assert!(validator.is_valid(&valid_lg));
    let lg_overflow = json!({"x":0,"y":0,"w":13,"h":1});
    let invalid_lg = json!({"schemaVersion":2,"items":[{"kind":"collection","id":"collection-2","blueprintId":"basic.device.collection.lights","scope":{"kind":"space"},"layouts":{"sm":wide_rect,"md":wide_rect,"lg":lg_overflow}}]});
    assert!(!validator.is_valid(&invalid_lg));
    document["items"][0]["members"][0]["members"] = json!([]);
    assert!(!validator.is_valid(&document));
    document["items"][0]["members"][0]
        .as_object_mut()
        .unwrap()
        .remove("members");
    document["items"][0]["layouts"]
        .as_object_mut()
        .unwrap()
        .remove("sm");
    assert!(!validator.is_valid(&document));
}
#[test]
fn every_collection_command_requires_space_write_authority() {
    for target in [
        "/app/dashboard/canvas/combo/create",
        "/app/dashboard/canvas/combo/split",
        "/app/dashboard/canvas/combo/layout/update",
    ] {
        assert_eq!(
            app_facade_api::authorization::required(target),
            Some(app_facade_api::authorization::OperationPolicy::SpaceWrite),
            "{target}"
        );
    }
}
#[test]
fn old_whole_card_skin_api_is_not_a_content_renderer() {
    let package: Value =
        serde_json::from_str(include_str!("../schema/card-skin-package.v1.schema.json")).unwrap();
    assert_eq!(package["properties"]["apiVersion"]["const"], json!(2));
    assert_eq!(
        package["definitions"]["project"]["properties"]["apiVersion"]["const"],
        json!(2)
    );
}

#[test]
fn commands_accept_multiple_profiles_and_reject_ambiguous_drafts() {
    let command = include_str!("../schema/dashboard-collection.v1.schema.json");
    let mut schema: Value = serde_json::from_str(command).unwrap();
    let layout: Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    for definition in ["create", "split", "updateMembers"] {
        schema["$ref"] = json!(format!("#/definitions/{definition}"));
        let validator = jsonschema::options()
            .with_resource(
                layout["$id"].as_str().unwrap(),
                jsonschema::Resource::from_contents(layout.clone()).unwrap(),
            )
            .build(&schema)
            .unwrap();
        let draft = json!({"layoutSize":"sm","items":[]});
        let mut input = json!({"canvasId":"canvas","expectedRevision":1,"rootDrafts":[draft,{"layoutSize":"md","items":[]}]});
        match definition {
            "create" => input["itemIds"] = json!(["a", "b"]),
            "split" => input["comboId"] = json!("group"),
            _ => {
                input["comboId"] = json!("group");
                input["layoutSize"] = json!("sm");
                input["reset"] = json!(true);
            }
        }
        assert!(validator.is_valid(&input), "{definition}");
        input["rootDraft"] = draft.clone();
        assert!(!validator.is_valid(&input));
        input.as_object_mut().unwrap().remove("rootDrafts");
        assert!(validator.is_valid(&input));
        input.as_object_mut().unwrap().remove("rootDraft");
        input["rootDrafts"] = json!([draft, draft, draft, draft]);
        assert!(!validator.is_valid(&input));
    }
}

#[test]
fn every_collection_request_has_a_closed_conformant_schema() {
    let command = include_str!("../schema/dashboard-collection.v1.schema.json");
    let mut schema: Value = serde_json::from_str(command).unwrap();
    let layout: Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    for (name, mut value) in [
        ("collectionRecommendations", json!({})),
        (
            "collectionCreate",
            json!({"canvasId":"c","expectedRevision":0,"blueprintId":"basic.device.collection.lights","scope":{"kind":"space"}}),
        ),
        (
            "collectionUpdate",
            json!({"canvasId":"c","expectedRevision":0,"collectionId":"collection-x"}),
        ),
        (
            "collectionDelete",
            json!({"canvasId":"c","expectedRevision":0,"collectionId":"collection-x"}),
        ),
    ] {
        schema["$ref"] = json!(format!("#/definitions/{name}"));
        let validator = jsonschema::options()
            .with_resource(
                layout["$id"].as_str().unwrap(),
                jsonschema::Resource::from_contents(layout.clone()).unwrap(),
            )
            .build(&schema)
            .unwrap();
        assert!(validator.is_valid(&value), "{name}");
        value["canvasId"] = json!("c");
        assert!(validator.is_valid(&value));
        for invalid in [json!(""), json!(" "), json!("_"), json!(42), json!(false)] {
            let mut bad = value.clone();
            bad["canvasId"] = invalid;
            assert!(!validator.is_valid(&bad), "{name}: {bad}");
        }
        let mut bad = value.clone();
        bad["surprise"] = json!(true);
        assert!(!validator.is_valid(&bad));
        if name == "collectionCreate" {
            for id in [
                "basic.device.light",
                "basic.device.collection",
                "basic.device.x.collection.light",
            ] {
                let mut bad = value.clone();
                bad["blueprintId"] = json!(id);
                assert!(!validator.is_valid(&bad));
            }
        }
        if name == "collectionRecommendations" {
            continue;
        }
        for invalid in [json!(-1), json!(0.5), json!(2147483647i64)] {
            let mut bad = value.clone();
            bad["expectedRevision"] = invalid;
            assert!(!validator.is_valid(&bad));
        }
        let draft =
            json!({"layoutSize":"md","items":[{"itemId":"x","layout":{"x":0,"y":0,"w":1,"h":1}}]});
        value["rootDrafts"] = json!([draft.clone()]);
        assert!(validator.is_valid(&value));
        value["rootDraft"] = draft;
        assert!(!validator.is_valid(&value));
        value.as_object_mut().unwrap().remove("rootDraft");
        if name != "collectionDelete" {
            value["scope"] = json!({"kind":"room","roomId":"room"});
            assert!(validator.is_valid(&value));
            for bad_scope in [
                json!({"kind":"room","roomId":" "}),
                json!({"kind":"space","roomId":"room"}),
                json!({"kind":"other"}),
            ] {
                let mut bad = value.clone();
                bad["scope"] = bad_scope;
                assert!(!validator.is_valid(&bad));
            }
            for excluded in [json!(["a", "a"]), json!([""]), json!([42])] {
                let mut bad = value.clone();
                bad["excludeEntityIds"] = excluded;
                assert!(!validator.is_valid(&bad));
            }
            value["excludeEntityIds"] = json!(["a"]);
            value["title"] = json!("");
            assert!(validator.is_valid(&value));
            value["title"] = json!("x".repeat(513));
            assert!(!validator.is_valid(&value));
        }
    }
}
