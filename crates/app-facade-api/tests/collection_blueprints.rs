use app_facade_api::collection_blueprint::*;
use serde_json::json;

fn template(id: &str, inputs: serde_json::Value) -> CollectionBlueprint {
    serde_json::from_value(
        json!({"blueprintId":format!("basic.device.collection.{id}"),"inputs":inputs}),
    )
    .unwrap()
}
fn view(card: &str, pattern: &str) -> MemberView {
    MemberView {
        card_id: card.into(),
        view_id: format!("view-{card}"),
        blueprint_id: format!("basic.device.{pattern}"),
        group: false,
    }
}
#[test]
fn matching_is_full_coverage_unique_and_excludes_business_groups() {
    let lights = template(
        "lights",
        json!({"lights":{"cardinality":{"min":2},"blueprintIds":["basic.device.light"]}}),
    );
    let members = vec![view("a", "light"), view("b", "light")];
    let result = match_blueprints(std::slice::from_ref(&lights), &members).unwrap();
    assert_eq!(result.roles["lights"].len(), 2);
    assert_eq!(result.roles["lights"][1].view_id, "view-b");
    assert!(match_blueprints(
        std::slice::from_ref(&lights),
        &[members.clone(), vec![view("c", "temperatureHumidity")]].concat()
    )
    .is_none());
    let mut group = members.clone();
    group[0].group = true;
    assert!(match_blueprints(std::slice::from_ref(&lights), &group).is_none());
    assert!(match_blueprints(
        &[
            lights.clone(),
            template(
                "another",
                json!({"lights":{"cardinality":{"min":2},"blueprintIds":["basic.device.light"]}})
            )
        ],
        &members
    )
    .is_none());
    assert!(match_blueprints(&[lights], &[view("a", "light"), view("a", "light")]).is_none());
}
#[test]
fn overlapping_roles_are_invalid_even_when_cardinality_would_force_assignment() {
    let t = template(
        "overlap",
        json!({"a":{"cardinality":{"min":1,"max":1},"blueprintIds":["basic.device.light","basic.device.temperatureHumidity"]},"b":{"cardinality":{"min":1},"blueprintIds":["basic.device.light"]}}),
    );
    assert!(t.validate().is_err());
    assert!(match_blueprints(&[t], &[view("a", "light"), view("b", "light")]).is_none());
}
#[test]
fn occupancy_accepts_presence_or_motion_and_sensors_accept_zero_of_either_measurement() {
    let occupancy = template(
        "lightOccupancy",
        json!({"lights":{"cardinality":{"min":1},"blueprintIds":["basic.device.light"]},"sensors":{"cardinality":{"min":1},"blueprintIds":["basic.device.presenceDetection","basic.device.motionDetection"]}}),
    );
    for pattern in ["presenceDetection", "motionDetection"] {
        assert!(match_blueprints(
            std::slice::from_ref(&occupancy),
            &[view("a", "light"), view("b", pattern)]
        )
        .is_some());
    }
    let sensors = template(
        "temperatureHumidity",
        json!({"sensors":{"cardinality":{"min":2},"blueprintIds":["basic.device.temperatureHumidity"]}}),
    );
    {
        let pattern = "temperatureHumidity";
        assert!(match_blueprints(
            std::slice::from_ref(&sensors),
            &[view("a", pattern), view("b", pattern)]
        )
        .is_some());
    }
}
#[test]
fn commands_have_explicit_targets_no_canvas_revision_and_strict_action_values() {
    for command in [
        json!({"canvasId":"c","itemId":"g","action":"setPower","power":true}),
        json!({"canvasId":"c","itemId":"g","action":"setBrightness","brightness":45.0}),
    ] {
        let decoded: CollectionCommandInput = serde_json::from_value(command.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), command);
    }
    for command in [
        json!({"canvasId":"c","itemId":"g","action":"toggle"}),
        json!({"canvasId":"c","itemId":"g","action":"setPower","power":"on"}),
    ] {
        assert!(serde_json::from_value::<CollectionCommandInput>(command).is_err());
    }
    for target in [COMMAND, PRESENTATION_UPDATE] {
        assert_eq!(
            app_facade_api::authorization::required(target),
            Some(app_facade_api::authorization::OperationPolicy::SpaceWrite)
        );
    }
}

#[test]
fn command_schema_and_rust_reject_revision_and_out_of_range_targets() {
    let mut schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    schema = schema["definitions"]["command"].clone();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for bad in [
        json!({"canvasId":"c","itemId":"g","action":"setBrightness","brightness":0}),
        json!({"canvasId":"c","itemId":"g","action":"setBrightness","brightness":101}),
        json!({"canvasId":"c","itemId":"g","action":"setPower","power":true,"expectedRevision":1}),
        json!({"canvasId":"c","itemId":"g","action":"setPower","power":true,"brightness":50}),
    ] {
        assert!(!validator.is_valid(&bad), "{bad}");
        assert!(
            serde_json::from_value::<CollectionCommandInput>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn saved_presentation_keeps_two_independent_sizes_and_exact_role_identity() {
    let size = json!({"w":2,"h":2});
    let presentation = json!({"mode":"fused","blueprintId":"basic.device.collection.lights","roles":{"lights":[{"cardId":"a","viewId":"v-a"},{"cardId":"b","viewId":"v-b"}]},"gridSizes":{"sm":size,"md":size,"lg":size},"fusionSizes":{"sm":size,"md":size,"lg":size}});
    let parsed: ComboPresentation = serde_json::from_value(presentation.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), presentation);
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    let mut selected = schema.clone();
    selected["$ref"] = json!("#/definitions/presentation");
    let validator = jsonschema::validator_for(&selected).unwrap();
    assert!(validator.is_valid(&presentation));
    let mut invalid = presentation;
    invalid["gridSizes"].as_object_mut().unwrap().remove("md");
    assert!(!validator.is_valid(&invalid));
}

#[test]
fn dynamic_scope_is_closed_and_exclusions_are_exact_identity_sets() {
    for scope in [
        json!({"kind":"space"}),
        json!({"kind":"room","roomId":"living"}),
    ] {
        let parsed: CollectionScope = serde_json::from_value(scope.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), scope);
    }
    for scope in [
        json!({"kind":"space","roomId":"r"}),
        json!({"kind":"room"}),
        json!({"kind":"room","roomId":" "}),
        json!({"kind":"other"}),
    ] {
        assert!(serde_json::from_value::<CollectionScope>(scope).is_err());
    }
    assert_eq!(
        normalize_exclusions(&["b".into(), "a".into()]).unwrap(),
        vec!["a", "b"]
    );
    for ids in [
        vec!["".into()],
        vec!["a".into(), "a".into()],
        vec![" a".into()],
    ] {
        assert!(normalize_exclusions(&ids).is_err());
    }
    assert!(validate_collection_rule(
        "basic.device.collection.lights",
        &CollectionScope::Space {},
        &[]
    )
    .is_ok());
    for id in [
        "basic.device.light",
        "basic.device.collection",
        "basic.device.x.collection.light",
    ] {
        assert!(validate_collection_rule(id, &CollectionScope::Space {}, &[]).is_err());
    }
    assert!(validate_collection_rule("bad", &CollectionScope::Space {}, &[]).is_err());
    for target in [COLLECTION_CREATE, COLLECTION_UPDATE, COLLECTION_DELETE] {
        assert_eq!(
            app_facade_api::authorization::required(target),
            Some(app_facade_api::authorization::OperationPolicy::SpaceWrite)
        );
    }
    assert_eq!(
        app_facade_api::authorization::required(COLLECTION_RECOMMENDATIONS),
        Some(app_facade_api::authorization::OperationPolicy::SpaceRead)
    );
}
#[test]
fn collection_is_a_root_variant_not_a_card_or_nested_combo() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let rect = json!({"x":0,"y":0,"w":2,"h":3});
    let layouts = json!({"sm":rect,"md":rect,"lg":rect});
    let item = json!({"kind":"collection","id":"collection-1","blueprintId":"basic.device.collection.lights","scope":{"kind":"space"},"layouts":layouts});
    assert!(validator.is_valid(&json!({"schemaVersion":2,"items":[item]})));
    for (key, value) in [
        ("id", json!("")),
        ("blueprintId", json!("bad")),
        ("excludeEntityIds", json!(["x", "x"])),
        ("members", json!([])),
        ("presentation", json!({})),
        ("title", json!("x".repeat(513))),
    ] {
        let mut bad = item.clone();
        bad[key] = value;
        assert!(
            !validator.is_valid(&json!({"schemaVersion":2,"items":[bad]})),
            "{key}"
        );
    }
    let mut bad = item.clone();
    bad["layouts"]["lg"]["w"] = json!(13);
    assert!(!validator.is_valid(&json!({"schemaVersion":2,"items":[bad]})));
    let nested = json!({"kind":"combo","id":"g","layouts":layouts,"members":[item,{"cardId":"a","layouts":layouts}]});
    assert!(!validator.is_valid(&json!({"schemaVersion":2,"items":[nested]})));
    let input = json!({"canvasId":"c","expectedRevision":0,"blueprintId":"basic.device.collection.lights","scope":{"kind":"space"}});
    let parsed: CreateCollectionInput = serde_json::from_value(input).unwrap();
    assert!(parsed.exclude_entity_ids.is_empty());
    assert!(serde_json::to_value(parsed)
        .unwrap()
        .get("excludeEntityIds")
        .is_none());
}

#[test]
fn batch3_actions_round_trip_closed_shapes_and_inclusive_cover_bounds() {
    let mut schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    schema = schema["definitions"]["command"].clone();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let base = json!({"canvasId":"c","itemId":"g"});
    for action in [
        json!({"action":"setCoverCommand","command":"open"}),
        json!({"action":"setCoverCommand","command":"close"}),
        json!({"action":"setCoverCommand","command":"stop"}),
        json!({"action":"setCoverPosition","position":0.0}),
        json!({"action":"setCoverPosition","position":100.0}),
        json!({"action":"setCoverPosition","position":42.5}),
        json!({"action":"turnOffClimate"}),
    ] {
        let mut input = base.clone();
        input
            .as_object_mut()
            .unwrap()
            .extend(action.as_object().unwrap().clone());
        let decoded: CollectionCommandInput = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), input);
        assert!(validator.is_valid(&input), "{input}");
        let decoded: CollectionAction = serde_json::from_value(action.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), action);
    }
    for action in [
        json!({"action":"setCoverCommand","command":"openTilt"}),
        json!({"action":"setCoverCommand"}),
        json!({"action":"setCoverPosition","position":-0.1}),
        json!({"action":"setCoverPosition","position":100.1}),
        json!({"action":"setCoverPosition","position":"50"}),
        json!({"action":"turnOffClimate","power":false}),
        json!({"action":"turnOffClimate","command":"off"}),
        json!({"action":"setCoverPosition","position":0,"brightness":20}),
    ] {
        let mut input = base.clone();
        input
            .as_object_mut()
            .unwrap()
            .extend(action.as_object().unwrap().clone());
        assert!(
            serde_json::from_value::<CollectionCommandInput>(input.clone()).is_err(),
            "{input}"
        );
        assert!(!validator.is_valid(&input), "{input}");
    }
    assert!(serde_json::from_str::<CollectionCommandInput>(
        r#"{"canvasId":"c","itemId":"g","action":"setCoverPosition","position":1e400}"#
    )
    .is_err());
}

#[test]
fn direct_actions_validate_brightness_and_all_commands_require_explicit_identities() {
    for brightness in [0.0, -1.0, 100.1] {
        assert!(serde_json::from_value::<CollectionAction>(
            json!({"action":"setBrightness","brightness":brightness})
        )
        .is_err());
    }
    for brightness in [1.0, 45.5, 100.0] {
        assert!(serde_json::from_value::<CollectionAction>(
            json!({"action":"setBrightness","brightness":brightness})
        )
        .is_ok());
    }
    for raw in [".nan", ".inf", "-.inf"] {
        assert!(serde_yaml::from_str::<CollectionAction>(&format!(
            "action: setBrightness\nbrightness: {raw}"
        ))
        .is_err());
    }
    for action in [
        json!({"action":"setPower","power":true}),
        json!({"action":"setBrightness","brightness":50}),
        json!({"action":"setCoverCommand","command":"open"}),
        json!({"action":"setCoverPosition","position":0}),
        json!({"action":"turnOffClimate"}),
    ] {
        let mut input = action;
        input["canvasId"] = json!("canvas");
        input["itemId"] = json!("item");
        for (key, bad) in [
            ("canvasId", ""),
            ("canvasId", " "),
            ("canvasId", "_"),
            ("itemId", ""),
            ("itemId", "\t"),
        ] {
            let mut invalid = input.clone();
            invalid[key] = json!(bad);
            assert!(
                serde_json::from_value::<CollectionCommandInput>(invalid).is_err(),
                "{key} {bad:?}"
            );
        }
        assert!(serde_json::from_value::<CollectionCommandInput>(input).is_ok());
    }
}

#[test]
fn batch4_closed_actions_validate_unit_bounds_and_schema_parity() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    let validator = jsonschema::validator_for(&schema["definitions"]["command"]).unwrap();
    let mut good = vec![
        json!({"action":"lockAll"}),
        json!({"action":"pauseMedia"}),
        json!({"action":"setAudioMute","mute":true}),
        json!({"action":"setAudioMute","mute":false}),
    ];
    for (unit, min, max) in [("C", -50.0, 100.0), ("F", -58.0, 212.0)] {
        for target in ["cooling", "heating"] {
            for value in [min, 22.0, max] {
                good.push(json!({"action":"setClimateTemperature","target":target,"temperature":value,"unit":unit}));
            }
        }
    }
    for action in good {
        let mut input = action.clone();
        input["canvasId"] = json!("c");
        input["itemId"] = json!("g");
        assert!(validator.is_valid(&input), "{input}");
        let decoded: CollectionCommandInput = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), input);
        let decoded: CollectionAction = serde_json::from_value(action.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), action);
        for extra in [
            "power",
            "command",
            "position",
            "brightness",
            "unexpected",
            "expectedRevision",
        ] {
            let mut bad = action.clone();
            bad[extra] = json!(0);
            assert!(
                serde_json::from_value::<CollectionAction>(bad.clone()).is_err(),
                "{bad}"
            );
            bad["canvasId"] = json!("c");
            bad["itemId"] = json!("g");
            assert!(!validator.is_valid(&bad), "{bad}");
            assert!(serde_json::from_value::<CollectionCommandInput>(bad).is_err());
        }
    }
    let invalid = [
        json!({"action":"setClimateTemperature","target":"auto","temperature":22,"unit":"C"}),
        json!({"action":"setClimateTemperature","target":"cooling","temperature":"22","unit":"C"}),
        json!({"action":"setClimateTemperature","target":"cooling","temperature":22,"unit":"c"}),
        json!({"action":"setClimateTemperature","target":"cooling","temperature":-50.1,"unit":"C"}),
        json!({"action":"setClimateTemperature","target":"cooling","temperature":100.1,"unit":"C"}),
        json!({"action":"setClimateTemperature","target":"heating","temperature":-58.1,"unit":"F"}),
        json!({"action":"setClimateTemperature","target":"heating","temperature":212.1,"unit":"F"}),
        json!({"action":"setClimateTemperature","target":"cooling","unit":"C"}),
        json!({"action":"setAudioMute","mute":"true"}),
        json!({"action":"setAudioMute"}),
        json!({"action":"unlockAll"}),
        json!({"action":"unlatchAll"}),
        json!({"action":"playAll"}),
        json!({"action":"turnOffClimate","mute":false}),
        json!({"action":"setPower","power":true,"unit":"C"}),
    ];
    for action in invalid {
        assert!(
            serde_json::from_value::<CollectionAction>(action.clone()).is_err(),
            "{action}"
        );
        let mut input = action;
        input["canvasId"] = json!("c");
        input["itemId"] = json!("g");
        assert!(!validator.is_valid(&input), "{input}");
        assert!(serde_json::from_value::<CollectionCommandInput>(input).is_err());
    }
    for value in [".nan", ".inf", "-.inf"] {
        assert!(serde_yaml::from_str::<CollectionAction>(&format!(
            "action: setClimateTemperature\ntarget: cooling\ntemperature: {value}\nunit: C\n"
        ))
        .is_err());
        assert!(serde_yaml::from_str::<CollectionCommandInput>(&format!("canvasId: c\nitemId: g\naction: setClimateTemperature\ntarget: heating\ntemperature: {value}\nunit: F\n")).is_err());
    }
}

#[test]
fn command_ids_are_single_line_and_limited_by_code_points() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    let validator = jsonschema::validator_for(&schema["definitions"]["command"]).unwrap();
    for field in ["canvasId", "itemId"] {
        for (id, valid) in [
            ("a\tb", false),
            ("a\nb", false),
            ("a\rb", false),
            ("a\u{2028}b", false),
            ("a\u{2029}b", false),
            (" a ", false),
            (" g", false),
            ("g ", false),
            ("\u{0085}g", false),
            ("g\u{0085}", false),
            ("\u{FEFF}g", false),
            ("g\u{FEFF}", false),
            ("g", true),
            ("a\u{0085}b", false),
            ("a\u{FEFF}b", false),
            ("a b", true),
            ("_", field == "itemId"),
            (&"💡".repeat(512), true),
            (&"x".repeat(513), false),
        ] {
            let mut input = json!({"canvasId":"canvas","itemId":"item","action":"lockAll"});
            input[field] = json!(id);
            assert_eq!(validator.is_valid(&input), valid, "schema: {field} {id:?}");
            assert_eq!(
                serde_json::from_value::<CollectionCommandInput>(input).is_ok(),
                valid,
                "{field} {id:?}"
            );
        }
    }
}

#[test]
fn collection_identity_and_revision_boundaries() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    let recommendations =
        jsonschema::validator_for(&schema["definitions"]["collectionRecommendations"]).unwrap();
    let layout: serde_json::Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    let mut update_schema = schema["definitions"]["collectionUpdate"].clone();
    update_schema["$id"] = schema["$id"].clone();
    let update = jsonschema::options()
        .with_resource(
            "https://schemas.meowlink.app/canvas-layout.v1.json",
            jsonschema::Resource::from_contents(layout.clone()).unwrap(),
        )
        .build(&update_schema)
        .unwrap();
    for (id, valid) in [
        ("", false),
        (" ", false),
        (" a", false),
        ("a\u{2003}", false),
        ("a\u{85}b", false),
        ("a\u{feff}b", false),
        ("a\tb", false),
        ("a\nb", false),
        ("a b", true),
        (&"💡".repeat(512), true),
        (&"a".repeat(513), false),
        ("_", true),
    ] {
        let v = json!({"canvasId":id});
        assert_eq!(recommendations.is_valid(&v), valid && id != "_");
        assert_eq!(
            serde_json::from_value::<CollectionRecommendationsInput>(v).is_ok(),
            valid && id != "_"
        );
        let v =
            json!({"canvasId":"c","collectionId":"x","expectedRevision":1,"excludeEntityIds":[id]});
        assert_eq!(update.is_valid(&v), valid, "{id:?}");
        assert_eq!(
            serde_json::from_value::<UpdateCollectionInput>(v).is_ok(),
            valid
        );
    }
    for (rev, valid) in [
        (-1, false),
        (0, true),
        (2147483646, true),
        (2147483647, false),
    ] {
        let v = json!({"canvasId":"c","collectionId":"x","expectedRevision":rev});
        assert_eq!(update.is_valid(&v), valid);
        assert_eq!(
            serde_json::from_value::<UpdateCollectionInput>(v).is_ok(),
            valid
        );
    }
}

#[test]
fn dashboard_command_and_resolution_problems_preserve_receipts() {
    use app_facade_api::response::outcome;
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    let response = jsonschema::validator_for(&schema["definitions"]["commandOutput"]).unwrap();
    for (kind, status) in [
        ("complete", "success"),
        ("skipped", "success"),
        ("partial", "partial"),
        ("failed", "partial"),
    ] {
        let mut members = vec![];
        if matches!(kind, "complete" | "partial") {
            members.push(json!({"entityId":"a","viewId":"v","cardId":"a","outcome":"dispatched"}));
        }
        if status == "partial" {
            members.push(json!({"entityId":"b","viewId":"v","cardId":"b","outcome":"failed","reason":"timeout"}));
        } else if kind == "skipped" {
            members.push(json!({"entityId":"b","viewId":"v","cardId":"b","outcome":"skipped"}));
        }
        let data =
            json!({"canvasId":"c","spaceId":"s","itemId":"g","outcome":kind,"members":members});
        assert!(response.is_valid(&data));
        serde_json::from_value::<CollectionCommandOutput>(data.clone()).unwrap();
        let result = serde_json::to_value(outcome(
            "/app/dashboard/canvas/collection/command",
            data.clone(),
        ))
        .unwrap();
        assert_eq!(result["status"], status);
        assert_eq!(result["data"], data);
        if status == "partial" {
            assert_eq!(result["warnings"][0]["details"]["cardId"], "b");
        }
    }
    let problem = json!({"code":"unavailable","message":"offline"});
    let data = json!({"cards":[],"resolvedCollections":{"c":{"status":"unavailable","problem":problem},"ok":{"status":"insufficient"}},"comboStatus":{"g":{"problem":problem}}});
    let out =
        serde_json::to_value(outcome("/app/dashboard/canvas/content/get", data.clone())).unwrap();
    assert_eq!(out["data"], data);
    assert_eq!(out["status"], "partial");
    assert_eq!(out["warnings"][0]["details"]["collectionId"], "c");
    assert_eq!(out["warnings"][1]["details"]["comboId"], "g");
    let data = json!({"cards":[],"resolvedCollections":{"scene":{"status":"ready","members":[{
        "cardId":"member","problem":problem,"widgets":[{"widgetId":"widget","problem":problem}]
    }]}}});
    let out =
        serde_json::to_value(outcome("/app/dashboard/canvas/content/get", data.clone())).unwrap();
    assert_eq!(out["status"], "partial");
    assert_eq!(out["data"], data);
    assert_eq!(
        out["warnings"][0]["details"],
        json!({"collectionId":"scene","cardId":"member"})
    );
    assert_eq!(
        out["warnings"][1]["details"],
        json!({"collectionId":"scene","cardId":"member","widgetId":"widget"})
    );
}

#[test]
fn controls_are_explicit_closed_and_checked_against_disjoint_roles() {
    let mut t = template(
        "group",
        json!({"lamps":{"cardinality":{"min":2},"blueprintIds":["basic.device.light"]}}),
    );
    let action = CollectionAction::SetPower { power: true };
    assert!(t.role_for_action(&action).is_none());
    assert!(serde_json::to_value(&t).unwrap().get("controls").is_none());
    let binding = json!({"action":"setPower","role":"lamps"});
    t.controls
        .push(serde_json::from_value(binding.clone()).unwrap());
    assert_eq!(t.role_for_action(&action), Some("lamps"));
    assert_eq!(t.role_for_action(&CollectionAction::LockAll {}), None);
    assert!(t.validate().is_ok());
    assert_eq!(serde_json::to_value(&t).unwrap()["controls"][0], binding);
    let members: Vec<_> = (0..12000)
        .map(|id| view(&id.to_string(), "light"))
        .collect();
    assert_eq!(
        match_blueprints(std::slice::from_ref(&t), &members)
            .unwrap()
            .roles["lamps"][11999]
            .card_id,
        "11999"
    );
    for invalid in [
        json!({"action":"unlockAll","role":"lamps"}),
        json!({"action":"setPower","role":"lamps","extra":1}),
    ] {
        assert!(serde_json::from_value::<CollectionControlBinding>(invalid).is_err());
    }
    t.controls.push(t.controls[0].clone());
    assert!(t.validate().is_err());
    t.controls.pop();
    t.controls[0].role = "lights".into();
    assert!(t.validate().is_err());
    t.controls.clear();
    t.blueprint_id = "basic.device.group".into();
    assert!(t.validate().is_err());
    assert!(template(
        "nested",
        json!({"x":{"cardinality":{"min":1},"blueprintIds":["owner.test.collection.group"]}})
    )
    .validate()
    .is_err());
}

#[test]
fn normalized_collection_schema_and_registry_agree() {
    let doc: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    let schema = jsonschema::validator_for(&json!({
        "definitions": {
            "collectionBlueprint": doc["definitions"]["collectionBlueprint"],
            "collectionControls": doc["definitions"]["collectionControls"]
        },
        "$ref": "#/definitions/collectionBlueprint"
    }))
    .unwrap();
    let mut item = json!({
        "blueprintId":"vendor.ui.collection.lights",
        "inputs":{"lamps":{"cardinality":{"min":2},"blueprintIds":["basic.device.light"]}}
    });
    assert!(schema.is_valid(&item));
    let mut boundary = item.clone();
    let id = "a.b.collection.";
    boundary["blueprintId"] = json!(format!("{id}{}", "x".repeat(512 - id.len())));
    boundary["inputs"]["lamps"]["blueprintIds"][0] = json!(format!("a.b.{}", "x".repeat(508)));
    boundary["inputs"]["lamps"]["cardinality"] = json!({"min": i32::MAX, "max": i32::MAX});
    let valid = |v: &serde_json::Value| {
        serde_json::from_value::<CollectionBlueprint>(v.clone()).is_ok_and(|b| b.validate().is_ok())
    };
    assert!(schema.is_valid(&boundary) && valid(&boundary));
    for key in [
        "/blueprintId",
        "/inputs/lamps/blueprintIds/0",
        "/inputs/lamps/cardinality/min",
        "/inputs/lamps/cardinality/max",
    ] {
        let mut bad = boundary.clone();
        if key.ends_with("/min") {
            bad["inputs"]["lamps"]["cardinality"]
                .as_object_mut()
                .unwrap()
                .remove("max");
        }
        let field = bad.pointer_mut(key).unwrap();
        *field = match field.as_str() {
            Some(id) => json!(format!("{id}x")),
            None => json!(2147483648_u64),
        };
        assert!(!schema.is_valid(&bad), "schema accepted {key}");
        assert!(!valid(&bad), "validator accepted {key}");
    }
    let actions = doc["definitions"]["collectionControls"]["items"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap();
    assert_eq!(actions.len(), 9);
    for action in actions {
        item["controls"] = json!([{"action":action,"role":"lamps"}]);
        assert!(schema.is_valid(&item));
        let parsed: CollectionBlueprint = serde_json::from_value(item.clone()).unwrap();
        assert_eq!(
            parsed.validate().is_ok(),
            matches!(action.as_str(), Some("setPower" | "setBrightness"))
        );
    }
    item["controls"] = json!([{"action":"unlockAll","role":"lamps"}]);
    assert!(!schema.is_valid(&item));
    item["controls"] = json!([]);
    item["inputs"]["lamps"]["blueprintIds"] = json!(["basic.device.collection.lights"]);
    assert!(!schema.is_valid(&item));
    let problem = jsonschema::validator_for(&doc["definitions"]["collectionProblem"]).unwrap();
    for code in ["not_found", "unavailable"] {
        assert!(problem.is_valid(&json!({"code":code,"message":"diagnostic"})));
    }
    assert!(!problem.is_valid(&json!({"code":"unknown","message":"diagnostic"})));
}

#[test]
fn adding_unbounded_optional_role_keeps_existing_bindings() {
    let old = template(
        "lights",
        json!({"lights":{"cardinality":{"min":2},"blueprintIds":["basic.device.light"]}}),
    );
    let new = template(
        "lights",
        json!({"lights":{"cardinality":{"min":2},"blueprintIds":["basic.device.light"]},
        "info":{"cardinality":{"min":0},"blueprintIds":["basic.device.media"]}}),
    );
    let mut members = vec![view("a", "light"), view("b", "light")];
    let saved = match_blueprints(&[old], &members).unwrap();
    assert_eq!(
        match_blueprints(std::slice::from_ref(&new), &members).unwrap(),
        saved
    );
    members.extend([view("c", "media"), view("d", "media")]);
    let expanded = match_blueprints(&[new], &members).unwrap();
    assert_eq!(expanded.roles["info"].len(), 2);
    assert_eq!(expanded.roles["lights"], saved.roles["lights"]);
}

#[test]
fn creation_rejects_invalid_identity_title_and_drafts() {
    let draft = json!({"layoutSize":"md","items":[]});
    for patch in [
        json!({"blueprintId":" bad"}),
        json!({"title":"💡".repeat(513)}),
        json!({"rootDraft":draft,"rootDrafts":[draft]}),
        json!({"rootDrafts":[draft,draft,draft,draft]}),
    ] {
        let mut input = json!({"canvasId":"c","expectedRevision":0,"blueprintId":"basic.device.collection.lights","scope":{"kind":"space"}});
        input
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(serde_json::from_value::<CreateCollectionInput>(input).is_err());
    }
}

#[test]
fn rooms_are_closed_canonical_and_warn_without_losing_members() {
    let parsed: CollectionScope =
        serde_json::from_value(json!({"kind":"rooms","roomIds":["😀","a","中"]})).unwrap();
    assert_eq!(parsed.room_ids(), ["a", "中", "😀"]);
    for ids in [
        json!([]),
        json!(["a"]),
        json!(["a", "a"]),
        json!(["a", " b"]),
        json!(["a", "b\nc"]),
        json!(["a", 1]),
        json!(["a", "b".repeat(513)]),
    ] {
        assert!(
            serde_json::from_value::<CollectionScope>(json!({"kind":"rooms","roomIds":ids}))
                .is_err()
        );
    }
    assert!(serde_json::from_value::<CollectionScope>(
        json!({"kind":"rooms","roomIds":["a","b"],"roomId":"a"})
    )
    .is_err());
    for status in ["ready", "insufficient"] {
        let data = json!({"cards":[],"resolvedCollections":{"scene":{"status":status,"scope":parsed,"problem":{"code":"partial_scope","message":"Some rooms in this collection no longer exist"},"members":[{"cardId":"m"}]},"empty":{"status":"insufficient","problem":null}}});
        let out = serde_json::to_value(app_facade_api::response::outcome(
            "/app/dashboard/canvas/content/get",
            data.clone(),
        ))
        .unwrap();
        assert_eq!(out["status"], "partial");
        assert_eq!(out["warnings"].as_array().unwrap().len(), 1);
        assert_eq!(out["warnings"][0]["details"]["collectionId"], "scene");
        assert_eq!(out["data"], data);
    }
}

#[test]
fn device_matches_require_unique_entity_views_and_canonical_roles() {
    assert!(serde_json::from_value::<CollectionDeviceMatch>(json!({
        "role": "motion_2",
        "blueprintId": "basic.device.motionDetection"
    }))
    .is_ok());
    for (role, id) in [
        ("", "basic.device.motionDetection"),
        ("Motion", "basic.device.motionDetection"),
        ("lights", "basic.device.collection"),
        ("lights", "basic.device.collection.lights"),
    ] {
        assert!(serde_json::from_value::<CollectionDeviceMatch>(json!({
            "role": role,
            "blueprintId": id
        }))
        .is_err());
    }
    assert!(serde_json::from_value::<CollectionDevice>(json!({
        "entityId": "",
        "name": "Device",
        "matches": [{"role": "lights", "blueprintId": "basic.device.light"}]
    }))
    .is_err());
    let mut wire = json!({
        "entityId": "e", "name": "Outlet",
        "matches": [{"role":"devices","blueprintId":"basic.device.powerOnOff"}]
    });
    for context in [
        json!({}),
        json!({"roomName":"Study","primaryBlueprintId":"basic.device.energy"}),
    ] {
        wire.as_object_mut()
            .unwrap()
            .extend(context.as_object().unwrap().clone());
        let device: CollectionDevice = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(device).unwrap(), wire);
    }
    let accepts = |role: &str, blueprint_id: &str| {
        serde_json::from_value::<CollectionDevice>(json!({
            "entityId":"e", "name":"Device", "matches":[
                {"role":"lights", "blueprintId":"basic.device.light"},
                {"role":role, "blueprintId":blueprint_id}
            ]
        }))
        .is_ok()
    };
    assert!(accepts("motion_2", "basic.device.motionDetection"));
    for role in ["", "Motion", "_alarm", "role-x", "kind ", "role\n"] {
        assert!(!accepts(role, "basic.device.motionDetection"));
    }
    for id in [
        "basic.device.light",
        "basic.device.collection",
        "basic.device.collection.lights",
        "basic.device",
        "basic.0bad.x",
    ] {
        assert!(!accepts("other", id));
    }
    let collection_schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    let layout_schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    let layout_id = layout_schema["$id"].as_str().unwrap().to_string();
    let collection_id = collection_schema["$id"].as_str().unwrap().to_string();
    for def in ["collectionDevice", "availableCollectionDevice"] {
        let wrapped = json!({
            "$ref": format!("{collection_id}#/definitions/{def}")
        });
        let validator = jsonschema::draft7::options()
            .with_resource(
                layout_id.clone(),
                jsonschema::Resource::from_contents(layout_schema.clone()).unwrap(),
            )
            .with_resource(
                collection_id.clone(),
                jsonschema::Resource::from_contents(collection_schema.clone()).unwrap(),
            )
            .build(&wrapped)
            .expect("valid Draft-07 schema");
        let mut ok = json!({
            "entityId": "e",
            "name": "Lamp",
            "matches": [
                {"role": "lights", "blueprintId": "basic.device.light"},
                {"role": "motion_2", "blueprintId": "basic.device.motionDetection"}
            ]
        });
        if def == "availableCollectionDevice" {
            ok["excluded"] = json!(false);
        }
        assert!(validator.is_valid(&ok));
        let mut bad_col = ok.clone();
        bad_col["matches"][1]["blueprintId"] = json!("basic.device.collection");
        assert!(!validator.is_valid(&bad_col));
        let mut bad_id = ok.clone();
        bad_id["entityId"] = json!("");
        assert!(!validator.is_valid(&bad_id));
    }
}

#[test]
fn every_control_needs_positive_capacity_and_an_explicit_actionable_pattern() {
    let corpus: serde_json::Value = serde_json::from_str(COLLECTION_CONFORMANCE_JSON).unwrap();
    let policy = collection_controls();
    let patterns: std::collections::BTreeSet<_> = policy
        .values()
        .flat_map(|rule| rule.actionable.keys().chain(rule.skipped.keys()))
        .collect();
    let valid = |action: &serde_json::Value, ids: serde_json::Value, max: &serde_json::Value| {
        let mut blueprint = template(
            "test",
            json!({
                "required":{"cardinality":{"min":2},"blueprintIds":["basic.device.motionDetection"]},
                "controlled":{"cardinality":{"min":0,"max":max},"blueprintIds":ids}
            }),
        );
        blueprint
            .controls
            .push(serde_json::from_value(json!({"action":action,"role":"controlled"})).unwrap());
        blueprint.validate().is_ok()
    };
    assert_eq!(policy.len(), corpus["commands"].as_array().unwrap().len());
    for command in corpus["commands"].as_array().unwrap() {
        let action = &command["action"];
        let kind: CollectionActionKind = serde_json::from_value(action.clone()).unwrap();
        let rule = &policy[&kind];
        let first = rule.actionable.keys().next().unwrap();
        assert!(!valid(action, json!([first]), &json!(0)));
        for id in &patterns {
            let active = rule.actionable.contains_key(*id);
            let skip = rule.skipped.contains_key(*id);
            assert!(!(active && skip));
            assert_eq!(valid(action, json!([id]), &json!(null)), active);
            if first != *id {
                assert_eq!(
                    valid(action, json!([first, id]), &json!(null)),
                    active || skip
                );
            }
        }
    }
    for case in corpus["controlledRoles"].as_array().unwrap() {
        assert_eq!(
            valid(&case["action"], case["patterns"].clone(), &case["max"]),
            case["valid"],
            "{case}"
        );
    }
}

#[test]
fn empty_optional_role_is_a_successful_noop_for_declared_actions_only() {
    let corpus: serde_json::Value = serde_json::from_str(COLLECTION_CONFORMANCE_JSON).unwrap();
    let row = &corpus["emptyOptionalRole"];
    let blueprint: CollectionBlueprint = serde_json::from_value(row["blueprint"].clone()).unwrap();
    blueprint.validate().unwrap();
    assert!(blueprint.ready(&serde_json::from_value(row["bindings"].clone()).unwrap()));
    let input: CollectionCommandInput = serde_json::from_value(row["request"].clone()).unwrap();
    assert_eq!(blueprint.role_for_action(&input.command), Some("lamps"));
    assert_eq!(
        blueprint.role_for_action(&CollectionAction::LockAll {}),
        None
    );
    assert_eq!(
        json!(CommandOutcome::from_members([])),
        row["response"]["outcome"]
    );
    let response = json!(app_facade_api::response::outcome(
        COMMAND,
        row["response"].clone()
    ));
    assert_eq!(response["status"], row["status"]);
    assert!(response
        .get("warnings")
        .is_none_or(|w| w == &row["warnings"]));
    for case in corpus["outcomes"].as_array().unwrap() {
        let members: Vec<MemberOutcome> = serde_json::from_value(case["members"].clone()).unwrap();
        assert_eq!(json!(CommandOutcome::from_members(members)), case["result"]);
    }
    let mut output: CollectionRecommendationsOutput =
        serde_json::from_value(json!({"spaceId":"s","recommendations":[]})).unwrap();
    assert!(json!(output).get("collectionDefinitions").is_none());
    output.collection_definitions.insert(
        blueprint.blueprint_id,
        CollectionBlueprintDefinition {
            inputs: blueprint.inputs,
            controls: blueprint.controls,
        },
    );
    let canvas = CanvasContentCollections {
        collection_definitions: output.collection_definitions.clone(),
    };
    assert_eq!(
        json!(canvas)["collectionDefinitions"],
        json!(output)["collectionDefinitions"]
    );
}

#[test]
fn collection_definition_is_closed_inside_an_extensible_canvas_response() {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Canvas {
        canvas_id: String,
        #[serde(flatten)]
        collections: CanvasContentCollections,
    }

    let id = "basic.device.collection.lights";
    let mut value = json!({
        "canvasId": "canvas",
        "revision": 12,
        "collectionDefinitions": {
            (id): {
                "inputs": {"lamps":{"cardinality":{"min":2},"blueprintIds":["basic.device.light"]}},
                "controls": []
            }
        }
    });
    let canvas: Canvas = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(canvas.canvas_id, "canvas");
    assert!(canvas.collections.collection_definitions[id]
        .controls
        .is_empty());
    value["collectionDefinitions"][id]["extra"] = json!(true);
    assert!(serde_json::from_value::<Canvas>(value).is_err());
}

#[test]
fn native_command_witnesses_cover_exactly_the_control_matrix_actions() {
    use std::collections::BTreeSet;
    let matrix: serde_json::Value = serde_json::from_str(COLLECTION_CONTROLS_JSON).unwrap();
    let corpus: serde_json::Value = serde_json::from_str(COLLECTION_CONFORMANCE_JSON).unwrap();
    let actions = matrix["actions"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let witnesses = corpus["nativeCommands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["action"].as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert!(!actions.is_empty());
    assert_eq!(witnesses, actions);
}

#[test]
fn include_suppressed_defaults_false_and_respects_the_control_matrix() {
    let doc: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-collection.v1.schema.json"
    ))
    .unwrap();
    let schema = jsonschema::validator_for(&json!({
        "definitions": {
            "collectionBlueprint": doc["definitions"]["collectionBlueprint"],
            "collectionControls": doc["definitions"]["collectionControls"]
        },
        "$ref": "#/definitions/collectionBlueprint"
    }))
    .unwrap();

    let default_json = json!({
        "blueprintId": "basic.device.collection.consumables",
        "inputs": {
            "devices": {
                "cardinality": {"min": 2},
                "blueprintIds": ["basic.device.consumables"]
            }
        }
    });
    let default_bp: CollectionBlueprint = serde_json::from_value(default_json.clone()).unwrap();
    assert!(!default_bp.inputs["devices"].include_suppressed);
    assert_eq!(serde_json::to_value(&default_bp).unwrap(), default_json);
    assert!(schema.is_valid(&default_json));

    let suppressed_json = json!({
        "blueprintId": "basic.device.collection.consumables",
        "inputs": {
            "devices": {
                "cardinality": {"min": 2},
                "blueprintIds": ["basic.device.consumables"],
                "includeSuppressed": true
            }
        }
    });
    let suppressed_bp: CollectionBlueprint =
        serde_json::from_value(suppressed_json.clone()).unwrap();
    assert!(suppressed_bp.inputs["devices"].include_suppressed);
    suppressed_bp.validate().unwrap();
    assert_eq!(
        serde_json::to_value(&suppressed_bp).unwrap(),
        suppressed_json
    );
    assert!(schema.is_valid(&suppressed_json));

    // Static combo matching still works cleanly on standalone surviving views.
    let members = vec![view("a", "consumables"), view("b", "consumables")];
    assert_eq!(
        match_blueprints(std::slice::from_ref(&suppressed_bp), &members)
            .unwrap()
            .roles["devices"]
            .len(),
        2
    );

    // Non-boolean includeSuppressed is rejected by both schema and Rust deserialization.
    for bad_value in [json!("true"), json!(1), json!(null)] {
        let mut bad = suppressed_json.clone();
        bad["inputs"]["devices"]["includeSuppressed"] = bad_value;
        assert!(!schema.is_valid(&bad), "{bad}");
        assert!(serde_json::from_value::<CollectionBlueprint>(bad).is_err());
    }

    let controlled_suppressed: CollectionBlueprint = serde_json::from_value(json!({
        "blueprintId": "basic.device.collection.power",
        "inputs": {
            "switches": {
                "cardinality": {"min": 2},
                "blueprintIds": ["basic.device.powerOnOff"],
                "includeSuppressed": true
            }
        },
        "controls": [{"action": "setPower", "role": "switches"}]
    }))
    .unwrap();
    controlled_suppressed.validate().unwrap();
    let mut forbidden = serde_json::to_value(&controlled_suppressed).unwrap();
    for action in ["lockAll", "setBrightness"] {
        forbidden["controls"][0]["action"] = json!(action);
        assert!(
            serde_json::from_value::<CollectionBlueprint>(forbidden.clone())
                .unwrap()
                .validate()
                .is_err()
        );
    }
    assert!(match_blueprints(
        &[controlled_suppressed],
        &[view("a", "powerOnOff"), view("b", "powerOnOff")]
    )
    .is_some());

    // An uncontrolled role with includeSuppressed: true may coexist with a separate controlled role.
    let mixed: CollectionBlueprint = serde_json::from_value(json!({
        "blueprintId": "basic.device.collection.mixed",
        "inputs": {
            "lights": {
                "cardinality": {"min": 1},
                "blueprintIds": ["basic.device.light"]
            },
            "supplies": {
                "cardinality": {"min": 1},
                "blueprintIds": ["basic.device.consumables"],
                "includeSuppressed": true
            }
        },
        "controls": [{"action": "setPower", "role": "lights"}]
    }))
    .unwrap();
    mixed.validate().unwrap();
}
