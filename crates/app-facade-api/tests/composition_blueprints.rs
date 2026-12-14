use app_facade_api::composition::*;
use serde_json::json;

fn template(id: &str, inputs: serde_json::Value) -> CompositionBlueprint {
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
        json!({"lights":{"cardinality":{"min":2},"blueprintIds":["basic.device.light","basic.device.powerOnOff"]}}),
    );
    let members = vec![view("a", "light"), view("b", "powerOnOff")];
    let result = match_blueprints(std::slice::from_ref(&lights), &members).unwrap();
    assert_eq!(result.roles["lights"].len(), 2);
    assert_eq!(result.roles["lights"][1].view_id, "view-b");
    assert!(match_blueprints(
        std::slice::from_ref(&lights),
        &[members.clone(), vec![view("c", "temperature")]].concat()
    )
    .is_none());
    let mut group = members.clone();
    group[0].group = true;
    assert!(match_blueprints(std::slice::from_ref(&lights), &group).is_none());
    assert!(match_blueprints(&[lights.clone(),template("another",json!({"lights":{"cardinality":{"min":2},"blueprintIds":["basic.device.light","basic.device.powerOnOff"]}}))],&members).is_none());
    assert!(match_blueprints(&[lights], &[view("a", "light"), view("a", "light")]).is_none());
}
#[test]
fn role_counts_resolve_forced_choices_and_ambiguity_keeps_grid() {
    let t = template(
        "overlap",
        json!({"a":{"cardinality":{"min":1,"max":1},"blueprintIds":["basic.device.light","basic.device.temperature"]},"b":{"cardinality":{"min":1},"blueprintIds":["basic.device.light"]}}),
    );
    let result = match_blueprints(
        std::slice::from_ref(&t),
        &[view("lamp", "light"), view("sensor", "temperature")],
    )
    .unwrap();
    assert_eq!(result.roles["a"][0].card_id, "sensor");
    assert!(match_blueprints(&[t], &[view("a", "light"), view("b", "light")]).is_none());
}
#[test]
fn occupancy_accepts_presence_or_motion_and_sensors_accept_zero_of_either_measurement() {
    let occupancy = template(
        "light_occupancy",
        json!({"lights":{"cardinality":{"min":1},"blueprintIds":["basic.device.light","basic.device.powerOnOff"]},"sensors":{"cardinality":{"min":1},"blueprintIds":["basic.device.presence","basic.device.motion"]}}),
    );
    for pattern in ["presence", "motion"] {
        assert!(match_blueprints(
            std::slice::from_ref(&occupancy),
            &[view("a", "light"), view("b", pattern)]
        )
        .is_some());
    }
    let sensors = template(
        "temp_humi",
        json!({"sensors":{"cardinality":{"min":2},"blueprintIds":["basic.device.temperature","basic.device.humidity","basic.device.temp_humi"]}}),
    );
    for pattern in ["temperature", "humidity", "temp_humi"] {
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
        json!({"canvasId":"c","compositionId":"g","action":"setPower","power":true}),
        json!({"canvasId":"c","compositionId":"g","action":"setBrightness","brightness":45.0}),
    ] {
        let decoded: CompositionCommandInput = serde_json::from_value(command.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), command);
    }
    for command in [
        json!({"canvasId":"c","compositionId":"g","action":"toggle"}),
        json!({"canvasId":"c","compositionId":"g","action":"setPower","power":"on"}),
    ] {
        assert!(serde_json::from_value::<CompositionCommandInput>(command).is_err());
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
        "../schema/dashboard-composition.v1.schema.json"
    ))
    .unwrap();
    schema = schema["definitions"]["command"].clone();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for bad in [
        json!({"canvasId":"c","compositionId":"g","action":"setBrightness","brightness":0}),
        json!({"canvasId":"c","compositionId":"g","action":"setBrightness","brightness":101}),
        json!({"canvasId":"c","compositionId":"g","action":"setPower","power":true,"expectedRevision":1}),
        json!({"canvasId":"c","compositionId":"g","action":"setPower","power":true,"brightness":50}),
    ] {
        assert!(!validator.is_valid(&bad), "{bad}");
        assert!(
            serde_json::from_value::<CompositionCommandInput>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn saved_presentation_keeps_two_independent_sizes_and_exact_role_identity() {
    let size = json!({"w":1,"h":2});
    let presentation = json!({"mode":"blueprint","blueprintId":"basic.device.collection.lights","roles":{"lights":[{"cardId":"a","viewId":"v-a"},{"cardId":"b","viewId":"v-b"}]},"gridSizes":{"sm":size,"md":size,"lg":size},"fusionSizes":{"sm":size,"md":size,"lg":size}});
    let parsed: CompositionPresentation = serde_json::from_value(presentation.clone()).unwrap();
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
fn collection_is_a_root_variant_not_a_card_or_nested_composition() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/canvas-layout.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let rect = json!({"x":0,"y":0,"w":2,"h":3});
    let layouts = json!({"sm":rect,"md":rect,"lg":rect});
    let item = json!({"kind":"collection","id":"collection-1","blueprintId":"basic.device.collection.lights","scope":{"kind":"space"},"layouts":layouts});
    assert!(validator.is_valid(&json!({"schemaVersion":1,"items":[item]})));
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
            !validator.is_valid(&json!({"schemaVersion":1,"items":[bad]})),
            "{key}"
        );
    }
    let mut bad = item.clone();
    bad["layouts"]["lg"]["w"] = json!(7);
    assert!(!validator.is_valid(&json!({"schemaVersion":1,"items":[bad]})));
    let nested = json!({"kind":"composition","id":"g","layouts":layouts,"members":[item,{"cardId":"a","layouts":layouts}]});
    assert!(!validator.is_valid(&json!({"schemaVersion":1,"items":[nested]})));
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
        "../schema/dashboard-composition.v1.schema.json"
    ))
    .unwrap();
    schema = schema["definitions"]["command"].clone();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let base = json!({"canvasId":"c","compositionId":"g"});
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
        let decoded: CompositionCommandInput = serde_json::from_value(input.clone()).unwrap();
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
            serde_json::from_value::<CompositionCommandInput>(input.clone()).is_err(),
            "{input}"
        );
        assert!(!validator.is_valid(&input), "{input}");
    }
    assert!(serde_json::from_str::<CompositionCommandInput>(
        r#"{"canvasId":"c","compositionId":"g","action":"setCoverPosition","position":1e400}"#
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
        input["compositionId"] = json!("item");
        for (key, bad) in [
            ("canvasId", ""),
            ("canvasId", " "),
            ("canvasId", "_"),
            ("compositionId", ""),
            ("compositionId", "\t"),
        ] {
            let mut invalid = input.clone();
            invalid[key] = json!(bad);
            assert!(
                serde_json::from_value::<CompositionCommandInput>(invalid).is_err(),
                "{key} {bad:?}"
            );
        }
        assert!(serde_json::from_value::<CompositionCommandInput>(input).is_ok());
    }
}

#[test]
fn batch4_closed_actions_validate_unit_bounds_and_schema_parity() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-composition.v1.schema.json"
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
        input["compositionId"] = json!("g");
        assert!(validator.is_valid(&input), "{input}");
        let decoded: CompositionCommandInput = serde_json::from_value(input.clone()).unwrap();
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
            bad["compositionId"] = json!("g");
            assert!(!validator.is_valid(&bad), "{bad}");
            assert!(serde_json::from_value::<CompositionCommandInput>(bad).is_err());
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
        input["compositionId"] = json!("g");
        assert!(!validator.is_valid(&input), "{input}");
        assert!(serde_json::from_value::<CompositionCommandInput>(input).is_err());
    }
    for value in [".nan", ".inf", "-.inf"] {
        assert!(serde_yaml::from_str::<CollectionAction>(&format!(
            "action: setClimateTemperature\ntarget: cooling\ntemperature: {value}\nunit: C\n"
        ))
        .is_err());
        assert!(serde_yaml::from_str::<CompositionCommandInput>(&format!("canvasId: c\ncompositionId: g\naction: setClimateTemperature\ntarget: heating\ntemperature: {value}\nunit: F\n")).is_err());
    }
}

#[test]
fn command_ids_are_single_line_and_limited_by_code_points() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-composition.v1.schema.json"
    ))
    .unwrap();
    let validator = jsonschema::validator_for(&schema["definitions"]["command"]).unwrap();
    for field in ["canvasId", "compositionId"] {
        for (id, valid) in [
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
            ("_", field == "compositionId"),
            (&"💡".repeat(512), true),
            (&"x".repeat(513), false),
        ] {
            let mut input = json!({"canvasId":"canvas","compositionId":"item","action":"lockAll"});
            input[field] = json!(id);
            assert_eq!(validator.is_valid(&input), valid, "schema: {field} {id:?}");
            assert_eq!(
                serde_json::from_value::<CompositionCommandInput>(input).is_ok(),
                valid,
                "{field} {id:?}"
            );
        }
    }
}

#[test]
fn collection_identity_and_revision_boundaries() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../schema/dashboard-composition.v1.schema.json"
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
            "https://schemas.meowlink.app/canvas-layout.v1.schema.json",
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
        "../schema/dashboard-composition.v1.schema.json"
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
        let data = json!({"canvasId":"c","spaceId":"s","compositionId":"g","outcome":kind,"members":members});
        assert!(response.is_valid(&data));
        serde_json::from_value::<CompositionCommandOutput>(data.clone()).unwrap();
        let result = serde_json::to_value(outcome(
            "/app/dashboard/canvas/composition/command",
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
    let data = json!({"cards":[],"resolvedCollections":{"c":{"status":"unavailable","problem":problem},"ok":{"status":"insufficient"}},"compositionStatus":{"g":{"problem":problem}}});
    let out =
        serde_json::to_value(outcome("/app/dashboard/canvas/content/get", data.clone())).unwrap();
    assert_eq!(out["data"], data);
    assert_eq!(out["status"], "partial");
    assert_eq!(out["warnings"][0]["details"]["collectionId"], "c");
    assert_eq!(out["warnings"][1]["details"]["compositionId"], "g");
}
