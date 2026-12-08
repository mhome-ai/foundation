use playground_models::*;
use serde_json::{json, Value};

#[test]
fn every_registered_model_has_a_complete_nonparameterized_snapshot() {
    for model in known_model_ids() {
        let device = normalize_instance(DeviceInstance {
            id: "fixture".into(),
            display_name: "Fixture".into(),
            model_id: (*model).into(),
            attributes: Default::default(),
        })
        .unwrap();
        let snapshot = snapshot_device(&device, vec![]).unwrap_or_else(|e| panic!("{model}: {e}"));
        let unique = snapshot
            .capabilities
            .iter()
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), snapshot.capabilities.len(), "{model}");
        assert!(!snapshot.capability_data.is_empty(), "{model}");
    }
}

#[test]
fn playback_accepts_current_sources_and_rejects_old_or_ambiguous_inputs_atomically() {
    let model = SPEAKER_MEDIA_BROADCAST_V1;
    let mut attrs = default_attributes(model).unwrap();
    let catalog = project_state(model, &attrs, "data.mediaBrowse").unwrap();
    assert_eq!(
        catalog["items"][0]["providerMediaContentId"],
        "playlist:dinner"
    );
    assert!(catalog["items"][0].get("mediaContentId").is_none());
    for input in [
        json!({"providerMediaContentId":"playlist:dinner"}),
        json!({"mediaContent":{"uri":"meow-artifact://fixture/audio"}}),
    ] {
        let result = handle_command(
            model,
            &mut attrs,
            "command.playMedia",
            input.as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(result.events[0].payload["state"], "playing");
    }
    for input in [
        json!({"mediaContentId":"playlist:dinner"}),
        json!({"providerMediaContentId":"missing"}),
        json!({"providerMediaContentId":"playlist:dinner","mediaContent":{"uri":"meow-artifact://fixture/audio"}}),
    ] {
        let before = attrs.clone();
        assert!(handle_command(
            model,
            &mut attrs,
            "command.playMedia",
            input.as_object().unwrap()
        )
        .is_err());
        assert_eq!(attrs, before);
    }
}

#[test]
fn humidity_reported_modes_and_selectable_modes_are_independent() {
    let mut attrs = default_attributes(HUMIDISTAT_V1).unwrap();
    attrs.insert(
        "selectableHumidityModes".into(),
        json!(["off", "dehumidify"]),
    );
    let data = project_discovery(HUMIDISTAT_V1, &attrs, "data.humidistatAttributes", "").unwrap();
    assert_eq!(data["selectableModes"], json!(["off", "dehumidify"]));
    assert!(data["reportableModes"]
        .as_array()
        .unwrap()
        .contains(&json!("auto")));
    assert!(data.get("availableModes").is_none());
    assert_eq!(
        project_state(HUMIDISTAT_V1, &attrs, "state.humidistatSetting").unwrap()["mode"],
        "auto"
    );
    let before = attrs.clone();
    assert!(handle_command(
        HUMIDISTAT_V1,
        &mut attrs,
        "command.humidistatSetting",
        json!({"mode":"auto"}).as_object().unwrap()
    )
    .is_err());
    assert_eq!(attrs, before);
    assert_ne!(data["selectableModes"], Value::Null);
}

#[test]
fn fixture_validation_and_read_only_laundry_choices_match_the_current_contract() {
    for (model, attributes) in [
        (WATER_TANK_V1, json!({"purpose":"unknown"})),
        (
            WATER_HEATER_V1,
            json!({"temperature":{"_type":"Temperature","value":20,"unit":"K"}}),
        ),
        (DISHWASHER_V1, json!({"reading":{"progress":101}})),
        (
            CAMERA_V1,
            json!({"viewport":{"x":90,"y":0,"width":50,"height":100}}),
        ),
    ] {
        assert!(
            normalize_instance(DeviceInstance {
                id: "invalid".into(),
                display_name: "Invalid".into(),
                model_id: model.into(),
                attributes: attributes.as_object().unwrap().clone()
            })
            .is_err(),
            "{model}"
        );
    }
    let mut attrs = default_attributes(WASHER_V1).unwrap();
    attrs.insert(
        "reportablePrograms".into(),
        json!(["Cottons", "Quick", "Local only"]),
    );
    attrs.insert("program".into(), json!("Local only"));
    let data = project_discovery(WASHER_V1, &attrs, "state.laundrySetting", "$f1").unwrap();
    assert!(data.get("availablePrograms").is_none());
    assert_eq!(data["selectablePrograms"], json!(["Cottons", "Quick"]));
    assert_eq!(
        project_state(WASHER_V1, &attrs, "state.laundrySetting").unwrap()["program"],
        "Local only"
    );
    let before = attrs.clone();
    assert!(handle_command(
        WASHER_V1,
        &mut attrs,
        "command.laundrySetting",
        json!({"program":"Local only"}).as_object().unwrap()
    )
    .is_err());
    assert_eq!(attrs, before);
}

#[test]
fn stopping_unknown_valve_feedback_and_restarting_jobs_do_not_reuse_false_observations() {
    let mut valve = default_attributes(VALVE_V1).unwrap();
    apply_observed_payload(
        VALVE_V1,
        &mut valve,
        "state.valve",
        json!({"position":null,"state":null}).as_object().unwrap(),
    )
    .unwrap();
    let stopped = handle_command(
        VALVE_V1,
        &mut valve,
        "command.setValve",
        json!({"command":"stop"}).as_object().unwrap(),
    )
    .unwrap();
    assert!(stopped.events[0].payload["state"].is_null());
    let mut washer = default_attributes(DISHWASHER_V1).unwrap();
    apply_observed_payload(
        DISHWASHER_V1,
        &mut washer,
        "state.dishwasher",
        json!({"state":"completed","progress":100})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    handle_command(
        DISHWASHER_V1,
        &mut washer,
        "command.dishwasherControl",
        json!({"command":"start"}).as_object().unwrap(),
    )
    .unwrap();
    let reading = project_state(DISHWASHER_V1, &washer, "state.dishwasher").unwrap();
    assert_eq!(reading["progress"], 0);
    assert!(reading["remainingTime"].is_null());
}
