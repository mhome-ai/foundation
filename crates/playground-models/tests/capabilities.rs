//! Exercise each deterministic operation. Runtime-only media is verified by Harness.
//! Selection arguments use native IDs at this boundary, after Core translation.
use playground_models::*;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

type Fields = Map<String, Value>;
fn command(m: &str, a: &mut Fields, name: &str, req: Value) -> CommandOutcome {
    handle_command(m, a, &format!("command.{name}"), req.as_object().unwrap())
        .unwrap_or_else(|err| panic!("{m}/{name}: {err}"))
}

fn sample(m: &str, a: &mut Fields, name: &str) -> Value {
    let sec = |value| json!({"_type":"Duration","unit":"sec","value":value});
    let vertices = json!([{"x":0,"y":0},{"x":100,"y":0},{"x":50,"y":100}]);
    match name {
        "createVideoZone" => json!({"purpose":"privacy","zoneName":"Side","vertices":vertices}),
        "updateVideoZone" => json!({"zone":"zone-1","vertices":vertices}),
        "removeVideoZone" => json!({"zone":"zone-1"}),
        "setVideoZoneDetection" => json!({"zone":"zone-1","enabledState":"disabled"}),
        "capturePrivacy" => json!({"mode":"on"}),
        "imageSetting" => json!({"flipMode":"on"}),
        "microphoneSetting" | "speakerSetting" => json!({"muteState":"mute"}),
        "ptzControl" => json!({"preset":"door"}),
        "createPtzPreset" => json!({"name":"Office"}),
        "replacePtzPreset" | "removePtzPreset" => json!({"preset":"door"}),
        "statusLightSetting" => json!({"brightnessLevel":"high"}),
        "localRecordingSetting" => json!({"videoRecordingMode":"on"}),
        "setVideoViewport" => json!({"x":5,"y":5,"width":80,"height":80}),
        "evChargerControl" => json!({"command":"enableCharging"}),
        "evChargerSetting" => json!({"currentLimit":24}),
        "requestPowerAdjustment" => json!({"power":1000,"duration":sec(30)}),
        "cancelPowerAdjustment" => {
            command(
                m,
                a,
                "requestPowerAdjustment",
                json!({"power":1000,"duration":sec(30)}),
            );
            json!({})
        }
        "setEnergyPreference" => json!({"balance":"balanced"}),
        "dishwasherSetting" => json!({"program":"normal"}),
        "dishwasherControl" | "ovenControl" | "microwaveControl" | "laundryControl" => {
            json!({"command":"start"})
        }
        "refrigeratorSetting" => json!({"mode":"eco"}),
        "ovenSetting" | "microwaveSetting" => json!({"cookTime":sec(45)}),
        "cooktopSetting" => json!({"powerLevel":"low"}),
        "cooktopControl" | "powerOnOff" | "lightOnOff" => json!({"command":"on"}),
        "dispensePetFood" => json!({"portions":2}),
        "setValve" => json!({"command":"open"}),
        "valveSetting" => json!({"defaultOpening":75}),
        "pumpSetting" => json!({"level":40}),
        "waterHeaterSetting" => json!({"awayState":"enabled"}),
        "waterHeaterControl" => json!({"command":"startBoost"}),
        "vacuumControl" => json!({"command":"cleanAll"}),
        "vacuumSetting" => json!({"suction":"turbo"}),
        "vacuumSkipArea" | "vacuumCleanAreas" => {
            let area = project_state(m, a, "data.vacuumAreas").unwrap()["areas"][0]["id"].clone();
            let select = json!({"areas":[area]});
            if name == "vacuumSkipArea" {
                command(m, a, "vacuumCleanAreas", select);
                json!({"area":area})
            } else {
                select
            }
        }
        "resetConsumable" => json!({"consumableId":"hepaFilter"}),
        "setControlLock" => json!({"mode":"locked"}),
        "identify"
        | "enterStandby"
        | "wake"
        | "testCarbonMonoxideDetector"
        | "testSmokeDetector" => json!({}),
        "controlMediaChannel" => json!({"command":"selectByNumber","number":"7.10"}),
        "launchMediaApplication" | "hideMediaApplication" | "stopMediaApplication" => {
            json!({"applicationId":"app.video"})
        }
        "cancelMessage" => {
            let message = command(m, a, "displayMessage", json!({"text":"test"}));
            json!({"messageId":message.response["messageId"]})
        }
        "displayMessage" => json!({"text":"test"}),
        "navigateMediaTarget" => json!({"target":"Settings"}),
        "pressMediaKey" => json!({"key":"home"}),
        "seekMediaPlayback" => {
            command(
                m,
                a,
                "playMedia",
                json!({"providerMediaContentId":"playlist:dinner"}),
            );
            json!({"position":sec(45)})
        }
        "selectAudioOutput" => json!({"output":"HDMI ARC"}),
        "selectMediaInput" => json!({"input":"HDMI 2"}),
        "playMedia" => json!({"providerMediaContentId":"playlist:dinner"}),
        "controlMediaPlayback" => json!({"command":"play"}),
        "laundrySetting" => json!({"program":"Cottons"}),
        "humidistatSetting" => json!({"targetHumidity":55}),
        "chimeControl" => json!({"command":"play"}),
        "chimeSetting" => json!({"enabledState":"disabled"}),
        "alarmControl" | "electricalProtectionControl" => json!({"command":"reset","scope":"all"}),
        "alarmSetting" => json!({"alarm":"doorFault","enabledState":"disabled"}),
        "temperatureAlarmSetting" => {
            json!({"majorOverTemperatureThreshold":{"_type":"Temperature","value":36,"unit":"C"}})
        }
        "electricalProtectionSetting" => json!({"overVoltageThreshold":245}),
        "sirenControl" => json!({"command":"light"}),
        "sirenSetting" => json!({"alarmOutput":"disabled"}),
        "securitySystemControl" => json!({"command":"armAway"}),
        "lightStartupSetting" | "powerStartupSetting" => json!({"onOffBehavior":"off"}),
        "selectLightPreset" => json!({"preset":"reading"}),
        "setLightEffect" => json!({"effect":"pulse"}),
        "lightSetting" => json!({"turnOnBrightness":17}),
        "setLightBrightness" => json!({"brightness":75}),
        "setLightColorTemperature" => json!({"colorTemperature":5000}),
        "setLightColor" => json!({"hue":145,"saturation":50}),
        "coverControl" => json!({"command":"stop"}),
        "learnIrRfBlasterCommand" => json!({"action":"start","command":"Mute","group":"TV"}),
        "sendIrRfBlasterCommand" | "removeIrRfBlasterCommand" => json!({"command":"Power"}),
        "doorLock" => json!({"command":"unlock"}),
        "doorLockSetting" => json!({"privacyButton":"enabled"}),
        "rainDetectionSetting"
        | "freezeDetectionSetting"
        | "contactSensorSetting"
        | "waterDetectionSetting"
        | "motionDetectionSetting"
        | "presenceDetectionSetting" => json!({"sensitivity":3}),
        "setSmokeDetectorSensitivity" => json!({"sensitivity":"high"}),
        "setSmokeDetectorMute" | "setCarbonMonoxideDetectorMute" => json!({"muteState":"muted"}),
        "thermostatSetting" => json!({"displayTemperatureUnit":"fahrenheit"}),
        "setThermostatMode" => json!({"hvacMode":"auto"}),
        "setThermostatTemperature" => {
            json!({"heatingSetpoint":{"_type":"Temperature","unit":"C","value":20}})
        }
        "setFan" => json!({"speed":50}),
        "setAudioVolume" => json!({"volume":22}),
        "setAudioMute" => json!({"command":"mute"}),
        "broadcastAudio" => json!({"audio":{"uri":"meowlink://artifact/a"},"volume":60}),
        _ => panic!("Add a successful Playground command case for {m}/{name}"),
    }
}

fn exercise(m: &str, cap: &str) -> anyhow::Result<()> {
    let mut a = default_attributes(m)?;
    if m == CAMERA_MEDIA_V1 && is_runtime_media_capability(cap) {
        // These operations are supplied only by a real media runtime.
        anyhow::ensure!(
            matches!(
                cap,
                "data.videoSources"
                    | "data.rtspSource"
                    | "data.webrtcAttributes"
                    | "state.audioRecording"
                    | "command.prepareWebrtcSession"
                    | "command.openWebrtcSession"
                    | "command.addWebrtcCandidates"
                    | "command.getWebrtcCandidates"
                    | "command.closeWebrtcSession"
                    | "command.captureSnapshots"
                    | "command.startAudioRecording"
                    | "command.stopAudioRecording"
            ),
            "Missing media runtime case"
        );
        return Ok(());
    }
    if let Some(name) = cap.strip_prefix("command.") {
        let payload = sample(m, &mut a, name);
        let result = handle_command(m, &mut a, cap, payload.as_object().unwrap())?;
        for e in result.events {
            anyhow::ensure!(
                exposes_capability(m, &e.capability),
                "undeclared report {}",
                e.capability
            );
        }
    } else if cap.starts_with("event.") {
        let payload = match cap {
            "event.videoZoneDetection" => json!({"zone":"zone-1","eventType":"triggered"}),
            "event.audioDetection" => {
                json!({"occurred":true,"detectionType":"glassBreak","confidence":0.8})
            }
            "event.chime" => json!({"occurred":true}),
            "event.doorLockAlarm" => json!({"alarm":"doorAjar"}),
            "event.doorLockOperation" => {
                json!({"operation":"unlock","result":"succeeded","source":"remote"})
            }
            "event.buttonPress" => json!({"occurred":true,"pressedType":"single"}),
            _ => anyhow::bail!("Add a valid event report"),
        };
        apply_observed_payload(m, &mut a, cap, payload.as_object().unwrap())?;
    } else {
        anyhow::ensure!(
            cap.starts_with("state.") || cap.starts_with("data."),
            "Unknown method"
        );
        let request = match cap {
            "state.videoZoneSetting" | "data.videoZoneAttributes" => json!({"zone":"zone-1"}),
            "data.videoZoneCreationAttributes" => json!({"purpose":"privacy"}),
            "data.alarmControlAttributes" | "data.electricalProtectionControlAttributes" => {
                json!({"command":"reset"})
            }
            "data.securitySystemCommandAttributes" => json!({"command":"disarm"}),
            "data.powerAdjustmentCheck" => {
                json!({"power":1000,"duration":{"_type":"Duration","unit":"sec","value":30}})
            }
            _ => json!({}),
        };
        let _ = project_state_request(m, &a, cap, request.as_object().unwrap())?;
    }
    Ok(())
}

#[test]
fn every_advertised_model_operation_is_exercised() {
    let mut failures = Vec::new();
    let mut catalog = BTreeMap::<String, BTreeSet<&str>>::new();
    for m in known_model_ids().iter().copied() {
        for cap in capabilities(m).unwrap() {
            if let Err(e) = exercise(m, &cap) {
                failures.push(format!("{m} {cap} {e}"));
            }
            assert!(catalog.entry(cap).or_default().insert(m));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Keep this independently testable when Integration is not checked out.
    let actual = catalog
        .iter()
        .map(|(id, models)| {
            format!(
                "{} {}",
                id,
                models.iter().copied().collect::<Vec<_>>().join(" ")
            )
        })
        .collect::<BTreeSet<_>>();
    let expected = include_str!("registry.txt")
        .lines()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    let changes = expected.symmetric_difference(&actual).collect::<Vec<_>>();
    assert!(
        changes.is_empty(),
        "Model coverage changed. Review these rows against basic.device: {changes:#?}"
    );
}

#[test]
fn speaker_settings_are_atomic_and_independent_of_microphone() {
    for model in [CAMERA_V1, CAMERA_MEDIA_V1] {
        let mut attrs = default_attributes(model).unwrap();
        let mic = project_state(model, &attrs, "state.microphoneSetting").unwrap();
        let meta = project_state(model, &attrs, "data.speakerAttributes").unwrap();
        assert_eq!(meta["supportedStates"], json!(["muteState", "volume"]));
        assert_eq!(meta["supportedSettings"], meta["supportedStates"]);
        assert_eq!(meta["selectableMuteStates"], json!(["mute", "unmute"]));
        assert_eq!(meta["reportableMuteStates"], meta["selectableMuteStates"]);
        let setting = "state.speakerSetting";
        apply_observed_payload(
            model,
            &mut attrs,
            setting,
            json!({"volume":33.5}).as_object().unwrap(),
        )
        .unwrap();
        let result = command(
            model,
            &mut attrs,
            "speakerSetting",
            json!({"muteState":"mute"}),
        );
        assert_eq!(result.events.len(), 1);
        assert_eq!(result.events[0].capability, setting);
        assert_eq!(
            result.events[0].payload,
            json!({"muteState":"mute","volume":33.5})
        );
        command(model, &mut attrs, "speakerSetting", json!({"volume":0}));
        assert_eq!(
            project_state(model, &attrs, setting).unwrap()["muteState"],
            "mute"
        );
        assert_eq!(
            project_state(model, &attrs, "state.microphoneSetting").unwrap(),
            mic
        );
        let before = attrs.clone();
        for patch in [
            json!({}),
            json!({"muteState":"unmute","volume":101}),
            json!({"muteState":"on"}),
            json!({"volume":null}),
            json!({"volume":-1}),
        ] {
            assert!(handle_command(
                model,
                &mut attrs,
                "command.speakerSetting",
                patch.as_object().unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
        for patch in [
            json!({}),
            json!({"bogus":"on"}),
            json!({"muteState":"unmute","volume":101}),
            json!({"muteState":"on"}),
            json!({"muteState":null,"volume":null}),
            json!({"volume":-1}),
        ] {
            assert!(
                apply_observed_payload(model, &mut attrs, setting, patch.as_object().unwrap())
                    .is_err()
            );
            assert_eq!(attrs, before);
        }
        for cap in ["command.setVideoViewport", "command.speakerSetting"] {
            assert!(project_state(model, &attrs, cap).is_err());
            assert!(apply_observed_payload(
                model,
                &mut attrs,
                cap,
                json!({"volume":10}).as_object().unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
        let mixed_null = json!({"muteState":null,"volume":42});
        let mixed_result =
            apply_observed_payload(model, &mut attrs, setting, mixed_null.as_object().unwrap());
        if model == CAMERA_V1 {
            mixed_result.unwrap();
            assert_eq!(
                json!(project_state(model, &attrs, setting).unwrap()),
                mixed_null
            );
        } else {
            assert!(mixed_result.is_err());
            assert_eq!(attrs, before);
        }
    }
    for invalid in [
        json!({"speaker":{}}),
        json!({"speaker":{"bogus":"on"}}),
        json!({"speaker":{"muteState":null}}),
        json!({"speaker":{"muteState":null,"volume":null}}),
        json!({"speaker":{"volume":101}}),
    ] {
        assert!(normalize_instance(DeviceInstance {
            id: "cam-invalid".into(),
            display_name: "Camera".into(),
            model_id: CAMERA_V1.into(),
            attributes: invalid.as_object().unwrap().clone(),
        })
        .is_err());
    }
    let mut partial = normalize_instance(DeviceInstance {
        id: "cam-partial".into(),
        display_name: "Camera".into(),
        model_id: CAMERA_V1.into(),
        attributes: json!({"speaker":{"muteState":"mute"}})
            .as_object()
            .unwrap()
            .clone(),
    })
    .unwrap();
    apply_observed_payload(
        CAMERA_V1,
        &mut partial.attributes,
        "state.speakerSetting",
        json!({"volume":42.5}).as_object().unwrap(),
    )
    .unwrap();
    assert_eq!(
        json!(project_state(CAMERA_V1, &partial.attributes, "state.speakerSetting").unwrap()),
        json!({"muteState":"mute","volume":42.5})
    );
}

#[test]
fn litter_box_observations_are_independent_and_read_only() {
    let model = PET_LITTER_BOX_V1;
    let state = "state.petLitterBox";
    let data = "data.petLitterBoxAttributes";
    let mut attrs = default_attributes(model).unwrap();
    assert_eq!(capabilities(model).unwrap(), [data, state]);
    let meta = project_state(model, &attrs, data).unwrap();
    assert_eq!(meta["supportedStates"].as_array().unwrap().len(), 5);
    for patch in [
        json!({"workState":"paused","petPresent":true}),
        json!({"wasteBinState":"full","wasteBinLevel":100,"litterLevel":0}),
    ] {
        apply_observed_payload(model, &mut attrs, state, patch.as_object().unwrap()).unwrap();
    }
    let snapshot = project_state(model, &attrs, state).unwrap();
    assert_eq!(snapshot["petPresent"], true);
    assert_eq!(snapshot["wasteBinState"], "full");
    for patch in [
        json!({}),
        json!({"petPresent":null}),
        json!({"petPresent":0}),
        json!({"workState":"running"}),
        json!({"wasteBinState":"low"}),
        json!({"litterLevel":-1}),
        json!({"wasteBinLevel":101}),
        json!({"command":"clean"}),
    ] {
        assert!(
            apply_observed_payload(model, &mut attrs, state, patch.as_object().unwrap()).is_err()
        );
        assert_eq!(project_state(model, &attrs, state).unwrap(), snapshot);
    }
    attrs.insert(
        "metadata".into(),
        json!({"supportedStates":["wasteBinState"]}),
    );
    assert!(project_state(model, &attrs, data).is_err());
    attrs.get_mut("metadata").unwrap()["reportableWasteBinStates"] = json!(["full"]);
    assert_eq!(project_state(model, &attrs, data).unwrap().len(), 2);
    assert_eq!(
        json!(project_state(model, &attrs, state).unwrap()),
        json!({"wasteBinState":"full"})
    );
    attrs.get_mut("metadata").unwrap()["reportableWasteBinStates"] = json!(["low"]);
    assert!(project_state(model, &attrs, data).is_err());
}
