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
    let set = "command.setLightStartupSetting";
    let attr = read(m, &a, "data.lightStartupAttributes");
    assert_eq!(attr["minColorTemperature"], 2200);
    assert_eq!(
        attr["selectableBrightnessModes"],
        json!(["restore", "minimum"])
    );
    write(
        m,
        &mut a,
        "command.setLightSetting",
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
    let set = "command.setPowerStartupSetting";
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
    let c = "command.occupancySetting";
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
        read(m, &a, "state.occupancySetting")["holdDuration"]["value"],
        1.5
    );
    assert_eq!(
        read(m, &a, "data.occupancyAttributes")["minHoldDuration"]["value"],
        1.0
    );
    for _ in 0..2 {
        apply_observed_payload(
            m,
            &mut a,
            "state.motion",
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
    let c = "command.playStream";
    let url = "https://example.test/stream";
    let events = write(
        m,
        &mut a,
        c,
        json!({"url":url,"mediaKind":"audio","artist":"A","title":"Track","duration":"2min"}),
    )
    .events;
    assert!(events.iter().any(|e| e.capability == "state.mediaTrack"));
    assert_eq!(read(m, &a, "state.mediaPlayback")["totalTime"], 120.0);
    for bad in [
        json!({"url":"file:///tmp/test","mediaKind":"audio"}),
        json!({"url":url}),
        json!({"url":url,"mediaKind":"unknown"}),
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
