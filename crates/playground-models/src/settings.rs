//! Saved defaults and active lighting modes are independent observations.
use super::*;
use anyhow::bail;
use legacy_validation::{choice, number};

const POWER: &[&str] = &["on", "off", "restore", "reversePrevious"];
const PRESETS: &[&str] = &["reading", "relax"];
const EFFECTS: &[&str] = &["candle", "pulse"];
pub(super) fn sensitivity(v: Option<&Value>) -> Result<u8> {
    let level = v
        .and_then(Value::as_f64)
        .filter(|v| v.fract() == 0.0 && (1.0..=3.0).contains(v))
        .ok_or_else(|| anyhow!("Expected sensitivity level 1, 2 or 3"))?;
    Ok(level as u8)
}
fn seconds(n: f64) -> Value {
    json!({"_type":"Duration","value":n,"unit":"sec"})
}

pub fn attributes(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    object_map(match c {
        "state.powerStartupSetting" | "command.powerStartupSetting" => json!({
            "supportedStates":["onOffBehavior"],"supportedSettings":["onOffBehavior"],
            "reportableOnOffBehaviors":POWER,"selectableOnOffBehaviors":POWER
        }),
        "state.lightStartupSetting" | "command.lightStartupSetting" => {
            let fields = [
                "onOffBehavior",
                "brightness",
                "brightnessMode",
                "colorTemperature",
                "colorTemperatureMode",
            ];
            json!({"supportedStates":fields,"supportedSettings":fields,
                "reportableOnOffBehaviors":POWER,"selectableOnOffBehaviors":POWER,
                "reportableBrightnessModes":["restore","minimum"],"selectableBrightnessModes":["restore","minimum"],
                "reportableColorTemperatureModes":["restore"],"selectableColorTemperatureModes":["restore"],
                "minColorTemperature":a["minColorTemperature"],"maxColorTemperature":a["maxColorTemperature"]})
        }
        "state.lightPreset" | "command.selectLightPreset" => {
            json!({"supportedStates":["preset"],"supportedSettings":["preset"],"reportablePresets":PRESETS,"selectablePresets":PRESETS})
        }
        "state.lightEffect" | "command.setLightEffect" => {
            json!({"supportedStates":["effect"],"supportedSettings":["effect"],"supportedCommands":["stop"],"reportableEffects":EFFECTS,"selectableEffects":EFFECTS})
        }
        "state.contactSensorSetting"
        | "command.contactSensorSetting"
        | "state.waterDetectionSetting"
        | "command.waterDetectionSetting"
        | "state.rainDetectionSetting"
        | "command.rainDetectionSetting"
        | "data.rainDetectionAttributes"
        | "state.freezeDetectionSetting"
        | "command.freezeDetectionSetting"
        | "data.freezeDetectionAttributes"
        | "state.motionDetectionSetting"
        | "command.motionDetectionSetting"
        | "state.presenceDetectionSetting"
        | "command.presenceDetectionSetting" => {
            let mut data = json!({"supportedStates":["sensitivity"],"supportedSettings":["sensitivity"],"reportableSensitivities":[1,2,3],"selectableSensitivities":[1,2,3],"defaultSensitivity":2});
            if c.ends_with(".motionDetectionSetting") && a.contains_key("holdSeconds") {
                data["supportedStates"] = json!(["holdDuration", "sensitivity"]);
                data["supportedSettings"] = json!(["holdDuration", "sensitivity"]);
                data["minHoldDuration"] = seconds(1.);
                data["maxHoldDuration"] = seconds(3600.);
            }
            data
        }
        _ => bail!("Unknown setting"),
    })
}

fn validate_startup(a: &Map<String, Value>, s: &Map<String, Value>, light: bool) -> Result<()> {
    ensure!(!s.is_empty(), "Missing startup setting");
    for (key, value) in s {
        match key.as_str() {
            "onOffBehavior" => choice(value, POWER)?,
            "brightness" if light => number(value, 1., 100.)?,
            "brightnessMode" if light => choice(value, &["restore", "minimum"])?,
            "colorTemperature" if light => number(
                value,
                required_number(a, "minColorTemperature")?,
                required_number(a, "maxColorTemperature")?,
            )?,
            "colorTemperatureMode" if light => choice(value, &["restore"])?,
            _ => bail!("Unknown startup field {key}"),
        }
    }
    for (value, mode) in [
        ("brightness", "brightnessMode"),
        ("colorTemperature", "colorTemperatureMode"),
    ] {
        ensure!(
            !(s.contains_key(value) && s.contains_key(mode)),
            "Choose {value} or {mode}"
        );
    }
    Ok(())
}

fn operation(r: &Map<String, Value>) -> Result<()> {
    ensure!(
        r.keys()
            .all(|k| matches!(k.as_str(), "operation" | "result" | "source" | "reason")),
        "Unknown operation field"
    );
    choice(&value_attr(r, "operation")?, &["lock", "unlock", "unlatch"])?;
    choice(&value_attr(r, "result")?, &["succeeded", "failed"])?;
    if let Some(v) = r.get("source") {
        choice(v, &["manual", "remote", "keypad"])?;
    }
    if let Some(v) = r.get("reason") {
        ensure!(
            r["result"] == "failed",
            "Only a failed operation can have a reason"
        );
        choice(v, &["invalidCredential", "jammed"])?;
    }
    Ok(())
}

pub(super) const ALARMS: &[&str] = &[
    "tamper",
    "lockJammed",
    "doorAjar",
    "forcedOpen",
    "invalidCodeLimitReached",
    "duress",
];
pub(super) const LOCK_MODES: &[&str] = &["normal", "vacation"];
pub(super) const LIGHT_MODES: &[&str] = &["off", "exceptAccessGranted", "allEvents"];
const LOCK_FIELDS: &[(&str, &str)] = &[
    ("soundVolume", "lockSoundVolume"),
    ("operatingMode", "operatingMode"),
    ("operationLightMode", "operationLightMode"),
    ("privacyButton", "privacyButton"),
    ("oneTouchLocking", "oneTouchLocking"),
    ("insideStatusLight", "insideStatusLight"),
];
const CLIMATE_FIELDS: &[(&str, &str)] = &[
    ("displayTemperatureUnit", "displayTemperatureUnit"),
    ("heatingLowerLimit", "minHeatingSetpoint"),
    ("heatingUpperLimit", "maxHeatingSetpoint"),
    ("coolingLowerLimit", "minCoolingSetpoint"),
    ("coolingUpperLimit", "maxCoolingSetpoint"),
    ("unoccupiedHeatingSetpoint", "unoccupiedHeatingSetpoint"),
    ("unoccupiedCoolingSetpoint", "unoccupiedCoolingSetpoint"),
];
fn config_fields(c: &str) -> &'static [(&'static str, &'static str)] {
    if c == "state.doorLockSetting" {
        LOCK_FIELDS
    } else {
        CLIMATE_FIELDS
    }
}
pub(super) fn read_configuration(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    config_fields(c)
        .iter()
        .filter(|(key, _)| {
            c != "state.doorLockSetting" || *key == "soundVolume" || a.contains_key("lastOperation")
        })
        .map(|&(key, attr)| Ok((key.into(), value_attr(a, attr)?)))
        .collect()
}
pub(super) fn patch_configuration(
    a: &mut Map<String, Value>,
    c: &str,
    r: &Map<String, Value>,
) -> Result<()> {
    let fields = config_fields(c);
    ensure!(
        r.keys().any(|name| name != "device")
            && r.keys()
                .all(|name| name == "device" || fields.iter().any(|&(key, _)| key == name)),
        "Invalid configuration patch"
    );
    copy_optional_payload_fields(a, r, fields);
    Ok(())
}

pub fn read(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    match c {
        "state.powerStartupSetting" | "state.lightStartupSetting" => {
            let s = object_attr(a, "startup")?;
            validate_startup(a, &s, c == "state.lightStartupSetting")?;
            Ok(s)
        }
        "state.lightPreset" => {
            let preset = value_attr(a, "preset")?;
            if !preset.is_null() {
                choice(&preset, PRESETS)?;
                ensure!(
                    a["effect"]["state"] == "inactive",
                    "Preset and effect conflict"
                );
            }
            object_map(json!({"preset":preset}))
        }
        "state.lightEffect" => {
            let effect = object_attr(a, "effect")?;
            let name = value_attr(&effect, "effect")?;
            ensure!(effect.len() == 2, "Invalid effect fields");
            match required_string(&effect, "state")?.as_str() {
                "inactive" => ensure!(name.is_null(), "Inactive effect must be null"),
                "active" => choice(&name, EFFECTS)?,
                _ => bail!("Invalid light effect state"),
            }
            Ok(effect)
        }
        "state.motionDetectionSetting"
        | "state.presenceDetectionSetting"
        | "state.contactSensorSetting"
        | "state.waterDetectionSetting" => {
            let mut v = json!({"sensitivity":sensitivity(a.get("detectionSensitivity"))?});
            if c == "state.motionDetectionSetting" && a.contains_key("holdSeconds") {
                number(&value_attr(a, "holdSeconds")?, 1., 3600.)?;
                number(&value_attr(a, "remainingSeconds")?, 0., 3600.)?;
                v["holdDuration"] = seconds(required_number(a, "holdSeconds")?);
            }
            object_map(v)
        }
        "event.doorLockAlarm" => {
            let r = object_attr(a, "lastLockAlarm")?;
            ensure!(r.len() == 1, "Expected one alarm");
            choice(&value_attr(&r, "alarm")?, ALARMS)?;
            Ok(r)
        }
        "event.doorLockOperation" => {
            let r = object_attr(a, "lastOperation")?;
            operation(&r)?;
            Ok(r)
        }
        _ => bail!("Unknown setting"),
    }
}

pub fn observe(a: &mut Map<String, Value>, c: &str, r: &Map<String, Value>) -> Result<()> {
    match c {
        "state.lightStartupSetting" | "state.powerStartupSetting" => {
            validate_startup(a, r, c == "state.lightStartupSetting")?;
            let mut s = object_attr(a, "startup")?;
            for (value, mode) in [
                ("brightness", "brightnessMode"),
                ("colorTemperature", "colorTemperatureMode"),
            ] {
                if r.contains_key(value) {
                    s.remove(mode);
                }
                if r.contains_key(mode) {
                    s.remove(value);
                }
            }
            s.extend(r.clone());
            a.insert("startup".into(), json!(s));
        }
        "state.motionDetectionSetting"
        | "state.presenceDetectionSetting"
        | "state.contactSensorSetting"
        | "state.waterDetectionSetting" => {
            ensure!(
                !r.is_empty()
                    && r.keys().all(|k| k == "sensitivity"
                        || (k == "holdDuration"
                            && c == "state.motionDetectionSetting"
                            && a.contains_key("holdSeconds"))),
                "Expected supported detection settings"
            );
            let level = r
                .get("sensitivity")
                .map(|v| sensitivity(Some(v)))
                .transpose()?;
            if let Some(value) = r.get("holdDuration") {
                let delay =
                    duration_seconds(Some(value)).ok_or_else(|| anyhow!("Invalid holdDuration"))?;
                ensure!(
                    (1.0..=3600.0).contains(&delay),
                    "Hold duration outside range"
                );
                a.insert("holdSeconds".into(), json!(delay));
            }
            if let Some(level) = level {
                a.insert("detectionSensitivity".into(), json!(level));
            }
        }
        "state.lightPreset" => {
            ensure!(r.len() == 1, "Expected preset");
            let preset = value_attr(r, "preset")?;
            if !preset.is_null() {
                clear_lighting_mode(a);
            }
            a.insert("preset".into(), preset);
        }
        "state.lightEffect" => {
            if r.get("state").is_some_and(|v| v == "active") {
                a.insert("preset".into(), Value::Null);
            }
            let mut effect = r.clone();
            if effect.get("state").is_some_and(|s| s == "inactive") {
                effect.entry("effect").or_insert(Value::Null);
            }
            a.insert("effect".into(), json!(effect));
        }
        "event.doorLockAlarm" => {
            a.insert("lastLockAlarm".into(), json!(r));
        }
        "event.doorLockOperation" => {
            a.insert("lastOperation".into(), json!(r));
        }
        _ => bail!("Unknown setting"),
    }
    Ok(())
}

pub fn reconcile_light_report(
    previous: &Map<String, Value>,
    next: &mut Map<String, Value>,
    capability: &str,
) {
    // An effect can itself change the output. A static preset, however,
    // no longer describes the light once the reported output changes.
    let changed = |key: &str| previous[key].as_f64() != next[key].as_f64();
    let output_changed = match capability {
        "state.lightOnOff" if next["on"] == false => return clear_lighting_mode(next),
        "state.lightBrightness" => changed("brightness"),
        "state.lightColorTemperature" => changed("colorTemperature"),
        "state.lightColor" => changed("colorHue") || changed("colorSaturation"),
        _ => false,
    };
    if output_changed && !next["preset"].is_null() {
        next.insert("preset".into(), Value::Null);
    }
}

pub fn clear_lighting_mode(a: &mut Map<String, Value>) {
    a.insert("preset".into(), Value::Null);
    a.insert("effect".into(), json!({"state":"inactive","effect":null}));
}

pub fn command(
    a: &mut Map<String, Value>,
    c: &str,
    r: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let state = match c {
        "command.selectLightPreset" => {
            let (brightness, kelvin) = match required_string(r, "preset")?.as_str() {
                "reading" => (85, 4000),
                "relax" => (35, 2700),
                _ => bail!("Unknown preset"),
            };
            observe(a, "state.lightPreset", r)?;
            a.insert("brightness".into(), json!(brightness));
            a.insert("colorTemperature".into(), json!(kelvin));
            apply_power(a, true);
            "state.lightPreset"
        }
        "command.setLightEffect" => {
            ensure!(r.len() == 1, "Select a single effect or stop");
            let effect = if r.get("command").is_some_and(|v| v == "stop") {
                json!({"state":"inactive","effect":null})
            } else {
                let name = required_string(r, "effect")?;
                apply_power(a, true);
                json!({"state":"active","effect":name})
            };
            observe(a, "state.lightEffect", effect.as_object().unwrap())?;
            "state.lightEffect"
        }
        _ => {
            let state = match c {
                "command.lightStartupSetting" => "state.lightStartupSetting",
                "command.powerStartupSetting" => "state.powerStartupSetting",
                "command.contactSensorSetting" => "state.contactSensorSetting",
                "command.waterDetectionSetting" => "state.waterDetectionSetting",
                "command.motionDetectionSetting" => "state.motionDetectionSetting",
                "command.presenceDetectionSetting" => "state.presenceDetectionSetting",
                _ => bail!("Unsupported setting"),
            };
            observe(a, state, r)?;
            state
        }
    };
    projected_event(a, state)
}

pub fn advance_motion(a: &mut Map<String, Value>, elapsed: f64) -> Result<CommandOutcome> {
    let remaining = simulation_duration(required_number(a, "remainingSeconds")?)?
        .saturating_sub(simulation_duration(elapsed)?);
    let expired = a.get("motionState").is_some_and(|s| s == "motion") && remaining.is_zero();
    a.insert("remainingSeconds".into(), json!(remaining.as_secs_f64()));
    if expired {
        a.insert("motionState".into(), json!("noMotion"));
        projected_event(a, "state.motionDetection")
    } else {
        Ok(CommandOutcome::no_response())
    }
}
