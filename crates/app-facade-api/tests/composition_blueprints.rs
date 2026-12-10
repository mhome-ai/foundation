use app_facade_api::composition::*;
use serde_json::json;

fn template(id: &str, inputs: serde_json::Value) -> CompositionBlueprint {
    serde_json::from_value(
        json!({"blueprintId":format!("basic.device.composition.{id}"),"inputs":inputs}),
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
    let presentation = json!({"mode":"blueprint","blueprintId":"basic.device.composition.lights","roles":{"lights":[{"cardId":"a","viewId":"v-a"},{"cardId":"b","viewId":"v-b"}]},"gridSizes":{"sm":size,"md":size,"lg":size},"fusionSizes":{"sm":size,"md":size,"lg":size}});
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
