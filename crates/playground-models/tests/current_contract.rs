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
    use artifact_api::{
        ArtifactMetadata, ArtifactProxyPolicy, ArtifactReference, ProxyArtifactMetadata,
    };
    let stored = |metadata| {
        ArtifactReference::stored("tenant", "space", "a".repeat(64), metadata)
            .unwrap()
            .uri()
            .unwrap()
    };
    let audio = stored(ArtifactMetadata::audio("audio/ogg", 20, None).unwrap());
    let image = stored(ArtifactMetadata::image("image/png", 20, 2, 3).unwrap());
    let proxy = ArtifactReference::proxy(
        "tenant",
        "space",
        ArtifactProxyPolicy::Direct,
        "AAAAAAAAAAAAAAAAAAAAAA",
        "AQEBAQEBAQEBAQEBAQEBAQ",
        ProxyArtifactMetadata::audio("audio/ogg", Some(20), None).unwrap(),
    )
    .unwrap()
    .uri()
    .unwrap();
    for input in [
        json!({"providerMediaContentId":"playlist:dinner"}),
        json!({"mediaContent":{"uri":audio}}),
    ] {
        let result = handle_command(
            model,
            &mut attrs,
            "command.playMedia",
            input.as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(result.events[0].payload["state"], "playing");
        assert!(!json!(attrs).to_string().contains("meowlink://"));
    }
    for input in [
        json!({"mediaContent":{"uri":image}}),
        json!({"mediaContent":{"uri":proxy}}),
        json!({"mediaContent":{"uri":audio,"extra":0}}),
        json!({"mediaContent":{"uri":"meowlink://artifact/fixture/audio"}}),
        json!({"mediaContentId":"playlist:dinner"}),
        json!({"providerMediaContentId":"missing"}),
        json!({"providerMediaContentId":"playlist:dinner","mediaContent":{"uri":audio}}),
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

#[test]
fn turn_on_brightness_is_applied_on_the_next_power_transition_only() {
    let id = LIGHT_RGB_DIMMER_V1;
    let mut a = default_attributes(id).unwrap();
    let set = "command.lightSetting";
    let power = "command.lightOnOff";
    let on = json!({"command":"on"});
    for bad in [
        json!({}),
        json!({"turnOnBrightness":101}),
        json!({"turnOnBrightness":30,"turnOnBrightnessMode":"restore"}),
        json!({"turnOnBrightnessMode":"off"}),
    ] {
        let old = a.clone();
        assert!(handle_command(id, &mut a, set, bad.as_object().unwrap()).is_err());
        assert_eq!(old, a);
    }
    let setting = json!({"turnOnBrightness":30});
    handle_command(id, &mut a, set, setting.as_object().unwrap()).unwrap();
    assert_eq!(a["brightness"], 55);
    assert_eq!(a["on"], false);
    let result = handle_command(id, &mut a, power, on.as_object().unwrap()).unwrap();
    assert_eq!(a["brightness"], 30);
    assert!(result
        .events
        .iter()
        .any(|e| e.capability == "state.lightBrightness"));
    handle_command(
        id,
        &mut a,
        "command.setLightBrightness",
        json!({"brightness":75}).as_object().unwrap(),
    )
    .unwrap();
    handle_command(id, &mut a, power, on.as_object().unwrap()).unwrap();
    assert_eq!(a["brightness"].as_f64(), Some(75.));
    apply_observed_payload(
        id,
        &mut a,
        "state.lightSetting",
        json!({"turnOnBrightnessMode":"restore"})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    handle_command(
        id,
        &mut a,
        power,
        json!({"command":"off"}).as_object().unwrap(),
    )
    .unwrap();
    handle_command(id, &mut a, power, on.as_object().unwrap()).unwrap();
    assert_eq!(a["brightness"].as_f64(), Some(75.));
}
#[test]
fn display_and_lock_sounds_leave_targets_and_operations_untouched() {
    let id = THERMOSTAT_FAN_V1;
    let mut a = default_attributes(id).unwrap();
    let before = project_state(id, &a, "state.thermostat").unwrap();
    let mut expected = project_state(id, &a, "state.thermostatSetting").unwrap();
    let units = json!({"displayTemperatureUnit":"fahrenheit"});
    expected.insert("displayTemperatureUnit".into(), json!("fahrenheit"));
    handle_command(
        id,
        &mut a,
        "command.thermostatSetting",
        units.as_object().unwrap(),
    )
    .unwrap();
    assert_eq!(
        project_state(id, &a, "state.thermostatSetting").unwrap(),
        expected
    );
    assert_eq!(project_state(id, &a, "state.thermostat").unwrap(), before);
    let id = LOCK_DEADBOLT_V1;
    let mut a = default_attributes(id).unwrap();
    let volume = json!({"soundVolume":"high"});
    assert!(handle_command(
        id,
        &mut a,
        "command.doorLockSetting",
        volume.as_object().unwrap()
    )
    .is_err());
    apply_observed_payload(
        id,
        &mut a,
        "state.doorLockSetting",
        volume.as_object().unwrap(),
    )
    .unwrap();
    assert_eq!(a["lockState"], "locked");
    assert_eq!(
        project_state(id, &a, "state.doorLockSetting").unwrap()["soundVolume"],
        "high"
    );
}

#[test]
fn saved_setting_catalogs_match_the_model_and_reject_partial_updates_atomically() {
    for (model, state, data, write, read_only) in [
        (
            LIGHT_RGB_DIMMER_V1,
            "state.lightSetting",
            "data.lightSettingAttributes",
            "command.lightSetting",
            false,
        ),
        (
            THERMOSTAT_FAN_V1,
            "state.thermostatSetting",
            "data.thermostatAttributes",
            "command.thermostatSetting",
            false,
        ),
        (
            LOCK_DEADBOLT_V1,
            "state.doorLockSetting",
            "data.doorLockAttributes",
            "command.doorLockSetting",
            true,
        ),
    ] {
        let mut a = default_attributes(model).unwrap();
        let catalog = project_state(model, &a, data).unwrap();
        assert_eq!(catalog, project_discovery(model, &a, state, "$f1").unwrap());
        assert_eq!(exposes_capability(model, write), !read_only);
        if !read_only {
            assert_eq!(catalog, project_discovery(model, &a, write, "$f1").unwrap());
        }
        let before = a.clone();
        let invalid = match model {
            LIGHT_RGB_DIMMER_V1 => json!({"turnOnBrightnessMode":"restore","turnOnBrightness":50}),
            THERMOSTAT_FAN_V1 => json!({"displayTemperatureUnit":"kelvin"}),
            _ => json!({"soundVolume":"loud"}),
        };
        assert!(
            apply_observed_payload(model, &mut a, state, invalid.as_object().unwrap()).is_err()
        );
        assert_eq!(a, before);
        if model == THERMOSTAT_FAN_V1 {
            assert_eq!(
                catalog["selectableDisplayTemperatureUnits"],
                json!(["celsius", "fahrenheit"])
            );
            assert!(handle_command(
                model,
                &mut a,
                write,
                json!({"displayTemperatureUnit":"fahrenheit","temperatureOffset":{"value":1}})
                    .as_object()
                    .unwrap()
            )
            .is_err());
            assert_eq!(a, before);
        }
    }
}

#[test]
fn switching_fades_patch_one_direction_without_resetting_the_level_or_changing_the_output() {
    let id = LIGHT_RGB_DIMMER_V1;
    let mut a = default_attributes(id).unwrap();
    let set = "command.lightSetting";
    let fields = project_discovery(id, &a, set, "$f1").unwrap();
    assert_eq!(
        fields["supportedSettings"],
        json!([
            "turnOnBrightness",
            "turnOnBrightnessMode",
            "fadeInDuration",
            "fadeOutDuration"
        ])
    );
    let d = |ms| json!({"_type":"Duration","unit":"ms","value":ms});
    for patch in [
        json!({"turnOnBrightness":25,"fadeOutDuration":d(2400)}),
        json!({"fadeInDuration":d(0)}),
    ] {
        let out = handle_command(id, &mut a, set, patch.as_object().unwrap()).unwrap();
        assert_eq!(out.events.len(), 1);
        assert_eq!(out.events[0].capability, "state.lightSetting");
    }
    assert_eq!(a["on"], false);
    assert_eq!(a["brightness"], 55);
    assert_eq!(
        a["turnOn"],
        json!({"turnOnBrightness":25,"fadeOutDuration":d(2400),"fadeInDuration":d(0)})
    );
    for patch in [
        json!({"fadeDuration":d(1)}),
        json!({"fadeInDuration":4}),
        json!({"fadeOutDuration":d(-1),"turnOnBrightness":20}),
        json!({"fadeInDuration":{"_type":"Duration","unit":"none","value":2}}),
    ] {
        let old = a.clone();
        assert!(handle_command(id, &mut a, set, patch.as_object().unwrap()).is_err());
        assert_eq!(old, a);
    }
    apply_observed_payload(
        id,
        &mut a,
        "state.lightSetting",
        json!({"turnOnBrightnessMode":"restore"})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        a["turnOn"],
        json!({"turnOnBrightnessMode":"restore","fadeOutDuration":d(2400),"fadeInDuration":d(0)})
    );
}

#[test]
fn cover_feedback_keeps_target_separate_from_position_until_stop_and_fault_clear() {
    for id in [COVER_SHADE_V1, COVER_GARAGE_DOOR_V1] {
        let mut a = default_attributes(id).unwrap();
        let cap = "state.cover";
        let state = json!({"opening":20,"motionState":"opening","openingState":"partially open","targetOpening":80,
            "remainingTime":{"_type":"Duration","unit":"sec","value":4},"errors":["obstructed","safetyStop"]});
        apply_observed_payload(id, &mut a, cap, state.as_object().unwrap()).unwrap();
        assert_eq!(
            project_state(id, &a, cap).unwrap(),
            *state.as_object().unwrap()
        );
        for bad in [
            json!({"targetOpening":-1}),
            json!({"remainingTime":4}),
            json!({"errors":["obstructed",""]}),
            json!({"errors":null}),
            json!({"opening":35,"targetOpening":101}),
        ] {
            let old = a.clone();
            assert!(apply_observed_payload(id, &mut a, cap, bad.as_object().unwrap()).is_err());
            assert_eq!(a, old);
        }
        let stopped = handle_command(
            id,
            &mut a,
            "command.coverControl",
            json!({"command":"stop"}).as_object().unwrap(),
        )
        .unwrap();
        let report = &stopped.events[0].payload;
        assert_eq!(report["opening"], 20);
        assert_eq!(report["targetOpening"], Value::Null);
        assert_eq!(report["remainingTime"]["value"], 0);
        assert_eq!(report["errors"], state["errors"]);
        apply_observed_payload(id, &mut a, cap, json!({"errors":[]}).as_object().unwrap()).unwrap();
        assert_eq!(project_state(id, &a, cap).unwrap()["errors"], json!([]));
    }
}

#[test]
fn cycle_feedback_is_atomic_and_separate_from_preselection() {
    for (id, family) in [
        (WASHER_V1, "laundry"),
        (DRYER_V1, "laundry"),
        (WASHER_DRYER_V1, "laundry"),
        (DISHWASHER_V1, "dishwasher"),
    ] {
        let mut attrs = default_attributes(id).unwrap();
        let cap = format!("state.{family}");
        let control = format!("command.{family}Control");
        let facts = project_discovery(id, &attrs, &cap, "$f1").unwrap();
        assert!(facts["reportableActivePrograms"]
            .as_array()
            .unwrap()
            .contains(&json!(if id == DISHWASHER_V1 {
                "maintenance"
            } else {
                "Maintenance"
            })));
        let selected =
            project_state(id, &attrs, &format!("{cap}Setting")).unwrap()["program"].clone();
        let started = handle_command(
            id,
            &mut attrs,
            &control,
            json!({"command":"start"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(started.events[0].payload["activeProgram"], selected);
        let payload = json!({"state":"paused","progress":32.5,"expectedFinishAt":{"_type":"Timestamp","value":1800000000000_u64},"errors":["cannotComplete"]});
        apply_observed_payload(id, &mut attrs, &cap, payload.as_object().unwrap()).unwrap();
        let current = project_state(id, &attrs, &cap).unwrap();
        assert_eq!(current["activeProgram"], selected);
        for (key, v) in payload.as_object().unwrap() {
            assert_eq!(current[key], *v);
        }
        for bad in [
            json!({"progress":101}),
            json!({"expectedFinishAt":1}),
            json!({"activeProgram":"invalid"}),
            json!({"phase":"invalid"}),
            json!({"errors":[""]}),
        ] {
            let before = attrs.clone();
            assert!(
                apply_observed_payload(id, &mut attrs, &cap, bad.as_object().unwrap()).is_err()
            );
            assert_eq!(attrs, before);
        }
        apply_observed_payload(
            id,
            &mut attrs,
            &cap,
            json!({"state":"failed","errors":[]}).as_object().unwrap(),
        )
        .unwrap();
        let again = handle_command(
            id,
            &mut attrs,
            &control,
            json!({"command":"start"}).as_object().unwrap(),
        )
        .unwrap();
        assert!(again.events[0].payload["expectedFinishAt"].is_null());
        assert_eq!(again.events[0].payload["progress"], 0);
    }
}
