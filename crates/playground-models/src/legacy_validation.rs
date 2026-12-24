//! Validation for the original flat fixture profiles. The public mutation boundary
//! stages changes, validates the complete result and commits only on success.
use super::*;

pub(super) fn number(value: &Value, min: f64, max: f64) -> Result<()> {
    ensure!(
        value
            .as_f64()
            .is_some_and(|n| n.is_finite() && n >= min && n <= max),
        "Expected a number in {min}..={max}"
    );
    Ok(())
}
pub(super) fn choice(value: &Value, options: &[&str]) -> Result<()> {
    ensure!(
        value.as_str().is_some_and(|v| options.contains(&v)),
        "Invalid state: {value}"
    );
    Ok(())
}
pub(super) fn celsius(value: &Value) -> Result<f64> {
    ensure!(value["_type"] == "Temperature", "Expected Temperature");
    let n = value["value"]
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| anyhow!("Invalid temperature"))?;
    match value["unit"].as_str() {
        Some("C") => Ok(n),
        Some("F") => Ok((n - 32.) * 5. / 9.),
        _ => Err(anyhow!("Expected C or F")),
    }
}
pub(super) fn temperature_range(value: &Value, min: &Value, max: &Value) -> Result<()> {
    let n = celsius(value)?;
    let low = celsius(min)?;
    let high = celsius(max)?;
    ensure!(
        low <= high && n >= low - 0.0001 && n <= high + 0.0001,
        "Temperature outside {low}..={high} C"
    );
    Ok(())
}
pub(super) fn reading(
    model: &str,
    a: &Map<String, Value>,
    cap: &str,
    out: &Map<String, Value>,
) -> Result<()> {
    let state = &out.get("state").cloned().unwrap_or(Value::Null);
    match cap {
        "state.lightOnOff" | "state.powerOnOff" => choice(state, &["on", "off"])?,
        "state.contactSensor" => choice(state, &["open", "closed"])?,
        "state.doorLock" => choice(
            &out["lockState"],
            &[
                "locked",
                "unlocked",
                "unlatched",
                "notFullyLocked",
                "unknown",
            ],
        )?,
        "state.tamperDetection" => choice(state, &["clear", "detected"])?,
        "state.motionDetection" => choice(state, &["motion", "noMotion"])?,
        "state.presenceDetection" => choice(state, &["present", "notPresent"])?,
        "state.waterDetection" => choice(state, &["dry", "wet"])?,
        "state.audioMute" => choice(state, &["mute", "unmute"])?,
        "state.lightSetting" => {
            ensure!(
                out.contains_key("turnOnBrightness") != out.contains_key("turnOnBrightnessMode")
                    && out.keys().all(|k| matches!(
                        k.as_str(),
                        "turnOnBrightness"
                            | "turnOnBrightnessMode"
                            | "fadeInDuration"
                            | "fadeOutDuration"
                    )),
                "Expected one brightness choice and optional directional fades"
            );
            for field in ["fadeInDuration", "fadeOutDuration"] {
                if let Some(value) = out.get(field) {
                    observed_duration(value)?;
                }
            }
            if let Some(level) = out.get("turnOnBrightness") {
                number(level, 1., 100.)?;
            } else {
                choice(
                    out.get("turnOnBrightnessMode")
                        .ok_or_else(|| anyhow!("Missing turn-on mode"))?,
                    &["deviceDefault", "restore"],
                )?;
            }
        }
        "state.doorLockSetting" => {
            choice(&out["soundVolume"], &["silent", "low", "medium", "high"])?;
            if a.contains_key("lastOperation") {
                choice(&out["operatingMode"], settings::LOCK_MODES)?;
                choice(&out["operationLightMode"], settings::LIGHT_MODES)?;
                for key in ["privacyButton", "oneTouchLocking", "insideStatusLight"] {
                    choice(&out[key], &["enabled", "disabled"])?;
                }
            }
        }
        "state.thermostatSetting" => {
            choice(&out["displayTemperatureUnit"], &["celsius", "fahrenheit"])?;
            for (low, high, target, min, max) in [
                (
                    "heatingLowerLimit",
                    "heatingUpperLimit",
                    "unoccupiedHeatingSetpoint",
                    5.,
                    32.,
                ),
                (
                    "coolingLowerLimit",
                    "coolingUpperLimit",
                    "unoccupiedCoolingSetpoint",
                    16.,
                    35.,
                ),
            ] {
                for key in [low, high] {
                    temperature_range(&out[key], &temperature(min, "C"), &temperature(max, "C"))?;
                }
                temperature_range(&out[target], &out[low], &out[high])?;
            }
            ensure!(
                celsius(&out["unoccupiedHeatingSetpoint"])?
                    <= celsius(&out["unoccupiedCoolingSetpoint"])? + 0.0001,
                "Unoccupied setpoints overlap"
            );
        }
        "state.lightBrightness" => number(&out["brightness"], 0., 100.)?,
        "state.audioVolume" => number(&out["volume"], 0., 100.)?,
        "state.humidity" => number(&out["humidity"], 0., 100.)?,
        "state.illuminance" => number(&out["illuminanceLux"], 0., f64::MAX)?,
        "state.temperature" => {
            celsius(&out["temperature"])?;
        }
        "state.lightColorTemperature" => number(
            &out["colorTemperature"],
            required_number(a, "minColorTemperature")?,
            required_number(a, "maxColorTemperature")?,
        )?,
        "state.thermostat" => {
            celsius(&out["outdoorTemperature"])?;
            choice(&out["occupancyState"], &["occupied", "unoccupied"])?;
            for fault in out["errors"]
                .as_array()
                .ok_or_else(|| anyhow!("Expected a fault list"))?
            {
                choice(
                    fault,
                    &[
                        "coolingCircuitFault",
                        "indoorSensorFault",
                        "outdoorSensorFault",
                        "coilSensorFault",
                        "fanFault",
                        "otherFault",
                    ],
                )?;
            }
            for (field, options) in [
                ("hvacMode", "reportableHvacModes"),
                ("presetMode", "reportablePresetModes"),
            ] {
                ensure_in_string_list(
                    a,
                    options,
                    out[field]
                        .as_str()
                        .ok_or_else(|| anyhow!("Invalid {field}"))?,
                )?;
            }
            choice(
                &out["runningState"],
                &["off", "idle", "cool", "heat", "fan", "dry"],
            )?;
            celsius(&out["temperature"])?;
            for (field, min, max) in [
                (
                    "coolingSetpoint",
                    "minCoolingSetpoint",
                    "maxCoolingSetpoint",
                ),
                (
                    "heatingSetpoint",
                    "minHeatingSetpoint",
                    "maxHeatingSetpoint",
                ),
            ] {
                temperature_range(&out[field], &a[min], &a[max])?;
            }
        }
        "state.airComposition" | "state.airQuality" => {
            for field in air_sensor_fields(model, cap) {
                let raw = a.get(field).ok_or_else(|| anyhow!("Missing {field}"))?;
                ensure!(raw.is_null() || !out[field].is_null(), "Invalid {field}");
            }
        }
        "state.smokeDetector" | "state.carbonMonoxideDetector" => {
            for (field, attr) in detector_fields(cap) {
                let raw = a.get(attr).ok_or_else(|| anyhow!("Missing {attr}"))?;
                ensure!(raw.is_null() || !out[field].is_null(), "Invalid {field}");
            }
        }
        "state.smokeDetectorSetting" => ensure!(
            a["smokeSensitivity"].is_null() || !out["sensitivity"].is_null(),
            "Invalid sensitivity"
        ),
        "event.buttonPress" => {
            ensure!(out["occurred"] == true, "Invalid occurred flag");
            ensure_in_string_list(
                a,
                "supportedPressTypes",
                out["pressedType"]
                    .as_str()
                    .ok_or_else(|| anyhow!("Invalid press type"))?,
            )?;
        }
        "state.mediaPlayback" => {
            choice(
                state,
                &["playing", "paused", "stopped", "loading", "buffering"],
            )?;
            for field in ["elapsedTime", "totalTime"] {
                observed_duration(&out[field])?;
            }
        }
        "state.mediaTrack" => {
            for (key, value) in out {
                ensure!(
                    ["title", "artist", "album", "albumArt", "mediaSource"].contains(&key.as_str()),
                    "Unknown media track field"
                );
                ensure!(
                    value.is_null()
                        || if key == "albumArt" {
                            value["uri"]
                                .as_str()
                                .is_some_and(|s| s.starts_with("meowlink://artifact/"))
                        } else {
                            value.is_string()
                        },
                    "Invalid media track field"
                );
            }
        }
        _ => {}
    }
    Ok(())
}
pub(super) fn command(cap: &str, r: &Map<String, Value>) -> Result<()> {
    let fields: &[&str] = match cap {
        "command.lightOnOff"
        | "command.powerOnOff"
        | "command.doorLock"
        | "command.setAudioMute"
        | "command.controlMediaPlayback" => &["command"],
        "command.selectLightPreset" => &["preset"],
        "command.setLightEffect" => &["effect", "command"],
        "command.lightStartupSetting" => &[
            "onOffBehavior",
            "brightness",
            "brightnessMode",
            "colorTemperature",
            "colorTemperatureMode",
        ],
        "command.powerStartupSetting" => &["onOffBehavior"],
        "command.motionDetectionSetting" | "command.presenceDetectionSetting" => {
            &["holdDuration", "sensitivity"]
        }
        "command.contactSensorSetting" | "command.waterDetectionSetting" => &["sensitivity"],
        "command.doorLockSetting" | "command.thermostatSetting" => return Ok(()), // Patch validated against the model fields before mutation.
        "command.playStream" => &[
            "url",
            "mediaKind",
            "mimeType",
            "protocolInfo",
            "title",
            "artist",
            "album",
            "thumbnailUrl",
            "duration",
            "isLive",
        ],
        "command.lightSetting" => &[
            "turnOnBrightness",
            "turnOnBrightnessMode",
            "fadeInDuration",
            "fadeOutDuration",
        ],

        "command.setLightBrightness" => &["brightness", "transitionDuration"],
        "command.setLightColorTemperature" => &["colorTemperature", "transitionDuration"],
        "command.setLightColor" => &[
            "hue",
            "saturation",
            "red",
            "green",
            "blue",
            "x",
            "y",
            "transitionDuration",
        ],
        "command.coverControl" => &["command", "opening", "transitionDuration"],
        "command.setFan" => &["mode", "speed", "oscillation", "windMode"],
        "command.setThermostatMode" => &["hvacMode", "presetMode"],
        "command.setThermostatTemperature" => &["coolingSetpoint", "heatingSetpoint"],
        "command.setAudioVolume" => &["volume"],
        "command.playMedia" => &["providerMediaContentId", "mediaContent"],
        "command.broadcastAudio" => &["audio", "volume", "priority"],
        "command.testSmokeDetector" | "command.testCarbonMonoxideDetector" => &[],
        "command.setSmokeDetectorSensitivity" => &["sensitivity"],
        "command.setSmokeDetectorMute" | "command.setCarbonMonoxideDetectorMute" => &["muteState"],
        _ => return Err(anyhow!("Unsupported command")),
    };
    ensure!(
        r.keys()
            .all(|k| k == "device" || fields.contains(&k.as_str())),
        "Unknown command field"
    );
    Ok(())
}
