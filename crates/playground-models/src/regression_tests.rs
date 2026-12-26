use super::*;
fn m(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}
fn device(model: &str, attributes: Value) -> DeviceInstance {
    DeviceInstance {
        id: "a".into(),
        display_name: "A".into(),
        model_id: model.into(),
        attributes: m(attributes),
    }
}
#[test]
fn all_profiles_have_valid_defaults_and_reject_unknown_observations_without_mutation() {
    for model in known_model_ids() {
        let d =
            normalize_instance(device(model, json!({}))).unwrap_or_else(|e| panic!("{model}: {e}"));
        snapshot_device(&d, vec![]).unwrap_or_else(|e| panic!("{model}: {e}"));
        for cap in capabilities(model)
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("state.") || c.starts_with("event."))
        {
            let mut a = d.attributes.clone();
            let old = a.clone();
            assert!(
                apply_observed_payload(model, &mut a, cap, &m(json!({"notAField":true}))).is_err(),
                "{model} {cap}"
            );
            assert_eq!(a, old, "{model} {cap}");
        }
    }
}
#[test]
fn invalid_types_options_and_ranges_never_commit_and_valid_partial_updates_round_trip() {
    for (model, cap, bad, valid) in [
        (
            LIGHT_RGB_DIMMER_V1,
            "state.lightBrightness",
            json!({"brightness":"bad"}),
            json!({"brightness":50.5}),
        ),
        (
            CONTACT_SENSOR_V1,
            "state.contactSensor",
            json!({"state":"garbage"}),
            json!({"state":"open"}),
        ),
        (
            AIR_MONITOR_V1,
            "state.airComposition",
            json!({"pm25":-1}),
            json!({"pm25":null}),
        ),
        (
            VACUUM_V1,
            "state.vacuum",
            json!({"errors":[""]}),
            json!({"state":null,"errors":[]}),
        ),
        (
            BUTTON_SCENE_V1,
            "event.buttonPress",
            json!({"occurred":true,"pressedType":"bad"}),
            json!({"occurred":true,"pressedType":"double"}),
        ),
        (
            THERMOSTAT_FAN_V1,
            "state.thermostat",
            json!({"hvacMode":"heat","runningState":"cooling"}),
            json!({"hvacMode":"heat","runningState":"heat"}),
        ),
    ] {
        let mut a = default_attributes(model).unwrap();
        let old = a.clone();
        assert!(
            apply_observed_payload(model, &mut a, cap, &m(bad)).is_err(),
            "{cap}"
        );
        assert_eq!(a, old);
        apply_observed_payload(model, &mut a, cap, &m(valid)).unwrap();
        project_state(model, &a, cap).unwrap();
        validate_attributes(model, &a).unwrap();
    }
}
#[test]
fn failed_compound_commands_are_atomic_and_native_constraints_are_enforced() {
    for (model, cap, request) in [
        (
            THERMOSTAT_FAN_V1,
            "command.setThermostatMode",
            json!({"hvacMode":"heat","presetMode":"bad"}),
        ),
        (
            THERMOSTAT_FAN_V1,
            "command.setThermostatMode",
            json!({"hvacMode":"heat","presetMode":"home"}),
        ),
        (
            THERMOSTAT_FAN_V1,
            "command.setThermostatTemperature",
            json!({"coolingSetpoint":temperature(100.,"C")}),
        ),
        (
            LIGHT_RGB_DIMMER_V1,
            "command.setLightBrightness",
            json!({"brightness":999}),
        ),
        (
            LIGHT_RGB_DIMMER_V1,
            "command.setLightBrightness",
            json!({"brightness":0}),
        ),
        (
            LIGHT_RGB_DIMMER_V1,
            "command.setLightColorTemperature",
            json!({"colorTemperature":100}),
        ),
        (
            SPEAKER_MEDIA_BROADCAST_V1,
            "command.broadcast",
            json!({"audio":{"uri":"meowlink://artifact/a"},"volume":101}),
        ),
    ] {
        let mut a = default_attributes(model).unwrap();
        let old = a.clone();
        assert!(
            handle_command(model, &mut a, cap, &m(request)).is_err(),
            "{cap}"
        );
        assert_eq!(a, old);
    }
    let mut a = default_attributes(THERMOSTAT_FAN_V1).unwrap();
    handle_command(
        THERMOSTAT_FAN_V1,
        &mut a,
        "command.setThermostatTemperature",
        &m(json!({"coolingSetpoint":temperature(86.,"F")})),
    )
    .unwrap();
}
#[test]
fn malformed_initial_metadata_is_rejected_and_raw_feeder_commands_do_not_panic() {
    for metadata in [json!({}), json!({"availablePortions":null}), json!("bad")] {
        assert!(normalize_instance(device(PET_FEEDER_V1, json!({"metadata":metadata}))).is_err());
        let mut a = default_attributes(PET_FEEDER_V1).unwrap();
        a.insert("metadata".into(), metadata);
        let old = a.clone();
        assert!(handle_command(
            PET_FEEDER_V1,
            &mut a,
            "command.dispensePetFood",
            &m(json!({"portions":1}))
        )
        .is_err());
        assert_eq!(a, old);
    }
    assert!(normalize_instance(device(LIGHT_RGB_DIMMER_V1, json!({"oldBrightness":10}))).is_err());
}
#[test]
fn boost_completion_releases_saved_target_and_cancellation_preserves_later_setting() {
    let mut a = default_attributes(WATER_HEATER_V1).unwrap();
    handle_command(
        WATER_HEATER_V1,
        &mut a,
        "command.waterHeaterControl",
        &m(json!({"command":"startBoost","temporaryTargetTemperature":temperature(65.,"C")})),
    )
    .unwrap();
    apply_observed_payload(
        WATER_HEATER_V1,
        &mut a,
        "state.waterHeater",
        &m(json!({"boostState":"inactive"})),
    )
    .unwrap();
    handle_command(
        WATER_HEATER_V1,
        &mut a,
        "command.waterHeaterSetting",
        &m(json!({"targetTemperature":temperature(60.,"C")})),
    )
    .unwrap();
    handle_command(
        WATER_HEATER_V1,
        &mut a,
        "command.waterHeaterControl",
        &m(json!({"command":"cancelBoost"})),
    )
    .unwrap();
    assert_eq!(a["targetTemperature"], temperature(60., "C"));
    assert!(!a.contains_key("savedTargetTemperature"));
}
#[test]
fn catalogs_are_metadata_and_audio_identity_is_identical_on_both_call_paths() {
    for model in [SPEAKER_MEDIA_BROADCAST_V1, TV_V1] {
        let a = default_attributes(model).unwrap();
        assert!(!project_state(model, &a, "data.mediaAttributes")
            .unwrap()
            .is_empty());
    }
    let a = default_attributes(VACUUM_V1).unwrap();
    assert_eq!(
        project_discovery(VACUUM_V1, &a, "state.vacuum", "$f1").unwrap(),
        project_state(VACUUM_V1, &a, "data.vacuumAttributes").unwrap()
    );
    let a = default_attributes(ENERGY_MANAGER_V1).unwrap();
    assert!(
        project_discovery(ENERGY_MANAGER_V1, &a, "state.energyPlan", "$f1")
            .unwrap()
            .is_empty()
    );
    let a = default_attributes(HUMIDISTAT_V1).unwrap();
    assert!(
        project_discovery(HUMIDISTAT_V1, &a, "state.humidity", "$f1")
            .unwrap()
            .is_empty()
    );
    let mut a = default_attributes(SPEAKER_MEDIA_BROADCAST_V1).unwrap();
    let original_track = a["track"].clone();
    let original_playback = a["playbackState"].clone();
    handle_command(
        SPEAKER_MEDIA_BROADCAST_V1,
        &mut a,
        "command.broadcast",
        &m(json!({"audio":{"uri":"meowlink://artifact/test"},"volume":50.5})),
    )
    .unwrap();
    assert_eq!(a["lastAudio"], json!({"uri":"meowlink://artifact/test"}));
    assert_eq!(a["broadcastCount"], json!(1.0));
    assert_eq!(a["track"], original_track);
    assert_eq!(a["playbackState"], original_playback);
    assert_eq!(
        duration_seconds(Some(
            &json!({"_type":"Duration","value":0.001,"unit":"day"})
        )),
        Some(86.4)
    );
}
#[test]
fn changed_related_states_have_reports_without_duplicate_or_fabricated_transitions() {
    for (model, cap, input, related) in [
        (
            LIGHT_RGB_DIMMER_V1,
            "command.lightOnOff",
            json!({"command":"on"}),
            "state.power",
        ),
        (
            PLUG_ENERGY_V1,
            "command.powerOnOff",
            json!({"command":"on"}),
            "state.power",
        ),
        (
            COVER_GARAGE_DOOR_V1,
            "command.coverControl",
            json!({"command":"open"}),
            "state.contactSensor",
        ),
        (
            SPEAKER_MEDIA_BROADCAST_V1,
            "command.playMedia",
            json!({"providerMediaContentId":"playlist:dinner"}),
            "state.mediaTrack",
        ),
    ] {
        let mut a = default_attributes(model).unwrap();
        let result = handle_command(model, &mut a, cap, &m(input)).unwrap();
        let reports = result
            .events
            .iter()
            .filter(|e| e.capability == related)
            .collect::<Vec<_>>();
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].payload,
            json!(project_state(model, &a, related).unwrap())
        );
    }
}

#[test]
fn charger_operation_limit_is_independent_of_saved_limit_and_charger_feedback() {
    let m = energy_models::EV_CHARGER_V1;
    let mut attrs = default_attributes(m).unwrap();
    let data = project_discovery(m, &attrs, "state.evCharger", "$f1").unwrap();
    assert_eq!(data["supportedSettings"], json!(["mode", "currentLimit"]));
    let changes = json!({"vehicleBatteryCapacity":62.5,"nextChargeStartAt":{"_type":"Timestamp","value":1800000000000_u64},
        "nextChargeEnergyToAdd":null,"nextChargeTargetBatteryLevel":80,"sessionDischargedEnergy":3.25});
    apply_observed_payload(
        m,
        &mut attrs,
        "state.evCharger",
        changes.as_object().unwrap(),
    )
    .unwrap();
    for (key, v) in changes.as_object().unwrap() {
        assert!(data["supportedStates"]
            .as_array()
            .unwrap()
            .contains(&json!(key)));
        assert_eq!(attrs["ev"].get(key), Some(v));
    }
    let before = attrs.clone();
    for invalid in [
        json!({"nextChargeTargetBatteryLevel":101}),
        json!({"nextChargeStartAt":1800000000}),
        json!({"sessionDischargedEnergy":-1}),
    ] {
        assert!(apply_observed_payload(
            m,
            &mut attrs,
            "state.evCharger",
            invalid.as_object().unwrap()
        )
        .is_err());
        assert!(handle_command(
            m,
            &mut attrs,
            "command.evChargerSetting",
            invalid.as_object().unwrap()
        )
        .is_err());
        assert_eq!(attrs, before);
    }
    let out = handle_command(
        m,
        &mut attrs,
        "command.evChargerControl",
        json!({"command":"enableCharging","currentLimit":12.5})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(out.events.len(), 1);
    assert_eq!(attrs["ev"]["effectiveChargeCurrentLimit"], 12.5);
    assert_eq!(attrs["settings"]["currentLimit"], 16);
    handle_command(
        m,
        &mut attrs,
        "command.evChargerSetting",
        json!({"currentLimit":24}).as_object().unwrap(),
    )
    .unwrap();
    assert_eq!(attrs["ev"]["effectiveChargeCurrentLimit"], 12.5);
    handle_command(
        m,
        &mut attrs,
        "command.evChargerControl",
        json!({"command":"disable"}).as_object().unwrap(),
    )
    .unwrap();
    assert_eq!(attrs["ev"]["effectiveChargeCurrentLimit"], 24);
    assert_eq!(attrs["settings"]["currentLimit"], 24);
}
#[test]
fn plug_observations_keep_signed_quantities_separate_from_active_power() {
    let mut plug = default_attributes(PLUG_ENERGY_V1).unwrap();
    let report = json!({"reactivePower":-6.5,"apparentPower":null});
    apply_observed_payload(
        PLUG_ENERGY_V1,
        &mut plug,
        "state.power",
        report.as_object().unwrap(),
    )
    .unwrap();
    let v = project_state(PLUG_ENERGY_V1, &plug, "state.power").unwrap();
    assert_eq!(v["power"].as_f64(), Some(0.0));
    assert_eq!(v["reactivePower"], -6.5);
    assert!(v["apparentPower"].is_null());
    let mut light = default_attributes(LIGHT_RGB_DIMMER_V1).unwrap();
    assert!(apply_observed_payload(
        LIGHT_RGB_DIMMER_V1,
        &mut light,
        "state.power",
        report.as_object().unwrap()
    )
    .is_err());
}
