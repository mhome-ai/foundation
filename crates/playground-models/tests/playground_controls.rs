use playground_models::*;
use serde_json::{json, Map, Value};

type Fields = Map<String, Value>;

fn fields(value: Value) -> Fields {
    value.as_object().unwrap().clone()
}
fn read(model: &str, a: &Fields, cap: &str) -> Value {
    json!(project_state(model, a, cap).unwrap())
}
fn write(model: &str, a: &mut Fields, cap: &str, r: Value) -> CommandOutcome {
    let out = handle_command(model, a, cap, &fields(r)).unwrap();
    for e in &out.events {
        if e.capability != "state.videoZoneSetting" {
            assert_eq!(e.payload, read(model, a, &e.capability), "{}", e.capability);
        }
    }
    out
}
fn reject(model: &str, a: &mut Fields, cap: &str, r: Value) {
    let original = a.clone();
    assert!(
        handle_command(model, a, cap, &fields(r.clone())).is_err(),
        "{cap} {r}"
    );
    assert_eq!(a, &original);
}

#[test]
fn startup_partial_writes_preserve_other_settings_and_normal_power_transitions() {
    let m = LIGHT_RGB_DIMMER_V1;
    let mut a = default_attributes(m).unwrap();
    let set = "command.lightStartupSetting";
    let attr = read(m, &a, "data.lightStartupAttributes");
    assert_eq!(attr["minColorTemperature"], 2200);
    assert_eq!(
        attr["selectableBrightnessModes"],
        json!(["restore", "minimum"])
    );
    write(
        m,
        &mut a,
        "command.lightSetting",
        json!({"turnOnBrightness":17}),
    );
    let first = write(
        m,
        &mut a,
        set,
        json!({"onOffBehavior":"on","brightness":50.5,"colorTemperature":2200}),
    );
    assert_eq!(first.events.len(), 1);
    assert_eq!(
        first.events[0].payload,
        json!({"onOffBehavior":"on","brightness":50.5,"colorTemperature":2200})
    );
    write(m, &mut a, set, json!({"brightnessMode":"minimum"}));
    write(m, &mut a, set, json!({"colorTemperatureMode":"restore"}));
    for bad in [
        json!({}),
        json!({"brightness":1,"brightnessMode":"minimum"}),
        json!({"brightness":0}),
        json!({"onOffBehavior":"followSwitch"}),
        json!({"brightness":90,"colorTemperature":6501}),
        json!({"colorTemperatureMode":"restore","colorTemperature":3400}),
    ] {
        reject(m, &mut a, set, bad);
    }
    assert_eq!(a["on"], false);
    assert_eq!(a["brightness"], 55);
    write(m, &mut a, "command.lightOnOff", json!({"command":"on"}));
    assert_eq!(a["brightness"], 17);
    assert_eq!(
        read(m, &a, "state.lightStartupSetting"),
        json!({"onOffBehavior":"on","brightnessMode":"minimum","colorTemperatureMode":"restore"})
    );
    let m = PLUG_ENERGY_V1;
    let mut a = default_attributes(m).unwrap();
    let set = "command.powerStartupSetting";
    for behavior in read(m, &a, "data.powerStartupAttributes")["selectableOnOffBehaviors"]
        .as_array()
        .unwrap()
    {
        let r = json!({"onOffBehavior":behavior});
        let out = write(m, &mut a, set, r.clone());
        assert_eq!(out.events[0].payload, r);
        assert_eq!(read(m, &a, "state.powerStartupSetting"), r);
        assert_eq!(a["on"], false);
    }
    reject(m, &mut a, set, json!({"brightness":50}));
    reject(m, &mut a, set, json!({}));
}

#[test]
fn effects_presets_and_static_lighting_never_claim_each_others_mode() {
    let m = LIGHT_RGB_DIMMER_V1;
    let mut a = default_attributes(m).unwrap();
    let preset = "command.selectLightPreset";
    let effect = "command.setLightEffect";
    assert_eq!(
        read(m, &a, "data.lightEffectAttributes")["supportedSettings"],
        json!(["effect"])
    );
    assert_eq!(
        read(m, &a, "data.lightPresetAttributes")["selectablePresets"],
        json!(["reading", "relax"])
    );
    write(m, &mut a, preset, json!({"preset":"reading"}));
    assert_eq!(a["brightness"], 85);
    let changed = write(m, &mut a, effect, json!({"effect":"pulse"}));
    assert!(changed
        .events
        .iter()
        .any(|e| e.capability == "state.lightPreset" && e.payload == json!({"preset":null})));
    for bad in [
        json!({"effect":"unknown"}),
        json!({"effect":"pulse","speed":20}),
        json!({"effect":"pulse","command":"stop"}),
        json!({"command":"play"}),
    ] {
        reject(m, &mut a, effect, bad);
    }
    reject(
        m,
        &mut a,
        preset,
        json!({"preset":"relax","transitionDuration":"1sec"}),
    );
    write(m, &mut a, preset, json!({"preset":"relax"}));
    assert_eq!(
        read(m, &a, "state.lightEffect"),
        json!({"state":"inactive","effect":null})
    );
    assert_eq!(a["colorTemperature"], 2700);
    write(
        m,
        &mut a,
        "command.setLightBrightness",
        json!({"brightness":77}),
    );
    assert_eq!(a["preset"], Value::Null);
    write(m, &mut a, effect, json!({"effect":"candle"}));
    write(m, &mut a, effect, json!({"command":"stop"}));
    assert_eq!(read(m, &a, "state.lightEffect")["state"], "inactive");
}

#[test]
fn detection_restarts_the_hold_timer_and_expires_exactly_once() {
    let m = MOTION_SENSOR_V1;
    let mut a = default_attributes(m).unwrap();
    let c = "command.motionDetectionSetting";
    for bad in [
        json!({}),
        json!({"holdDuration":0}),
        json!({"holdDuration":"2hr"}),
        json!({"holdDuration":"bad"}),
    ] {
        reject(m, &mut a, c, bad);
    }
    let duration = json!({"_type":"Duration","value":1500,"unit":"ms"});
    write(m, &mut a, c, json!({"holdDuration":duration}));
    assert_eq!(
        read(m, &a, "state.motionDetectionSetting")["holdDuration"]["value"],
        1.5
    );
    assert_eq!(
        read(m, &a, "data.motionDetectionAttributes")["minHoldDuration"]["value"],
        1.0
    );
    for _ in 0..2 {
        apply_observed_payload(
            m,
            &mut a,
            "state.motionDetection",
            &fields(json!({"state":"motion"})),
        )
        .unwrap();
        assert!(advance_simulated_time(m, &mut a, 1.)
            .unwrap()
            .events
            .is_empty());
    }
    assert!(advance_simulated_time(m, &mut a, -1.).is_err());
    let expired = advance_simulated_time(m, &mut a, 0.5).unwrap();
    assert_eq!(expired.events.len(), 1);
    assert_eq!(expired.events[0].payload, json!({"state":"noMotion"}));
    assert!(advance_simulated_time(m, &mut a, 10.)
        .unwrap()
        .events
        .is_empty());
}

#[test]
fn lock_settings_and_operation_attempts_do_not_invent_bolt_movement() {
    let m = LOCK_CONFIGURABLE_V1;
    let mut a = default_attributes(m).unwrap();
    let c = "command.doorLockSetting";
    let readonly = LOCK_DEADBOLT_V1;
    assert!(!exposes_capability(readonly, c));
    assert!(read(
        readonly,
        &default_attributes(readonly).unwrap(),
        "data.doorLockAttributes"
    )
    .get("selectableSoundVolumes")
    .is_none());
    write(m, &mut a, c, json!({"soundVolume":"silent"}));
    reject(
        m,
        &mut a,
        c,
        json!({"soundVolume":"high","autoRelock":"enabled"}),
    );
    assert_eq!(
        read(m, &a, "state.doorLockSetting")["soundVolume"],
        "silent"
    );
    let event = "event.doorLockOperation";
    let failed = json!({"operation":"unlock","result":"failed","source":"keypad","reason":"invalidCredential"});
    apply_observed_payload(m, &mut a, event, &fields(failed.clone())).unwrap();
    assert_eq!(read(m, &a, event), failed);
    assert_eq!(a["lockState"], "locked");
    let before = a.clone();
    assert!(apply_observed_payload(
        m,
        &mut a,
        event,
        &fields(json!({"operation":"unlock","result":"succeeded","reason":"jammed"}))
    )
    .is_err());
    assert_eq!(a, before);
    for _ in 0..2 {
        let out = write(m, &mut a, "command.doorLock", json!({"command":"unlock"}));
        assert_eq!(
            out.events.iter().filter(|e| e.capability == event).count(),
            1
        );
        assert_eq!(
            read(m, &a, event),
            json!({"operation":"unlock","result":"succeeded","source":"remote"})
        );
    }
}

#[test]
fn valve_targets_use_saved_opening_without_changing_measured_position() {
    let m = VALVE_V1;
    let mut a = default_attributes(m).unwrap();
    let c = "command.valveSetting";
    for bad in [
        json!({"defaultOpening":50.1}),
        json!({"defaultOpening":51}),
        json!({"autoClose":"enabled"}),
        json!({}),
    ] {
        reject(m, &mut a, c, bad);
    }
    write(m, &mut a, c, json!({"defaultOpening":50.0}));
    assert_eq!(
        read(m, &a, "state.valveSetting"),
        json!({"defaultOpening":50})
    );
    assert_eq!(a["state"], "closed");
    write(m, &mut a, "command.setValve", json!({"command":"open"}));
    assert_eq!(a["targetPosition"], 50);
    assert_eq!(a["position"], 0);
    write(m, &mut a, "command.setValve", json!({"position":19.5}));
    assert_eq!(a["targetPosition"], 19.5);
    assert_eq!(a["defaultOpening"], 50);
}

#[test]
fn streams_replace_track_metadata_and_validate_before_mutation() {
    let m = SPEAKER_MEDIA_BROADCAST_V1;
    let mut a = default_attributes(m).unwrap();
    let c = "command.playMedia";
    let url = "https://example.test/stream";
    let events = write(
        m,
        &mut a,
        c,
        json!({"url":url,"mediaKind":"audio","artist":"A","title":"Track","duration":"2min"}),
    )
    .events;
    assert!(events.iter().any(|e| e.capability == "state.mediaTrack"));
    assert_eq!(
        read(m, &a, "state.mediaPlayback")["totalTime"],
        json!({"_type":"Duration","value":120.0,"unit":"sec"})
    );
    for bad in [
        json!({"url":"file:///tmp/test","mediaKind":"audio"}),
        json!({"url":"https://user@example.test/track","mediaKind":"audio"}),
        json!({"url":"https://host.test/artifact/v1/proxy/session","mediaKind":"audio"}),
        json!({"url":"http://127.0.0.1/track","mediaKind":"audio"}),
        json!({"url":url}),
        json!({"url":url,"mediaKind":"unknown"}),
        json!({"url":url,"mediaKind":"audio","providerMediaContentId":"playlist:dinner"}),
        json!({"url":url,"mediaKind":"audio","mediaContent":{"uri":"meowlink://artifact/a"}}),
        json!({"url":url,"mediaKind":"audio","duration":-1}),
    ] {
        reject(m, &mut a, c, bad);
    }
    write(
        m,
        &mut a,
        c,
        json!({"url":url,"mediaKind":"video","isLive":true}),
    );
    assert_eq!(a["track"], json!({"mediaSource":"stream"}));
    assert_eq!(a["totalTime"], 0.0);
}

#[test]
fn learning_commits_only_a_matching_capture_and_catalog_reads_follow_deletion() {
    let m = BLASTER_V1;
    let mut a = default_attributes(m).unwrap();
    let learn = "command.learnIrRfBlasterCommand";
    let send = "command.sendIrRfBlasterCommand";
    let remove = "command.removeIrRfBlasterCommand";
    let status = "state.irRfBlasterLearning";
    let list = "data.irRfBlasterCommands";
    let original = read(m, &a, list);
    let meta = read(m, &a, "data.irRfBlasterAttributes");
    assert_eq!(meta["supportedSignals"], json!(["infrared"]));
    assert_eq!(meta, json!(project_discovery(m, &a, learn, "$f2").unwrap()));
    let start = json!({"action":"start","command":"Mute","group":"TV"});
    for invalid in [
        json!({"action":"start","command":"Power"}),
        json!({"action":"start","signal":"radio","command":"Mute"}),
        json!({"action":"start"}),
        json!({"action":"cancel"}),
    ] {
        reject(m, &mut a, learn, invalid);
    }
    write(m, &mut a, learn, start.clone());
    reject(m, &mut a, learn, start.clone());
    assert_eq!(read(m, &a, list), original);
    let before = a.clone();
    assert!(apply_observed_payload(
        m,
        &mut a,
        status,
        &fields(json!({"status":"captured","targetCommand":"Other"}))
    )
    .is_err());
    assert_eq!(a, before);
    write(m, &mut a, learn, json!({"action":"cancel"}));
    assert!(
        apply_observed_payload(m, &mut a, status, &fields(json!({"status":"captured"}))).is_err()
    );
    write(m, &mut a, learn, start.clone());
    apply_observed_payload(m, &mut a, status, &fields(json!({"status":"failed"}))).unwrap();
    assert_eq!(read(m, &a, list), original);
    write(m, &mut a, learn, start);
    apply_observed_payload(m, &mut a, status, &fields(json!({"status":"captured"}))).unwrap();
    assert_eq!(
        read(m, &a, list)["commands"][1],
        json!({"name":"Mute","group":"TV"})
    );
    for repeat in [0., 1.5, 6.] {
        reject(m, &mut a, send, json!({"command":"Mute","repeat":repeat}));
    }
    write(m, &mut a, send, json!({"command":"Mute","repeat":5.0}));
    assert_eq!(a["lastEmission"], json!({"command":"Mute","repeat":5}));
    write(m, &mut a, remove, json!({"command":"Mute"}));
    assert_eq!(read(m, &a, list), original);
    assert_eq!(read(m, &a, status)["status"], "idle");
    reject(m, &mut a, send, json!({"command":"Mute"}));
}

#[test]
fn motion_and_privacy_have_distinct_settings_and_never_share_reused_names() {
    let m = CAMERA_V1;
    let mut a = default_attributes(m).unwrap();
    let attrs = "data.videoZoneAttributes";
    let create = "command.createVideoZone";
    let set = "command.setVideoZoneDetection";
    let state = "state.videoZoneSetting";
    let event = "event.videoZoneDetection";
    let query = |a: &Fields, c: &str, id: &Value| {
        json!(project_state_request(m, a, c, &fields(json!({"zone":id}))).unwrap())
    };
    let limits = project_state_request(
        m,
        &a,
        "data.videoZoneCreationAttributes",
        &fields(json!({"purpose":"motion"})),
    )
    .unwrap();
    assert_eq!(limits["geometry"], "polygon");
    let points = json!([{"x":0,"y":0},{"x":100,"y":0},{"x":50,"y":100}]);
    let mask = json!({"zoneName":"Street","purpose":"privacy","vertices":points});
    let id = write(m, &mut a, create, mask.clone()).response["zone"]["id"].clone();
    reject(m, &mut a, create, mask.clone());
    assert_eq!(query(&a, attrs, &id)["eventTypes"], json!([]));
    assert_eq!(query(&a, state, &id), json!({"vertices":points}));
    reject(m, &mut a, set, json!({"zone":id,"enabledState":"enabled"}));
    assert!(apply_observed_payload(
        m,
        &mut a,
        event,
        &fields(json!({"zone":id,"eventType":"triggered"}))
    )
    .is_err());
    let motion = read(m, &a, "data.videoZones")["zones"][0]["id"].clone();
    let before = query(&a, state, &motion);
    for vertices in [
        json!([]),
        json!([{"x":0,"y":0},{"x":1,"y":2},{"x":100.1,"y":15}]),
        json!([{"x":0,"y":0},{"x":1,"y":1},{"x":2,"y":2}]),
        json!([{"x":0,"y":0},{"x":40,"y":40},{"x":30,"y":0},{"x":0,"y":40}]),
    ] {
        reject(
            m,
            &mut a,
            "command.updateVideoZone",
            json!({"zone":motion,"vertices":vertices}),
        );
    }
    reject(m, &mut a, set, json!({"zone":motion,"vertices":points}));
    assert_eq!(query(&a, state, &motion), before);
    write(
        m,
        &mut a,
        "command.updateVideoZone",
        json!({"zone":motion,"vertices":points}),
    );
    reject(
        m,
        &mut a,
        set,
        json!({"zone":motion,"enabledState":"disabled","sensitivity":"low"}),
    );
    reject(m, &mut a, set, json!({"zone":motion,"sensitivity":"bad"}));
    write(
        m,
        &mut a,
        set,
        json!({"zone":motion,"enabledState":"disabled"}),
    );
    let triggered = fields(json!({"zone":motion,"eventType":"triggered"}));
    assert!(apply_observed_payload(m, &mut a, event, &triggered).is_err());
    let out = write(
        m,
        &mut a,
        set,
        json!({"zone":motion,"enabledState":"enabled","sensitivity":"high"}),
    );
    assert_eq!(out.events[0].payload, query(&a, state, &motion));
    assert_eq!(out.events[0].payload["vertices"], points);
    assert!(apply_observed_payload(
        m,
        &mut a,
        event,
        &fields(json!({"zone":motion,"eventType":"triggered","endReason":"timeout"}))
    )
    .is_err());
    apply_observed_payload(m, &mut a, event, &triggered).unwrap();
    write(m, &mut a, "command.removeVideoZone", json!({"zone":id}));
    let replacement = write(m, &mut a, create, mask).response["zone"]["id"].clone();
    assert_ne!(replacement, id);
    for r in [json!({}), json!({"zone":id}), json!({"zone":"Street"})] {
        assert!(project_state_request(m, &a, state, &fields(r)).is_err());
    }
}

#[test]
fn stream_reports_can_change_shape_without_accepting_invalid_metadata() {
    let m = SPEAKER_MEDIA_BROADCAST_V1;
    let mut a = default_attributes(m).unwrap();
    write(
        m,
        &mut a,
        "command.playMedia",
        json!({"url":"https://example.test/live","mediaKind":"audio","isLive":true}),
    );
    let cap = "state.mediaTrack";
    for report in [
        json!({"mediaSource":"stream","title":"Morning"}),
        json!({"artist":"DJ","albumArt":{"uri":"meowlink://artifact/cover"}}),
        json!({"title":"Evening","artist":null}),
    ] {
        apply_observed_payload(m, &mut a, cap, &fields(report.clone())).unwrap();
        assert_eq!(read(m, &a, cap), report);
    }
    let before = a.clone();
    for bad in [
        json!({}),
        json!({"title":9}),
        json!({"albumArt":{}}),
        json!({"title":"A","extra":"B"}),
    ] {
        assert!(apply_observed_payload(m, &mut a, cap, &fields(bad)).is_err());
        assert_eq!(a, before);
    }
}

#[test]
fn light_feedback_invalidates_a_changed_preset_but_keeps_matching_reports() {
    let m = LIGHT_RGB_DIMMER_V1;
    let mut a = default_attributes(m).unwrap();
    write(
        m,
        &mut a,
        "command.selectLightPreset",
        json!({"preset":"reading"}),
    );
    for (cap, report) in [
        ("state.lightBrightness", json!({"brightness":85.0})),
        (
            "state.lightColorTemperature",
            json!({"colorTemperature":4000.0}),
        ),
        ("state.lightOnOff", json!({"state":"on"})),
    ] {
        apply_observed_payload(m, &mut a, cap, &fields(report)).unwrap();
        assert_eq!(read(m, &a, "state.lightPreset")["preset"], "reading");
    }
    let mut invalid = a.clone();
    assert!(apply_observed_payload(
        m,
        &mut invalid,
        "state.lightBrightness",
        &fields(json!({"brightness":110}))
    )
    .is_err());
    assert_eq!(invalid, a);
    for (cap, report) in [
        ("state.lightBrightness", json!({"brightness":17})),
        (
            "state.lightColorTemperature",
            json!({"colorTemperature":3200}),
        ),
        ("state.lightColor", json!({"hue":60,"saturation":20})),
        ("state.lightOnOff", json!({"state":"off"})),
    ] {
        let mut changed = a.clone();
        apply_observed_payload(m, &mut changed, cap, &fields(report)).unwrap();
        assert_eq!(
            read(m, &changed, "state.lightPreset")["preset"],
            Value::Null,
            "{cap}"
        );
    }
    write(
        m,
        &mut a,
        "command.setLightEffect",
        json!({"effect":"pulse"}),
    );
    apply_observed_payload(
        m,
        &mut a,
        "state.lightBrightness",
        &fields(json!({"brightness":17})),
    )
    .unwrap();
    assert_eq!(read(m, &a, "state.lightEffect")["state"], "active");
    apply_observed_payload(
        m,
        &mut a,
        "state.lightOnOff",
        &fields(json!({"state":"off"})),
    )
    .unwrap();
    assert_eq!(read(m, &a, "state.lightEffect")["state"], "inactive");
}

#[test]
fn fractional_ticks_expire_motion_once_at_the_deadline() {
    let m = MOTION_SENSOR_V1;
    let mut a = default_attributes(m).unwrap();
    write(
        m,
        &mut a,
        "command.motionDetectionSetting",
        json!({"holdDuration":"1sec"}),
    );
    apply_observed_payload(
        m,
        &mut a,
        "state.motionDetection",
        &fields(json!({"state":"motion"})),
    )
    .unwrap();
    check_fractional_ticks(m, a, "state.motionDetection", 10);
}

#[test]
fn fractional_ticks_expire_power_adjustment_once_at_the_deadline() {
    let m = ENERGY_MANAGER_V1;
    let mut a = default_attributes(m).unwrap();
    write(
        m,
        &mut a,
        "command.requestPowerAdjustment",
        json!({"power":1000,"duration":{"_type":"Duration","value":10,"unit":"sec"}}),
    );
    check_fractional_ticks(m, a, "state.powerAdjustment", 100);
}

fn check_fractional_ticks(m: &str, mut a: Fields, cap: &str, ticks: usize) {
    for invalid in [-0.1, f64::NAN, f64::INFINITY, f64::MAX] {
        let before = a.clone();
        assert!(advance_simulated_time(m, &mut a, invalid).is_err());
        assert_eq!(a, before);
    }
    let mut just_before = a.clone();
    advance_simulated_time(m, &mut just_before, ticks as f64 / 10. - 0.000_001).unwrap();
    let mut once = a.clone();
    let expected = advance_simulated_time(m, &mut once, ticks as f64 / 10.).unwrap();
    assert_eq!(expected.events.len(), 1);
    let final_state = read(m, &once, cap);
    if m == MOTION_SENSOR_V1 {
        assert_eq!(final_state["state"], "noMotion");
    } else {
        assert_eq!(final_state["activity"], "idle");
        assert_eq!(final_state["remainingDuration"]["value"], 0.0);
    }
    assert_ne!(read(m, &just_before, cap), final_state);
    advance_simulated_time(m, &mut just_before, 0.000_001).unwrap();
    assert_eq!(read(m, &just_before, cap), final_state);
    for _ in 1..ticks {
        advance_simulated_time(m, &mut a, 0.1).unwrap();
        assert_ne!(read(m, &a, cap), final_state);
    }
    let actual = advance_simulated_time(m, &mut a, 0.1).unwrap();
    assert_eq!(actual.events.len(), 1, "{m}");
    assert_eq!(actual.events[0].capability, cap);
    assert_eq!(actual.events[0].payload, expected.events[0].payload);
    assert_eq!(read(m, &a, cap), final_state);
    assert!(advance_simulated_time(m, &mut a, 0.1)
        .unwrap()
        .events
        .is_empty());
}

#[test]
fn selected_area_jobs_publish_ordered_progress_and_skip_once() {
    let m = VACUUM_V1;
    let mut attrs = default_attributes(m).unwrap();
    let areas = read(m, &attrs, "data.vacuumAreas");
    let (first, second) = (&areas["areas"][1], &areas["areas"][0]);
    let progress = "state.vacuumAreaProgress";
    let clean = write(
        m,
        &mut attrs,
        "command.vacuumCleanAreas",
        json!({"areas":[first["id"],second["id"]]}),
    );
    assert!(clean
        .events
        .iter()
        .any(|e| e.capability == progress && e.payload["cleaningAreas"] == json!([first])));
    let skip = write(
        m,
        &mut attrs,
        "command.vacuumSkipArea",
        json!({"area":first["id"]}),
    );
    let events = skip
        .events
        .iter()
        .filter(|e| e.capability == progress)
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].payload,
        json!({"cleaningAreas":[second],"pendingAreas":[],"skippedAreas":[first]})
    );
    assert!(handle_command(
        m,
        &mut attrs,
        "command.vacuumSkipArea",
        &fields(json!({"area":first["id"]}))
    )
    .is_err());
    write(
        m,
        &mut attrs,
        "command.vacuumSkipArea",
        json!({"area":second["id"]}),
    );
    assert_eq!(read(m, &attrs, "state.vacuum")["state"], "idle");
}

#[test]
fn distinct_sensors_offer_only_their_own_controls_and_reject_invalid_patches_atomically() {
    for (m, name) in [
        (MOTION_SENSOR_V1, "motionDetection"),
        (PRESENCE_SENSOR_V1, "presenceDetection"),
        (CONTACT_SENSOR_V1, "contactSensor"),
        (LEAK_SENSOR_V1, "waterDetection"),
    ] {
        let mut a = default_attributes(m).unwrap();
        let set = format!("command.{name}Setting");
        let state = format!("state.{name}Setting");
        let facts = read(m, &a, &format!("data.{name}Attributes"));
        assert_eq!(facts["selectableSensitivities"], json!([1, 2, 3]));
        assert_eq!(facts["maxHoldDuration"].is_object(), m == MOTION_SENSOR_V1);
        assert_eq!(read(m, &a, &state)["sensitivity"], 2);
        for bad in [
            json!({}),
            json!({"sensitivity":0}),
            json!({"sensitivity":3.1}),
            json!({"sensitivity":2.5,"holdDuration":"4sec"}),
            json!({"sensitivity":1,"holdDuration":"0sec"}),
        ] {
            reject(m, &mut a, &set, bad);
        }
        write(m, &mut a, &set, json!({"sensitivity":3.0}));
        assert_eq!(read(m, &a, &state)["sensitivity"], 3);
        if m == MOTION_SENSOR_V1 {
            assert_eq!(a["holdSeconds"], 30.0);
            write(m, &mut a, &set, json!({"holdDuration":"5sec"}));
            assert_eq!(read(m, &a, &state)["sensitivity"], 3);
        } else {
            reject(m, &mut a, &set, json!({"holdDuration":"5sec"}));
        }
    }
}

#[test]
fn saved_warning_output_is_independent_of_one_shot_activation() {
    let m = SIREN_V1;
    let mut a = default_attributes(m).unwrap();
    write(
        m,
        &mut a,
        "command.sirenControl",
        json!({"command":"light"}),
    );
    write(
        m,
        &mut a,
        "command.sirenSetting",
        json!({"alarmOutput":"disabled"}),
    );
    assert_eq!(read(m, &a, "state.siren")["mode"], "light");
    write(m, &mut a, "command.sirenControl", json!({"command":"off"}));
    assert_eq!(read(m, &a, "state.sirenSetting")["alarmOutput"], "disabled");
    for bad in [
        json!({}),
        json!({"alarmOutput":"on"}),
        json!({"alarmOutput":null}),
        json!({"alarmOutput":"sound","volume":1}),
    ] {
        reject(m, &mut a, "command.sirenSetting", bad);
    }
}

#[test]
fn timeline_uses_typed_offsets_and_rejects_invalid_skips_atomically() {
    let m = TV_V1;
    let mut a = default_attributes(m).unwrap();
    a.insert("totalTime".into(), json!(120));
    write(
        m,
        &mut a,
        "command.seekMediaPlayback",
        json!({"position":{"_type":"Duration","unit":"min","value":1}}),
    );
    write(
        m,
        &mut a,
        "command.controlMediaPlayback",
        json!({"command":"skipBackward","skipDuration":{"_type":"Duration","unit":"ms","value":500}}),
    );
    assert_eq!(
        read(m, &a, "state.mediaPlayback")["elapsedTime"]["value"],
        59.5
    );
    reject(
        m,
        &mut a,
        "command.seekMediaPlayback",
        json!({"position":1}),
    );
    reject(
        m,
        &mut a,
        "command.seekMediaPlayback",
        json!({"position":{"_type":"Duration","value":2,"unit":"min"}}),
    );
    reject(
        m,
        &mut a,
        "command.controlMediaPlayback",
        json!({"command":"skipForward"}),
    );
    write(
        m,
        &mut a,
        "command.controlMediaPlayback",
        json!({"command":"rewind"}),
    );
    assert_eq!(read(m, &a, "state.mediaPlayback")["playbackSpeed"], -2);
}
#[test]
fn camera_settings_and_mutable_presets_use_identity() {
    let m = CAMERA_V1;
    let mut a = default_attributes(m).unwrap();
    write(
        m,
        &mut a,
        "command.imageSetting",
        json!({"hdrMode":"on","rotation":90.0}),
    );
    reject(m, &mut a, "command.imageSetting", json!({"rotation":91}));
    write(
        m,
        &mut a,
        "command.statusLightSetting",
        json!({"brightnessLevel":"high"}),
    );
    write(
        m,
        &mut a,
        "command.localRecordingSetting",
        json!({"videoRecordingMode":"on"}),
    );
    assert_eq!(
        read(m, &a, "state.localRecordingSetting")["snapshotRecordingMode"],
        "off"
    );
    write(m, &mut a, "command.createPtzPreset", json!({"name":"Door"}));
    let selected = read(m, &a, "data.ptzAttributes")["presets"][2].clone();
    assert_eq!(selected["name"], "Door");
    assert_ne!(selected["id"], "door");
    let target = json!({"preset":selected["id"]});
    write(m, &mut a, "command.ptzControl", json!({"preset":"door"}));
    write(m, &mut a, "command.replacePtzPreset", target.clone());
    write(m, &mut a, "command.ptzControl", json!({"preset":"home"}));
    write(m, &mut a, "command.ptzControl", target.clone());
    assert_eq!(a["ptz"]["pan"], 45);
    write(m, &mut a, "command.removePtzPreset", target.clone());
    reject(m, &mut a, "command.ptzControl", target.clone());
    write(m, &mut a, "command.createPtzPreset", json!({"name":"Door"}));
    reject(m, &mut a, "command.replacePtzPreset", target.clone());
    reject(m, &mut a, "command.removePtzPreset", target);
}

fn observe_state(m: &str, a: &mut Fields, cap: &str, input: Value) {
    apply_observed_payload(m, a, cap, &fields(input)).unwrap();
}

#[test]
fn observed_stop_expires_cover_motion_but_keeps_faults_and_explicit_values() {
    for m in [COVER_SHADE_V1, COVER_GARAGE_DOOR_V1] {
        let mut a = default_attributes(m).unwrap();
        let cap = "state.cover";
        observe_state(
            m,
            &mut a,
            cap,
            json!({"motionState":"opening","targetOpening":100,
            "remainingTime":{"_type":"Duration","unit":"sec","value":14},"errors":["obstructed"]}),
        );
        observe_state(m, &mut a, cap, json!({"opening":37}));
        assert_eq!(read(m, &a, cap)["targetOpening"], 100);
        let mut commanded = a.clone();
        write(
            m,
            &mut commanded,
            "command.coverControl",
            json!({"command":"stop"}),
        );
        observe_state(m, &mut a, cap, json!({"motionState":"stopped"}));
        let report = read(m, &a, cap);
        assert_eq!(report, read(m, &commanded, cap));
        assert_eq!(report["errors"], json!(["obstructed"]));
        observe_state(m, &mut a, cap, json!({"motionState":"closing"}));
        observe_state(
            m,
            &mut a,
            cap,
            json!({"motionState":"stopped","targetOpening":20,"remainingTime":null}),
        );
        let report = read(m, &a, cap);
        assert_eq!(report["targetOpening"], 20);
        assert!(report["remainingTime"].is_null());
        observe_state(m, &mut a, cap, json!({"motionState":"stopped"}));
        assert_eq!(read(m, &a, cap), report);
    }
}

#[test]
fn observed_cleaning_resumes_a_pause_but_starts_a_fresh_queue_after_idle() {
    let m = VACUUM_V1;
    let mut a = default_attributes(m).unwrap();
    let areas = read(m, &a, "data.vacuumAreas")["areas"].clone();
    let cap = "state.vacuumAreaProgress";
    write(
        m,
        &mut a,
        "command.vacuumCleanAreas",
        json!({"areas":[areas[1]["id"],areas[0]["id"]]}),
    );
    write(
        m,
        &mut a,
        "command.vacuumSkipArea",
        json!({"area":areas[0]["id"]}),
    );
    let progress = read(m, &a, cap);
    for state in ["paused", "cleaning", "cleaning"] {
        observe_state(m, &mut a, "state.vacuum", json!({"state":state}));
    }
    assert_eq!(read(m, &a, cap), progress);
    for state in ["idle", "cleaning"] {
        observe_state(m, &mut a, "state.vacuum", json!({"state":state}));
    }
    assert_eq!(
        read(m, &a, cap),
        json!({"cleaningAreas":[areas[0]],"pendingAreas":[areas[1]],"skippedAreas":[]})
    );
}

#[test]
fn observed_tv_stop_discards_trick_play_speed_without_interrupting_pauses() {
    let m = TV_V1;
    let cap = "state.mediaPlayback";
    let mut a = default_attributes(m).unwrap();
    a.insert("totalTime".into(), json!(120));
    write(
        m,
        &mut a,
        "command.controlMediaPlayback",
        json!({"command":"rewind"}),
    );
    for state in ["paused", "playing"] {
        observe_state(m, &mut a, cap, json!({"state":state}));
    }
    assert_eq!(read(m, &a, cap)["playbackSpeed"], -2);
    observe_state(m, &mut a, cap, json!({"state":"stopped"}));
    observe_state(
        m,
        &mut a,
        cap,
        json!({"state":"playing","totalTime":{"_type":"Duration","unit":"sec","value":600}}),
    );
    assert_eq!(read(m, &a, cap)["playbackSpeed"], 1);
    let before = a.clone();
    assert!(apply_observed_payload(
        m,
        &mut a,
        cap,
        &fields(json!({"state":"stopped","playbackSpeed":-2}))
    )
    .is_err());
    assert_eq!(a, before);
}

#[test]
fn observed_appliance_cycles_do_not_inherit_previous_readings() {
    for (m, cap, first, second, phase) in [
        (WASHER_V1, "state.laundry", "Cottons", "Quick", "washing"),
        (
            WASHER_DRYER_V1,
            "state.laundry",
            "Cottons",
            "Quick",
            "rinsing",
        ),
        (DRYER_V1, "state.laundry", "Cottons", "Quick", "drying"),
        (
            DISHWASHER_V1,
            "state.dishwasher",
            "eco",
            "maintenance",
            "washing",
        ),
    ] {
        let mut a = default_attributes(m).unwrap();
        observe_state(
            m,
            &mut a,
            cap,
            json!({"state":"running","activeProgram":first,"phase":phase,"progress":87,
            "remainingTime":{"_type":"Duration","unit":"sec","value":20},
            "expectedFinishAt":{"_type":"Timestamp","value":1796688000000_u64}}),
        );
        let before = read(m, &a, cap);
        for state in ["paused", "running", "error", "running"] {
            observe_state(m, &mut a, cap, json!({"state":state}));
        }
        assert_eq!(read(m, &a, cap), before);
        for end in ["completed", "failed", "stopped", "idle"] {
            let mut next = a.clone();
            observe_state(
                m,
                &mut next,
                cap,
                json!({"state":end,"progress":100,"errors":["cannotComplete"]}),
            );
            let original = next.clone();
            assert!(apply_observed_payload(
                m,
                &mut next,
                cap,
                &fields(json!({"state":"running","progress":101}))
            )
            .is_err());
            assert_eq!(next, original);
            observe_state(
                m,
                &mut next,
                cap,
                json!({"state":"running","activeProgram":second}),
            );
            let r = read(m, &next, cap);
            assert_eq!(r["activeProgram"], second);
            assert_eq!(r["errors"], json!(["cannotComplete"]));
            for key in ["progress", "phase", "remainingTime", "expectedFinishAt"] {
                assert!(r[key].is_null(), "{m} {end} {key} {r}");
            }
            observe_state(
                m,
                &mut next,
                cap,
                json!({"state":"completed","progress":100}),
            );
            observe_state(
                m,
                &mut next,
                cap,
                json!({"state":"paused","progress":4,"phase":phase,"errors":[]}),
            );
            let r = read(m, &next, cap);
            assert_eq!(r["progress"], 4);
            assert_eq!(r["errors"], json!([]));
            assert_eq!(r["phase"], phase);
            assert!(r["activeProgram"].is_null());
        }
    }
}

#[test]
fn appliance_feedback_catalogs_cover_each_declared_program_source() {
    for (m, cap) in [
        (WASHER_V1, "data.laundryAttributes"),
        (DRYER_V1, "data.laundryAttributes"),
        (WASHER_DRYER_V1, "data.laundryAttributes"),
        (DISHWASHER_V1, "data.dishwasherAttributes"),
    ] {
        let a = default_attributes(m).unwrap();
        let facts = project_discovery(m, &a, cap, "").unwrap();
        let states = facts["supportedStates"].as_array().unwrap();
        for (field, choices) in [
            ("program", "reportablePrograms"),
            ("activeProgram", "reportableActivePrograms"),
        ] {
            assert!(states.contains(&json!(field)));
            assert!(!facts[choices].as_array().unwrap().is_empty());
        }
        assert_ne!(
            facts["reportablePrograms"],
            facts["reportableActivePrograms"]
        );
    }
}

#[test]
fn native_microwave_extension_preserves_pauses_and_validates_before_writing() {
    let m = MICROWAVE_V1;
    let mut a = default_attributes(m).unwrap();
    let cap = "command.microwaveControl";
    let request =
        json!({"command":"addTime","additionalTime":{"_type":"Duration","unit":"min","value":0.5}});
    reject(m, &mut a, cap, request.clone());
    write(m, &mut a, cap, json!({"command":"start"}));
    observe_state(
        m,
        &mut a,
        "state.microwave",
        json!({"activeProgram":"popcorn","progress":25,"phase":"cooking","elapsedTime":{"_type":"Duration","value":15,"unit":"sec"},"remainingTime":{"_type":"Duration","value":45,"unit":"sec"},"expectedFinishAt":{"_type":"Timestamp","value":1800000000000_u64}}),
    );
    write(m, &mut a, cap, json!({"command":"pause"}));
    for payload in [
        json!({"command":"addTime"}),
        json!({"command":"addTime","additionalTime":30}),
        json!({"command":"addTime","additionalTime":{"_type":"Duration","value":0,"unit":"sec"}}),
        json!({"command":"addTime","additionalTime":{"_type":"Duration","value":1.1,"unit":"sec"}}),
        json!({"command":"addTime","additionalTime":{"_type":"Duration","value":86400,"unit":"sec"}}),
        json!({"command":"addTime","additionalTime":request["additionalTime"],"mode":"heat"}),
        json!({"command":"start","additionalTime":request["additionalTime"]}),
    ] {
        reject(m, &mut a, cap, payload);
    }
    let result = write(m, &mut a, cap, request.clone());
    assert_eq!(result.events.len(), 2);
    let r = read(m, &a, "state.microwave");
    assert_eq!(r["state"], "paused");
    assert_eq!(r["activeProgram"], "popcorn");
    assert_eq!(r["elapsedTime"]["value"], 15);
    assert_eq!(r["remainingTime"]["value"], 75.);
    assert!(r["progress"].is_null() && r["expectedFinishAt"].is_null());
    assert_eq!(
        read(m, &a, "state.microwaveSetting")["cookTime"]["value"],
        90.
    );
    write(m, &mut a, cap, json!({"command":"stop"}));
    reject(m, &mut a, cap, request);
}
#[test]
fn cooking_feedback_is_not_a_mode_or_a_previous_tasks_snapshot() {
    for (m, cap, program, setting) in [
        (OVEN_V1, "state.oven", "pizza", "state.ovenSetting"),
        (
            MICROWAVE_V1,
            "state.microwave",
            "popcorn",
            "state.microwaveSetting",
        ),
    ] {
        let mut a = default_attributes(m).unwrap();
        let mode = read(m, &a, setting)["mode"].clone();
        for bad in [
            json!({"activeProgram":mode}),
            json!({"progress":101}),
            json!({"errors":["x"]}),
            json!({"elapsedTime":{"_type":"Temperature","value":5,"unit":"sec"}}),
            json!({"expectedFinishAt":"later"}),
        ] {
            let original = a.clone();
            assert!(apply_observed_payload(m, &mut a, cap, &fields(bad)).is_err());
            assert_eq!(a, original);
        }
        observe_state(
            m,
            &mut a,
            cap,
            json!({"state":"running","activeProgram":program,"elapsedTime":{"_type":"Duration","value":7,"unit":"min"},"progress":68.2,"errors":["overheat"]}),
        );
        assert_eq!(read(m, &a, setting)["mode"], mode);
        observe_state(m, &mut a, cap, json!({"state":"failed"}));
        observe_state(m, &mut a, cap, json!({"state":"running","phase":"preheat"}));
        let r = read(m, &a, cap);
        assert_eq!(r["phase"], "preheat");
        assert_eq!(r["errors"], json!(["overheat"]));
        for field in [
            "elapsedTime",
            "progress",
            "activeProgram",
            "expectedFinishAt",
            "remainingTime",
        ] {
            assert!(r[field].is_null());
        }
    }
    let mut a = default_attributes(COOKTOP_V1).unwrap();
    observe_state(
        COOKTOP_V1,
        &mut a,
        "state.cooktop",
        json!({"errors":["overheat"]}),
    );
    assert_eq!(
        read(COOKTOP_V1, &a, "state.cooktop")["errors"],
        json!(["overheat"])
    );
}

#[test]
fn cooking_only_exposes_declared_readings_and_limits_extensions() {
    let m = MICROWAVE_V1;
    let mut a = default_attributes(m).unwrap();
    a.get_mut("metadata").unwrap()["supportedStates"] = json!(["temperature", "mode"]);
    let current = read(m, &a, "state.microwave");
    assert_eq!(current.as_object().unwrap().len(), 2);
    assert!(current.get("state").is_some());
    assert!(current.get("temperature").is_some());
    assert!(apply_observed_payload(
        m,
        &mut a,
        "state.microwave",
        &fields(json!({"progress":20}))
    )
    .is_err());
    let mut a = default_attributes(m).unwrap();
    a.get_mut("metadata").unwrap()["maxCookTime"]["value"] = json!(75);
    let cap = "command.microwaveControl";
    write(m, &mut a, cap, json!({"command":"start"}));
    let extension =
        json!({"command":"addTime","additionalTime":{"_type":"Duration","unit":"sec","value":15}});
    write(m, &mut a, cap, extension.clone());
    reject(m, &mut a, cap, extension);
    observe_state(
        m,
        &mut a,
        "state.microwave",
        json!({"activeProgram":"popcorn"}),
    );
    observe_state(m, &mut a, "state.microwave", json!({"state":"completed"}));
    assert!(read(m, &a, "state.microwave")["activeProgram"].is_null());
}

#[test]
fn observed_stop_and_command_stop_expire_the_same_cycle_fields() {
    for (m, topic, program, phase) in [
        (WASHER_V1, "laundry", "Cottons", "washing"),
        (DRYER_V1, "laundry", "Cottons", "drying"),
        (WASHER_DRYER_V1, "laundry", "Cottons", "washing"),
        (DISHWASHER_V1, "dishwasher", "eco", "washing"),
        (OVEN_V1, "oven", "pizza", "cooking"),
        (MICROWAVE_V1, "microwave", "popcorn", "cooking"),
    ] {
        let cap = &format!("state.{topic}");
        let mut a = default_attributes(m).unwrap();
        observe_state(
            m,
            &mut a,
            cap,
            json!({"state":"running","activeProgram":program,"phase":phase,"remainingTime":{"_type":"Duration","unit":"sec","value":54},"progress":43,"expectedFinishAt":{"_type":"Timestamp","value":1800000000000_u64},"errors":["cannotComplete"]}),
        );
        let mut stopped = a.clone();
        write(
            m,
            &mut stopped,
            &format!("command.{topic}Control"),
            json!({"command":"stop"}),
        );
        for end in ["stopped", "idle", "completed", "failed"] {
            let mut next = a.clone();
            observe_state(m, &mut next, cap, json!({"state":end}));
            let state = read(m, &next, cap);
            for field in [
                "activeProgram",
                "phase",
                "remainingTime",
                "expectedFinishAt",
            ] {
                assert!(state[field].is_null(), "{m} {end} {field}");
            }
            assert_eq!(state["progress"], 43);
            assert_eq!(state["errors"], json!(["cannotComplete"]));
            if end == "stopped" {
                assert_eq!(state, read(m, &stopped, cap));
            }
        }
        observe_state(
            m,
            &mut a,
            cap,
            json!({"state":"completed","progress":100,"remainingTime":{"_type":"Duration","unit":"sec","value":0}}),
        );
        assert_eq!(read(m, &a, cap)["remainingTime"]["value"], 0);
    }
}

#[test]
fn temperature_only_reports_without_a_task_state_are_writable() {
    for t in ["oven", "microwave"] {
        let m = &format!("playground.kitchen.{t}.v1");
        let mut a = default_attributes(m).unwrap();
        a.get_mut("metadata").unwrap()["supportedStates"] = json!(["temperature", "mode"]);
        let cap = &format!("state.{t}");
        let v = json!({"temperature":{"_type":"Temperature","value":23,"unit":"C"}});
        observe_state(m, &mut a, cap, v.clone());
        assert_eq!(
            read(m, &a, cap),
            json!({"state":"idle","temperature":{"_type":"Temperature","value":23,"unit":"C"}})
        );
    }
}

#[test]
fn cooking_commands_respect_declared_arguments_and_independent_start_modes() {
    let sec = |value| json!({"_type":"Duration","unit":"sec","value":value});
    for (t, mode, other) in [("oven", "bake", "grill"), ("microwave", "heat", "defrost")] {
        let m = &format!("playground.kitchen.{t}.v1");
        let mut a = default_attributes(m).unwrap();
        let setting = &format!("command.{t}Setting");
        let control = &format!("command.{t}Control");
        let meta = a.get_mut("metadata").unwrap();
        meta["minCookTime"] = sec(15);
        meta["maxCookTime"] = sec(75);
        meta["selectableModes"] = json!([mode]);
        meta["startableModes"] = json!([other]);
        meta["startModeRequirement"] = json!("required");
        meta["startCookTimeRequirement"] = json!("required");
        for n in [14, 76] {
            reject(m, &mut a, setting, json!({"cookTime":sec(n)}));
            reject(
                m,
                &mut a,
                control,
                json!({"command":"start","mode":other,"cookTime":sec(n)}),
            );
        }
        reject(m, &mut a, setting, json!({"mode":other}));
        reject(
            m,
            &mut a,
            control,
            json!({"command":"start","mode":mode,"cookTime":sec(60)}),
        );
        reject(
            m,
            &mut a,
            control,
            json!({"command":"start","cookTime":sec(60)}),
        );
        reject(m, &mut a, control, json!({"command":"start","mode":other}));
        write(m, &mut a, setting, json!({"cookTime":sec(15)}));
        write(
            m,
            &mut a,
            control,
            json!({"command":"start","mode":other,"cookTime":sec(75)}),
        );
        assert_eq!(read(m, &a, &format!("state.{t}"))["remainingTime"], sec(75));
        let mut a = default_attributes(m).unwrap();
        let meta = a.get_mut("metadata").unwrap();
        meta["supportedSettings"] = json!(["mode"]);
        meta["startModeRequirement"] = json!("unsupported");
        meta["startCookTimeRequirement"] = json!("unsupported");
        reject(m, &mut a, setting, json!({"mode":other,"cookTime":sec(70)}));
        reject(m, &mut a, control, json!({"command":"start","mode":other}));
        reject(
            m,
            &mut a,
            control,
            json!({"command":"start","cookTime":sec(70)}),
        );
        write(m, &mut a, control, json!({"command":"start"}));
    }
}

#[test]
fn appliance_projection_and_observations_obey_readable_fields() {
    for (m, cap, fields, expected, unsupported) in [
        (
            DISHWASHER_V1,
            "state.dishwasher",
            json!(["program"]),
            json!({"state":"idle"}),
            json!({"progress":54}),
        ),
        (
            REFRIGERATOR_V1,
            "state.refrigeratorSetting",
            json!(["mode"]),
            json!({"mode":"auto"}),
            json!({"rapidCooling":"enabled"}),
        ),
        (
            PET_FEEDER_V1,
            "state.petFeeder",
            Value::Null,
            json!({"feedingState":"idle"}),
            json!({"foodLevel":"low"}),
        ),
    ] {
        let mut a = default_attributes(m).unwrap();
        let meta = a.get_mut("metadata").unwrap();
        if fields.is_null() {
            meta["canGetFoodLevel"] = json!(false)
        } else {
            meta["supportedStates"] = fields
        }
        assert_eq!(read(m, &a, cap), expected);
        let old = a.clone();
        assert!(apply_observed_payload(m, &mut a, cap, unsupported.as_object().unwrap()).is_err());
        assert_eq!(old, a);
    }
}

#[test]
fn pet_feeder_enforces_joint_contracts_exact_weights_and_activity_free_dispensing() {
    // B7: when activity feedback is disabled, repeated dispenses work without wedging.
    let mut a = default_attributes(PET_FEEDER_V1).unwrap();
    a.get_mut("metadata").unwrap()["canGetFeedingState"] = json!(false);
    assert_eq!(
        read(PET_FEEDER_V1, &a, "state.petFeeder"),
        json!({"foodLevel": "normal"})
    );
    let first = write(
        PET_FEEDER_V1,
        &mut a,
        "command.dispensePetFood",
        json!({"portions": 2}),
    );
    assert!(first.events.is_empty());
    let second = write(
        PET_FEEDER_V1,
        &mut a,
        "command.dispensePetFood",
        json!({"weight": {"_type": "Weight", "value": 0.02, "unit": "kg"}}),
    );
    assert!(second.events.is_empty());
    // Exact same-unit weight matching rejects even tiny fractional near-misses.
    for near_miss in [20.00005, 20.00000001] {
        assert!(handle_command(
            PET_FEEDER_V1,
            &mut a,
            "command.dispensePetFood",
            json!({"weight": {"_type": "Weight", "value": near_miss, "unit": "g"}})
                .as_object()
                .unwrap()
        )
        .is_err());
    }
    // Empty food level still blocks dispensing.
    apply_observed_payload(
        PET_FEEDER_V1,
        &mut a,
        "state.petFeeder",
        json!({"foodLevel": "empty"}).as_object().unwrap(),
    )
    .unwrap();
    assert!(handle_command(
        PET_FEEDER_V1,
        &mut a,
        "command.dispensePetFood",
        json!({"portions": 1}).as_object().unwrap()
    )
    .is_err());

    // B8: reject inconsistent metadata combinations and all-null observations.
    let base_meta = default_attributes(PET_FEEDER_V1).unwrap()["metadata"].clone();
    for patch in [
        json!({"supportPortions": false, "availablePortions": [], "supportWeight": false, "availableWeights": []}),
        json!({"supportPortions": true, "availablePortions": []}),
        json!({"supportPortions": false, "availablePortions": [1]}),
        json!({"supportWeight": true, "availableWeights": []}),
        json!({"supportWeight": false, "availableWeights": [{"_type": "Weight", "value": 20, "unit": "g"}]}),
        json!({"availablePortions": [1, 1, 2]}),
        json!({"availableWeights": [
            {"_type": "Weight", "value": 20, "unit": "g"},
            {"_type": "Weight", "value": 20, "unit": "g"}
        ]}),
        json!({"availableWeights": [
            {"_type": "Weight", "value": 20, "unit": "g"},
            {"_type": "Weight", "value": 0.02, "unit": "kg"}
        ]}),
        json!({"canGetFeedingState": false, "canGetFoodLevel": false}),
    ] {
        let mut meta = base_meta.clone();
        for (k, v) in patch.as_object().unwrap() {
            meta[k] = v.clone();
        }
        let mut attrs = default_attributes(PET_FEEDER_V1).unwrap();
        attrs.insert("metadata".into(), meta);
        assert!(
            project_state(PET_FEEDER_V1, &attrs, "state.petFeeder").is_err(),
            "{patch}"
        );
        assert!(
            project_state(PET_FEEDER_V1, &attrs, "data.petFeederAttributes").is_err(),
            "{patch}"
        );
    }

    // All-null observation is rejected; single null reading is omitted and recoverable via observe.
    let mut partial = default_attributes(PET_FEEDER_V1).unwrap();
    apply_observed_payload(
        PET_FEEDER_V1,
        &mut partial,
        "state.petFeeder",
        json!({"feedingState": null}).as_object().unwrap(),
    )
    .unwrap();
    assert_eq!(
        read(PET_FEEDER_V1, &partial, "state.petFeeder"),
        json!({"foodLevel": "normal"})
    );
    assert!(apply_observed_payload(
        PET_FEEDER_V1,
        &mut partial,
        "state.petFeeder",
        json!({"foodLevel": null}).as_object().unwrap()
    )
    .is_err());
    apply_observed_payload(
        PET_FEEDER_V1,
        &mut partial,
        "state.petFeeder",
        json!({"feedingState": "idle"}).as_object().unwrap(),
    )
    .unwrap();
    assert_eq!(
        read(PET_FEEDER_V1, &partial, "state.petFeeder"),
        json!({"feedingState": "idle", "foodLevel": "normal"})
    );
}

#[test]
fn rain_and_freeze_sensitivities_are_independent_across_all_paths() {
    let m = SENSOR_STATION_V1;
    let mut a = default_attributes(m).unwrap();
    for (name, level) in [("rain", 1), ("freeze", 3)] {
        let data = format!("data.{name}DetectionAttributes");
        let cap = format!("state.{name}DetectionSetting");
        let command = format!("command.{name}DetectionSetting");
        let facts = read(m, &a, &data);
        for id in [&cap, &command] {
            assert!(exposes_capability(m, id));
            assert_eq!(json!(project_discovery(m, &a, id, "$f1").unwrap()), facts);
        }
        assert_eq!(facts["reportableSensitivities"], json!([1, 2, 3]));
        assert_eq!(facts["selectableSensitivities"], json!([1, 2, 3]));
        assert_eq!(
            read(m, &a, &cap)["sensitivity"],
            facts["defaultSensitivity"]
        );
        let event = write(m, &mut a, &command, json!({"sensitivity":level}));
        assert_eq!(event.events.len(), 1);
        assert_eq!(event.events[0].capability, cap);
        for input in [
            json!({}),
            json!({"sensitivity":4}),
            json!({"sensitivity":1.5}),
            json!({"sensitivity":2,"extra":1}),
        ] {
            reject(m, &mut a, &command, input.clone());
            let before = a.clone();
            assert!(apply_observed_payload(m, &mut a, &cap, &fields(input)).is_err());
            assert_eq!(a, before);
        }
    }
    assert_eq!(read(m, &a, "state.rainDetectionSetting")["sensitivity"], 1);
    assert_eq!(
        read(m, &a, "state.freezeDetectionSetting")["sensitivity"],
        3
    );
    observe_state(
        m,
        &mut a,
        "state.freezeDetectionSetting",
        json!({"sensitivity":2}),
    );
    assert_eq!(read(m, &a, "state.rainDetectionSetting")["sensitivity"], 1);
    assert_eq!(read(m, &a, "state.freezeDetection")["state"], "notDetected");
    assert_eq!(read(m, &a, "state.rainDetection")["state"], "notDetected");
}

#[test]
fn temperature_thresholds_are_aggregate_settings_and_never_change_alarm_feedback() {
    let m = DEVICE_ALARM_V1;
    let mut a = default_attributes(m).unwrap();
    let state = "state.temperatureAlarmSetting";
    let command = "command.temperatureAlarmSetting";
    let facts = read(m, &a, "data.temperatureAlarmAttributes");
    let alarms = read(m, &a, "state.temperatureAlarm");
    assert!(exposes_capability(m, state) && exposes_capability(m, command));
    assert!(project_capability_data(m, &a).unwrap().contains_key(state));
    assert_eq!(facts["readableThresholds"], facts["writableThresholds"]);
    let original = read(m, &a, state);
    for invalid in [
        json!({}),
        json!({"alarm":"majorOverTemperature"}),
        json!({"enabledState":"disabled"}),
        json!({"majorOverTemperatureThreshold":5}),
        json!({"alarm":"doorFault","enabledState":"disabled"}),
        json!({"majorOverTemperatureThreshold":{"_type":"Duration","unit":"sec","value":4}}),
        json!({"majorOverTemperatureThreshold":{"_type":"Temperature","unit":"C","value":200}}),
    ] {
        reject(m, &mut a, command, invalid.clone());
        let before = a.clone();
        assert!(apply_observed_payload(m, &mut a, state, &fields(invalid)).is_err());
        assert_eq!(before, a);
    }
    let input = json!({
        "majorOverTemperatureThreshold": {"_type":"Temperature","value":100,"unit":"F"},
        "alarm": "majorUnderTemperature",
        "enabledState": "disabled"
    });
    let outcome = handle_command(m, &mut a, command, input.as_object().unwrap()).unwrap();
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(outcome.events[0].capability, state);
    assert_eq!(outcome.events[0].payload, read(m, &a, state));
    assert_eq!(
        read(m, &a, state)["majorOverTemperatureThreshold"],
        input["majorOverTemperatureThreshold"]
    );
    assert_eq!(
        read(m, &a, state)["majorUnderTemperatureThreshold"],
        original["majorUnderTemperatureThreshold"]
    );
    assert_eq!(
        read(m, &a, state)["enabledAlarms"],
        json!(["majorOverTemperature"])
    );
    observe_state(
        m,
        &mut a,
        state,
        json!({"majorUnderTemperatureThreshold":{"_type":"Temperature","value":-2,"unit":"C"}}),
    );
    assert_eq!(
        read(m, &a, state)["majorUnderTemperatureThreshold"]["value"],
        -2
    );
    assert_eq!(
        read(m, &a, state)["majorOverTemperatureThreshold"],
        input["majorOverTemperatureThreshold"]
    );
    assert_eq!(read(m, &a, "state.temperatureAlarm"), alarms);
}
