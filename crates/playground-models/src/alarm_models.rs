//! Deterministic endpoint-like general alarm, temperature-alarm, electrical-protection,
//! warning-output and security-system models.
use super::*;
use std::collections::BTreeSet;
pub const DEVICE_ALARM_V1: &str = "playground.alarm.device.v1";
pub const SIREN_V1: &str = "playground.alarm.siren.v1";
pub const SECURITY_SYSTEM_V1: &str = "playground.security.system.v1";

const GENERAL_CONDITIONS: &[&str] = &["waterDrainFault", "doorFault"];
const TEMPERATURE_ALARMS: &[&str] = &["majorOverTemperature", "majorUnderTemperature"];
const TEMPERATURE_THRESHOLD_FIELDS: &[(&str, &str)] = &[
    ("majorOverTemperature", "majorOverTemperatureThreshold"),
    ("majorUnderTemperature", "majorUnderTemperatureThreshold"),
];
const ELECTRICAL_ALARMS: &[&str] = &["overVoltage", "overCurrent"];
const ELECTRICAL_THRESHOLD_FIELDS: &[&str] = &["overVoltageThreshold", "overCurrentThreshold"];
const SECURITY_COMMANDS: &[&str] = &["armHome", "armAway", "armNight", "disarm", "trigger"];
const OUTPUTS: &[&str] = &["disabled", "sound", "light", "soundAndLight"];
const SIREN_COMMANDS: &[&str] = &["on", "off", "sound", "light", "soundAndLight"];

fn object(value: Value) -> Result<Map<String, Value>> {
    value
        .as_object()
        .cloned()
        .ok_or_else(|| anyhow!("Expected alarm object"))
}

pub fn defaults(model: &str) -> Option<Map<String, Value>> {
    let attrs = match model {
        DEVICE_ALARM_V1 => {
            let general_states = GENERAL_CONDITIONS
                .iter()
                .map(|name| (name.to_string(), json!("clear")))
                .collect::<Map<_, _>>();
            let temp_states = TEMPERATURE_ALARMS
                .iter()
                .map(|name| (name.to_string(), json!("clear")))
                .collect::<Map<_, _>>();
            let electrical_states = ELECTRICAL_ALARMS
                .iter()
                .map(|name| (name.to_string(), json!("clear")))
                .collect::<Map<_, _>>();
            json!({
                "online": true,
                "alarmStates": general_states,
                "alarmSeverities": {},
                "enabledAlarms": GENERAL_CONDITIONS,
                "acknowledgedAlarms": [],
                "temperatureAlarmStates": temp_states,
                "temperatureAlarmSeverities": {},
                "enabledTemperatureAlarms": TEMPERATURE_ALARMS,
                "temperatureThresholds": {
                    "majorOverTemperature": temperature(40., "C"),
                    "majorUnderTemperature": temperature(5., "C")
                },
                "electricalAlarmStates": electrical_states,
                "electricalAlarmSeverities": {},
                "enabledElectricalAlarms": ELECTRICAL_ALARMS,
                "acknowledgedElectricalAlarms": [],
                "electricalThresholds": {
                    "overVoltageThreshold": 250.0,
                    "overCurrentThreshold": 16.0
                }
            })
        }
        SIREN_V1 => json!({
            "online": true,
            "alarmOutput": "sound",
            "sirenState": "off",
            "sirenMode": "sound",
            "sirenActivationMode": "sound",
            "sirenTone": "alarm",
            "sirenVolume": 80,
            "availableSirenTones": ["alarm", "warning"]
        }),
        SECURITY_SYSTEM_V1 => json!({"online": true, "securitySystemState": "disarmed"}),
        _ => return None,
    };
    attrs.as_object().cloned()
}

pub fn capabilities(model: &str) -> Option<&'static [&'static str]> {
    match model {
        DEVICE_ALARM_V1 => Some(&[
            "state.alarm",
            "state.alarmSetting",
            "command.alarmControl",
            "command.alarmSetting",
            "data.alarmAttributes",
            "data.alarmControlAttributes",
            "state.temperatureAlarm",
            "state.temperatureAlarmSetting",
            "command.temperatureAlarmSetting",
            "data.temperatureAlarmAttributes",
            "state.electricalProtection",
            "state.electricalProtectionSetting",
            "command.electricalProtectionSetting",
            "command.electricalProtectionControl",
            "data.electricalProtectionAttributes",
            "data.electricalProtectionControlAttributes",
        ]),
        SIREN_V1 => Some(&[
            "state.siren",
            "command.sirenControl",
            "state.sirenSetting",
            "command.sirenSetting",
            "data.sirenAttributes",
        ]),
        SECURITY_SYSTEM_V1 => Some(&[
            "state.securitySystem",
            "command.securitySystemControl",
            "data.securitySystemAttributes",
            "data.securitySystemCommandAttributes",
        ]),
        _ => None,
    }
}

pub(crate) fn parameterized_data(cap: &str) -> bool {
    matches!(
        cap,
        "data.alarmControlAttributes"
            | "data.electricalProtectionControlAttributes"
            | "data.securitySystemCommandAttributes"
    )
}

fn valid_list(value: Option<&Value>, allowed: &[&str]) -> Result<Vec<String>> {
    let values = value
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Alarm list is unavailable"))?;
    let mut seen = BTreeSet::new();
    for value in values {
        let name = value
            .as_str()
            .ok_or_else(|| anyhow!("Alarm identifier must be a string"))?;
        ensure!(
            allowed.contains(&name) && seen.insert(name.to_string()),
            "Unsupported or duplicate alarm identifier"
        );
    }
    Ok(seen.into_iter().collect())
}

fn state_value(value: Option<&Value>, allowed: &[&str]) -> Result<Value> {
    let value = value.ok_or_else(|| anyhow!("Alarm state is unavailable"))?;
    ensure!(
        value.is_null() || value.as_str().is_some_and(|s| allowed.contains(&s)),
        "Invalid alarm state"
    );
    Ok(value.clone())
}

fn condition_snapshot(
    attrs: &Map<String, Value>,
    states_key: &str,
    severities_key: &str,
    allowed: &[&str],
) -> Result<Map<String, Value>> {
    let states = attrs
        .get(states_key)
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("Alarm states are unavailable"))?;
    ensure!(
        states.len() == allowed.len() && states.keys().all(|k| allowed.contains(&k.as_str())),
        "Alarm snapshot must contain exactly its readable conditions"
    );
    let severities = attrs
        .get(severities_key)
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("Alarm severity record is unavailable"))?;
    ensure!(
        severities.keys().all(|k| allowed.contains(&k.as_str())),
        "Unsupported alarm severity condition"
    );
    let mut active = false;
    let mut unknown = false;
    let mut records = Vec::with_capacity(allowed.len());
    for name in allowed {
        let value = state_value(states.get(*name), &["clear", "active"])?;
        active |= value == "active";
        unknown |= value.is_null();
        let mut record = json!({"alarm": name, "state": value});
        if let Some(severity) = severities.get(*name) {
            ensure!(
                severity.is_null()
                    || matches!(severity.as_str(), Some("info" | "warning" | "critical")),
                "Invalid alarm severity"
            );
            record["severity"] = severity.clone();
        }
        records.push(record);
    }
    object(json!({
        "state": if active { json!("active") } else if unknown { Value::Null } else { json!("clear") },
        "alarms": records
    }))
}

fn temperature_threshold_value<'a>(attrs: &'a Map<String, Value>, name: &str) -> Result<&'a Value> {
    let value = attrs
        .get("temperatureThresholds")
        .and_then(|v| v.get(name))
        .ok_or_else(|| anyhow!("Missing temperature alarm threshold"))?;
    let c = legacy_validation::celsius(value)?;
    ensure!(
        (-40.0 - 0.0001..=120.0 + 0.0001).contains(&c),
        "Temperature threshold is outside bounds"
    );
    Ok(value)
}

fn temperature_alarm_setting_snapshot(attrs: &Map<String, Value>) -> Result<Map<String, Value>> {
    let enabled = valid_list(attrs.get("enabledTemperatureAlarms"), TEMPERATURE_ALARMS)?;
    let mut out = Map::new();
    out.insert("enabledAlarms".into(), json!(enabled));
    for (alarm, field) in TEMPERATURE_THRESHOLD_FIELDS {
        out.insert(
            (*field).into(),
            temperature_threshold_value(attrs, alarm)?.clone(),
        );
    }
    Ok(out)
}

fn electrical_protection_setting_snapshot(
    attrs: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    let enabled = valid_list(attrs.get("enabledElectricalAlarms"), ELECTRICAL_ALARMS)?;
    let thresholds = attrs
        .get("electricalThresholds")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("Missing electrical protection thresholds"))?;
    let mut out = Map::new();
    out.insert("enabledAlarms".into(), json!(enabled));
    for field in ELECTRICAL_THRESHOLD_FIELDS {
        let value = thresholds
            .get(*field)
            .ok_or_else(|| anyhow!("Missing electrical threshold {field}"))?;
        legacy_validation::number(value, 0.0, f64::MAX)?;
        out.insert((*field).into(), value.clone());
    }
    Ok(out)
}

fn apply_condition_observation(
    staged: &mut Map<String, Value>,
    payload: &Map<String, Value>,
    states_key: &str,
    severities_key: &str,
    allowed: &[&str],
) -> Result<()> {
    let records = payload
        .get("alarms")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Alarm snapshot requires its condition records"))?;
    let mut states = Map::new();
    let mut severities = Map::new();
    for record in records {
        let name = record["alarm"]
            .as_str()
            .ok_or_else(|| anyhow!("Alarm identifier is required"))?;
        ensure!(
            allowed.contains(&name) && !states.contains_key(name),
            "Unsupported or duplicate alarm identifier"
        );
        states.insert(
            name.into(),
            record
                .get("state")
                .cloned()
                .ok_or_else(|| anyhow!("Alarm state is required"))?,
        );
        if let Some(v) = record.get("severity") {
            severities.insert(name.into(), v.clone());
        }
    }
    staged.insert(states_key.into(), json!(states));
    staged.insert(severities_key.into(), json!(severities));
    let snapshot = condition_snapshot(staged, states_key, severities_key, allowed)?;
    ensure!(
        payload.get("state") == snapshot.get("state"),
        "Overall alarm state contradicts individual conditions"
    );
    Ok(())
}

fn toggle_alarm_enablement(
    attrs: &mut Map<String, Value>,
    attr_key: &str,
    allowed: &[&str],
    alarm: &str,
    enabled_state: &str,
) -> Result<Vec<String>> {
    ensure!(allowed.contains(&alarm), "Unsupported alarm condition");
    ensure!(
        ["enabled", "disabled"].contains(&enabled_state),
        "Unsupported enabledState"
    );
    let mut values = valid_list(attrs.get(attr_key), allowed)?;
    values.retain(|v| v != alarm);
    if enabled_state == "enabled" {
        values.push(alarm.into());
    }
    values.sort();
    attrs.insert(attr_key.into(), json!(values));
    Ok(values)
}

pub fn state(
    model: &str,
    attrs: &Map<String, Value>,
    cap: &str,
) -> Option<Result<Map<String, Value>>> {
    let supported = capabilities(model)?;
    if !supported.contains(&cap) {
        return Some(Err(anyhow!("Capability is not exposed by this model")));
    }
    Some(match cap {
        "state.alarm" => {
            condition_snapshot(attrs, "alarmStates", "alarmSeverities", GENERAL_CONDITIONS)
        }
        "state.alarmSetting" => valid_list(attrs.get("enabledAlarms"), GENERAL_CONDITIONS)
            .and_then(|values| object(json!({"enabledAlarms": values}))),
        "state.temperatureAlarm" => condition_snapshot(
            attrs,
            "temperatureAlarmStates",
            "temperatureAlarmSeverities",
            TEMPERATURE_ALARMS,
        ),
        "state.temperatureAlarmSetting" => temperature_alarm_setting_snapshot(attrs),
        "state.electricalProtection" => condition_snapshot(
            attrs,
            "electricalAlarmStates",
            "electricalAlarmSeverities",
            ELECTRICAL_ALARMS,
        ),
        "state.electricalProtectionSetting" => electrical_protection_setting_snapshot(attrs),
        "state.sirenSetting" => state_value(attrs.get("alarmOutput"), OUTPUTS)
            .and_then(|v| object(json!({"alarmOutput": v}))),
        "state.siren" => (|| {
            let state = state_value(attrs.get("sirenState"), &["on", "off"])?;
            let mode = state_value(attrs.get("sirenMode"), &["sound", "light", "soundAndLight"])?;
            object(json!({"mode": if state == "on" { mode } else { Value::Null }, "state": state}))
        })(),
        "state.securitySystem" => state_value(
            attrs.get("securitySystemState"),
            &[
                "disarmed",
                "arming",
                "armed",
                "armedHome",
                "armedAway",
                "armedNight",
                "armedVacation",
                "armedCustomBypass",
                "disarming",
                "pending",
                "triggered",
            ],
        )
        .and_then(|v| object(json!({"state": v}))),
        "data.alarmAttributes"
        | "data.temperatureAlarmAttributes"
        | "data.electricalProtectionAttributes"
        | "data.sirenAttributes"
        | "data.securitySystemAttributes" => discovery(model, attrs, cap, "$f1").unwrap(),
        cap if cap.starts_with("data.") => Err(anyhow!(
            "This data capability requires operation parameters"
        )),
        _ => Err(anyhow!("Unsupported alarm state capability")),
    })
}

fn siren_tones(attrs: &Map<String, Value>) -> Result<Vec<String>> {
    let values = attrs
        .get("availableSirenTones")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Siren tone catalog is unavailable"))?;
    let mut seen = BTreeSet::new();
    for value in values {
        let tone = value
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("Invalid siren tone"))?;
        ensure!(seen.insert(tone.to_owned()), "Ambiguous siren tone catalog");
    }
    ensure!(!seen.is_empty(), "Empty siren tone catalog");
    Ok(seen.into_iter().collect())
}

pub fn discovery(
    model: &str,
    attrs: &Map<String, Value>,
    cap: &str,
    alias: &str,
) -> Option<Result<Map<String, Value>>> {
    let supported = capabilities(model)?;
    if !supported.contains(&cap) {
        return Some(Err(anyhow!("Capability is not exposed by this model")));
    }
    Some((|| match model {
        DEVICE_ALARM_V1 => match cap {
            "data.alarmControlAttributes" => {
                ensure!(
                    ["reset", "acknowledge"].contains(&alias),
                    "Unsupported alarm operation"
                );
                object(json!({
                    "availableScopes": ["all", "selected"],
                    "selectableAlarms": GENERAL_CONDITIONS
                }))
            }
            "command.alarmControl" if alias != "$f1" => {
                ensure!(
                    ["reset", "acknowledge"].contains(&alias),
                    "Unsupported alarm operation"
                );
                object(json!({
                    "availableScopes": ["all", "selected"],
                    "selectableAlarms": GENERAL_CONDITIONS
                }))
            }
            "state.alarm"
            | "state.alarmSetting"
            | "command.alarmSetting"
            | "command.alarmControl"
            | "data.alarmAttributes" => object(json!({
                "alarms": GENERAL_CONDITIONS,
                "readableAlarms": GENERAL_CONDITIONS,
                "configurableAlarms": GENERAL_CONDITIONS,
                "supportedCommands": ["acknowledge", "reset"]
            })),
            "state.temperatureAlarm"
            | "state.temperatureAlarmSetting"
            | "command.temperatureAlarmSetting"
            | "data.temperatureAlarmAttributes" => object(json!({
                "supportedAlarms": TEMPERATURE_ALARMS,
                "readableAlarms": TEMPERATURE_ALARMS,
                "readableEnabledAlarms": true,
                "configurableAlarms": TEMPERATURE_ALARMS,
                "readableThresholds": TEMPERATURE_ALARMS,
                "writableThresholds": TEMPERATURE_ALARMS,
                "minThreshold": temperature(-40., "C"),
                "maxThreshold": temperature(120., "C")
            })),
            "data.electricalProtectionControlAttributes" => {
                ensure!(
                    ["reset", "acknowledge"].contains(&alias),
                    "Unsupported electrical protection operation"
                );
                object(json!({
                    "availableScopes": ["all", "selected"],
                    "selectableAlarms": ELECTRICAL_ALARMS
                }))
            }
            "command.electricalProtectionControl" if alias != "$f1" => {
                ensure!(
                    ["reset", "acknowledge"].contains(&alias),
                    "Unsupported electrical protection operation"
                );
                object(json!({
                    "availableScopes": ["all", "selected"],
                    "selectableAlarms": ELECTRICAL_ALARMS
                }))
            }
            "state.electricalProtection"
            | "state.electricalProtectionSetting"
            | "command.electricalProtectionSetting"
            | "command.electricalProtectionControl"
            | "data.electricalProtectionAttributes" => object(json!({
                "supportedAlarms": ELECTRICAL_ALARMS,
                "readableAlarms": ELECTRICAL_ALARMS,
                "configurableAlarms": ELECTRICAL_ALARMS,
                "supportedSettingStates": [
                    "enabledAlarms",
                    "overVoltageThreshold",
                    "overCurrentThreshold"
                ],
                "supportedSettings": ["overVoltageThreshold", "overCurrentThreshold"],
                "supportedCommands": ["acknowledge", "reset"]
            })),
            _ => Err(anyhow!("Unsupported alarm discovery capability")),
        },
        SIREN_V1 => {
            let tones = siren_tones(attrs)?;
            object(json!({
                "supportedStates": ["mode", "alarmOutput"],
                "supportedCommands": SIREN_COMMANDS,
                "supportedSettings": ["tone", "volume", "alarmOutput"],
                "reportableAlarmOutputs": OUTPUTS,
                "selectableAlarmOutputs": OUTPUTS,
                "availableTones": tones
            }))
        }
        SECURITY_SYSTEM_V1 => {
            if (cap == "command.securitySystemControl" && alias != "$f1")
                || cap == "data.securitySystemCommandAttributes"
            {
                ensure!(
                    SECURITY_COMMANDS.contains(&alias),
                    "Unsupported security operation"
                );
                return object(json!({"codeRequirement": "unsupported"}));
            }
            object(json!({"supportedCommands": SECURITY_COMMANDS}))
        }
        _ => unreachable!(),
    })())
}

pub fn observe(
    model: &str,
    attrs: &mut Map<String, Value>,
    cap: &str,
    payload: &Map<String, Value>,
) -> Option<Result<()>> {
    capabilities(model)?;
    Some((|| {
        let mut staged = attrs.clone();
        match cap {
            "state.alarm" => apply_condition_observation(
                &mut staged,
                payload,
                "alarmStates",
                "alarmSeverities",
                GENERAL_CONDITIONS,
            )?,
            "state.alarmSetting" => {
                ensure!(
                    payload.len() == 1 && payload.contains_key("enabledAlarms"),
                    "Expected only enabledAlarms"
                );
                let values = valid_list(payload.get("enabledAlarms"), GENERAL_CONDITIONS)?;
                staged.insert("enabledAlarms".into(), json!(values));
            }
            "state.temperatureAlarm" => apply_condition_observation(
                &mut staged,
                payload,
                "temperatureAlarmStates",
                "temperatureAlarmSeverities",
                TEMPERATURE_ALARMS,
            )?,
            "state.temperatureAlarmSetting" => {
                ensure!(!payload.is_empty(), "Empty temperature alarm setting");
                for (key, value) in payload {
                    if key == "enabledAlarms" {
                        let values = valid_list(Some(value), TEMPERATURE_ALARMS)?;
                        staged.insert("enabledTemperatureAlarms".into(), json!(values));
                    } else if let Some((alarm, _)) = TEMPERATURE_THRESHOLD_FIELDS
                        .iter()
                        .find(|(_, field)| *field == key.as_str())
                    {
                        let c = legacy_validation::celsius(value)?;
                        ensure!(
                            (-40.0 - 0.0001..=120.0 + 0.0001).contains(&c),
                            "Temperature threshold is outside bounds"
                        );
                        staged
                            .get_mut("temperatureThresholds")
                            .and_then(Value::as_object_mut)
                            .ok_or_else(|| anyhow!("Missing temperatureThresholds"))?
                            .insert((*alarm).into(), value.clone());
                    } else {
                        return Err(anyhow!("Unsupported temperature alarm setting field"));
                    }
                }
                temperature_alarm_setting_snapshot(&staged)?;
            }
            "state.electricalProtection" => apply_condition_observation(
                &mut staged,
                payload,
                "electricalAlarmStates",
                "electricalAlarmSeverities",
                ELECTRICAL_ALARMS,
            )?,
            "state.electricalProtectionSetting" => {
                ensure!(!payload.is_empty(), "Empty electrical protection setting");
                for (key, value) in payload {
                    if key == "enabledAlarms" {
                        let values = valid_list(Some(value), ELECTRICAL_ALARMS)?;
                        staged.insert("enabledElectricalAlarms".into(), json!(values));
                    } else if ELECTRICAL_THRESHOLD_FIELDS.contains(&key.as_str()) {
                        legacy_validation::number(value, 0.0, f64::MAX)?;
                        staged
                            .get_mut("electricalThresholds")
                            .and_then(Value::as_object_mut)
                            .ok_or_else(|| anyhow!("Missing electricalThresholds"))?
                            .insert(key.clone(), value.clone());
                    } else {
                        return Err(anyhow!("Unsupported electrical protection setting field"));
                    }
                }
                electrical_protection_setting_snapshot(&staged)?;
            }
            "state.sirenSetting" => {
                ensure!(payload.len() == 1, "Expected only alarmOutput");
                let v = state_value(payload.get("alarmOutput"), OUTPUTS)?;
                staged.insert("alarmOutput".into(), v);
            }
            "state.siren" => {
                staged.insert(
                    "sirenState".into(),
                    payload
                        .get("state")
                        .cloned()
                        .ok_or_else(|| anyhow!("Siren state is required"))?,
                );
                if let Some(mode) = payload.get("mode") {
                    staged.insert("sirenMode".into(), mode.clone());
                }
                state(model, &staged, cap).unwrap()?;
            }
            "state.securitySystem" => {
                staged.insert(
                    "securitySystemState".into(),
                    payload
                        .get("state")
                        .cloned()
                        .ok_or_else(|| anyhow!("Security state is required"))?,
                );
                state(model, &staged, cap).unwrap()?;
            }
            _ => return Err(anyhow!("Unsupported alarm observation")),
        }
        *attrs = staged;
        Ok(())
    })())
}

fn execute_alarm_control(
    attrs: &mut Map<String, Value>,
    req: &Map<String, Value>,
    states_key: &str,
    severities_key: &str,
    ack_key: &str,
    state_cap: &str,
    allowed: &[&str],
) -> Result<CommandOutcome> {
    let action = req.get("command").and_then(Value::as_str).unwrap_or("");
    ensure!(
        ["acknowledge", "reset"].contains(&action),
        "Unsupported alarm operation"
    );
    let selected = match req.get("scope").and_then(Value::as_str) {
        Some("all") => {
            ensure!(
                !req.contains_key("alarms"),
                "alarms is unavailable for all scope"
            );
            allowed.iter().map(|v| v.to_string()).collect::<Vec<_>>()
        }
        Some("selected") => {
            let values = valid_list(req.get("alarms"), allowed)?;
            ensure!(!values.is_empty(), "Selected alarm list is empty");
            values
        }
        _ => return Err(anyhow!("Alarm scope is required")),
    };
    if action == "reset" {
        let mut states = attrs[states_key]
            .as_object()
            .cloned()
            .ok_or_else(|| anyhow!("Alarm states are unavailable"))?;
        for name in selected {
            states.insert(name, json!("clear"));
        }
        let mut staged = attrs.clone();
        staged.insert(states_key.into(), json!(states));
        let snapshot = condition_snapshot(&staged, states_key, severities_key, allowed)?;
        *attrs = staged;
        Ok(CommandOutcome::with_event(state_cap, json!(snapshot)))
    } else {
        attrs.insert(ack_key.into(), json!(selected));
        Ok(CommandOutcome::no_response())
    }
}

pub fn command(
    model: &str,
    attrs: &mut Map<String, Value>,
    cap: &str,
    req: &Map<String, Value>,
) -> Option<Result<CommandOutcome>> {
    capabilities(model)?;
    Some((|| {
        let action = req.get("command").and_then(Value::as_str).unwrap_or("");
        match cap {
            "command.temperatureAlarmSetting" => {
                ensure!(!req.is_empty(), "Specify temperature alarm settings");
                ensure!(
                    req.contains_key("alarm") == req.contains_key("enabledState"),
                    "alarm and enabledState must be provided together"
                );
                let mut staged = attrs.clone();
                if let (Some(alarm), Some(enabled)) = (
                    req.get("alarm").and_then(Value::as_str),
                    req.get("enabledState").and_then(Value::as_str),
                ) {
                    toggle_alarm_enablement(
                        &mut staged,
                        "enabledTemperatureAlarms",
                        TEMPERATURE_ALARMS,
                        alarm,
                        enabled,
                    )?;
                } else if req.contains_key("alarm") || req.contains_key("enabledState") {
                    return Err(anyhow!("Invalid alarm enablement parameter"));
                }
                for (key, value) in req {
                    if matches!(key.as_str(), "alarm" | "enabledState") {
                        continue;
                    }
                    let Some((alarm, _)) = TEMPERATURE_THRESHOLD_FIELDS
                        .iter()
                        .find(|(_, field)| *field == key.as_str())
                    else {
                        return Err(anyhow!("Unsupported temperature alarm setting"));
                    };
                    let c = legacy_validation::celsius(value)?;
                    ensure!(
                        (-40.0 - 0.0001..=120.0 + 0.0001).contains(&c),
                        "Temperature threshold is outside bounds"
                    );
                    staged
                        .get_mut("temperatureThresholds")
                        .and_then(Value::as_object_mut)
                        .ok_or_else(|| anyhow!("Missing temperatureThresholds"))?
                        .insert((*alarm).into(), value.clone());
                }
                let snapshot = temperature_alarm_setting_snapshot(&staged)?;
                *attrs = staged;
                Ok(CommandOutcome::with_event(
                    "state.temperatureAlarmSetting",
                    json!(snapshot),
                ))
            }
            "command.electricalProtectionSetting" => {
                ensure!(!req.is_empty(), "Specify electrical protection settings");
                ensure!(
                    req.contains_key("alarm") == req.contains_key("enabledState"),
                    "alarm and enabledState must be provided together"
                );
                let mut staged = attrs.clone();
                if let (Some(alarm), Some(enabled)) = (
                    req.get("alarm").and_then(Value::as_str),
                    req.get("enabledState").and_then(Value::as_str),
                ) {
                    toggle_alarm_enablement(
                        &mut staged,
                        "enabledElectricalAlarms",
                        ELECTRICAL_ALARMS,
                        alarm,
                        enabled,
                    )?;
                } else if req.contains_key("alarm") || req.contains_key("enabledState") {
                    return Err(anyhow!("Invalid alarm enablement parameter"));
                }
                for (key, value) in req {
                    if matches!(key.as_str(), "alarm" | "enabledState") {
                        continue;
                    }
                    ensure!(
                        ELECTRICAL_THRESHOLD_FIELDS.contains(&key.as_str()),
                        "Unsupported electrical protection setting"
                    );
                    legacy_validation::number(value, 0.0, f64::MAX)?;
                    staged
                        .get_mut("electricalThresholds")
                        .and_then(Value::as_object_mut)
                        .ok_or_else(|| anyhow!("Missing electricalThresholds"))?
                        .insert(key.clone(), value.clone());
                }
                let snapshot = electrical_protection_setting_snapshot(&staged)?;
                *attrs = staged;
                Ok(CommandOutcome::with_event(
                    "state.electricalProtectionSetting",
                    json!(snapshot),
                ))
            }
            "command.alarmSetting" => {
                ensure!(
                    req.len() == 2 && req.contains_key("alarm") && req.contains_key("enabledState"),
                    "Specify alarm and enabledState"
                );
                let name = req
                    .get("alarm")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("Alarm condition is required"))?;
                let enabled = req
                    .get("enabledState")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("enabledState is required"))?;
                let values = toggle_alarm_enablement(
                    attrs,
                    "enabledAlarms",
                    GENERAL_CONDITIONS,
                    name,
                    enabled,
                )?;
                Ok(CommandOutcome::with_event(
                    "state.alarmSetting",
                    json!({"enabledAlarms": values}),
                ))
            }
            "command.alarmControl" => execute_alarm_control(
                attrs,
                req,
                "alarmStates",
                "alarmSeverities",
                "acknowledgedAlarms",
                "state.alarm",
                GENERAL_CONDITIONS,
            ),
            "command.electricalProtectionControl" => execute_alarm_control(
                attrs,
                req,
                "electricalAlarmStates",
                "electricalAlarmSeverities",
                "acknowledgedElectricalAlarms",
                "state.electricalProtection",
                ELECTRICAL_ALARMS,
            ),
            "command.sirenSetting" => {
                ensure!(
                    req.len() == 1 && req.get("alarmOutput").is_some_and(Value::is_string),
                    "Expected a saved alarm output"
                );
                observe(model, attrs, "state.sirenSetting", req).unwrap()?;
                Ok(CommandOutcome::with_event("state.sirenSetting", json!(req)))
            }
            "command.sirenControl" => {
                ensure!(
                    SIREN_COMMANDS.contains(&action),
                    "Unsupported siren command"
                );
                let audible = ["on", "sound", "soundAndLight"].contains(&action);
                ensure!(
                    audible || (!req.contains_key("tone") && !req.contains_key("volume")),
                    "This output command does not accept sound settings"
                );
                let mut staged = attrs.clone();
                if let Some(tone) = req.get("tone") {
                    ensure!(
                        tone.as_str().is_some_and(|value| siren_tones(attrs)
                            .is_ok_and(|tones| tones.iter().any(|tone| tone == value))),
                        "Unsupported siren tone"
                    );
                    staged.insert("sirenTone".into(), tone.clone());
                }
                if let Some(volume) = req.get("volume") {
                    ensure!(
                        volume
                            .as_f64()
                            .is_some_and(|v| v.is_finite() && (0.0..=100.0).contains(&v)),
                        "Invalid siren volume"
                    );
                    staged.insert("sirenVolume".into(), volume.clone());
                }
                staged.insert(
                    "sirenState".into(),
                    json!(if action == "off" { "off" } else { "on" }),
                );
                let mode = if ["sound", "light", "soundAndLight"].contains(&action) {
                    staged.insert("sirenActivationMode".into(), json!(action));
                    json!(action)
                } else if action == "on" {
                    let mode = state_value(
                        attrs.get("sirenActivationMode"),
                        &["sound", "light", "soundAndLight"],
                    )?;
                    ensure!(!mode.is_null(), "Siren activation mode is unavailable");
                    mode
                } else {
                    Value::Null
                };
                staged.insert("sirenMode".into(), mode);
                let snapshot = state(model, &staged, "state.siren").unwrap()?;
                *attrs = staged;
                Ok(CommandOutcome::with_event("state.siren", json!(snapshot)))
            }
            "command.securitySystemControl" => {
                ensure!(
                    !req.contains_key("code"),
                    "This security system does not accept an operation code"
                );
                ensure!(
                    SECURITY_COMMANDS.contains(&action),
                    "Unsupported security command"
                );
                let state = match action {
                    "armHome" => "armedHome",
                    "armAway" => "armedAway",
                    "armNight" => "armedNight",
                    "disarm" => "disarmed",
                    "trigger" => "triggered",
                    _ => unreachable!(),
                };
                attrs.insert("securitySystemState".into(), json!(state));
                Ok(CommandOutcome::with_event(
                    "state.securitySystem",
                    json!({"state": state}),
                ))
            }
            _ => Err(anyhow!("Unsupported alarm command capability")),
        }
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }
    #[test]
    fn models_have_distinct_complete_snapshots_without_detector_mode_aliases() {
        for model in [DEVICE_ALARM_V1, SIREN_V1, SECURITY_SYSTEM_V1] {
            let device = normalize_instance(DeviceInstance {
                id: model.into(),
                display_name: "Alarm fixture".into(),
                model_id: model.into(),
                attributes: Map::new(),
            })
            .unwrap();
            let snapshot = snapshot_device(&device, vec![]).unwrap();
            assert_eq!(snapshot.model_id, model);
            assert!(!snapshot
                .capability_data
                .contains_key("data.alarmControlAttributes"));
            assert!(!snapshot
                .capability_data
                .contains_key("data.electricalProtectionControlAttributes"));
            assert!(!snapshot
                .capability_data
                .contains_key("data.securitySystemCommandAttributes"));
            assert!(snapshot
                .capabilities
                .iter()
                .all(|c| !c.contains("availableModes")));
        }
        let detector = super::super::capabilities(SMOKE_CO_ALARM_V1).unwrap();
        assert!(!detector.contains(&"state.alarm".into()));
        assert!(!default_attributes(SMOKE_CO_ALARM_V1)
            .unwrap()
            .contains_key("alarmMode"));
    }

    #[test]
    fn compound_alarm_updates_reset_only_selected_conditions_and_keep_settings_separate() {
        let mut attrs = default_attributes(DEVICE_ALARM_V1).unwrap();
        apply_observed_payload(
            DEVICE_ALARM_V1,
            &mut attrs,
            "state.alarm",
            &request(json!({
                "state": "active",
                "alarms": [
                    {"alarm": "waterDrainFault", "state": "active", "severity": "critical"},
                    {"alarm": "doorFault", "state": "active", "severity": "warning"}
                ]
            })),
        )
        .unwrap();
        let outcome = handle_command(
            DEVICE_ALARM_V1,
            &mut attrs,
            "command.alarmControl",
            &request(
                json!({"command": "reset", "scope": "selected", "alarms": ["waterDrainFault"]}),
            ),
        )
        .unwrap();
        assert_eq!(outcome.events.len(), 1);
        assert_eq!(outcome.events[0].payload["state"], "active");
        assert_eq!(attrs["alarmStates"]["doorFault"], "active");
        assert_eq!(attrs["alarmStates"]["waterDrainFault"], "clear");
        handle_command(
            DEVICE_ALARM_V1,
            &mut attrs,
            "command.alarmSetting",
            &request(json!({"alarm": "doorFault", "enabledState": "disabled"})),
        )
        .unwrap();
        assert_eq!(
            project_state(DEVICE_ALARM_V1, &attrs, "state.alarmSetting").unwrap()["enabledAlarms"],
            json!(["waterDrainFault"])
        );
        assert_eq!(
            project_state(DEVICE_ALARM_V1, &attrs, "state.alarm").unwrap()["state"],
            "active"
        );
        let before = attrs["alarmStates"].clone();
        let acknowledged = handle_command(
            DEVICE_ALARM_V1,
            &mut attrs,
            "command.alarmControl",
            &request(json!({"command": "acknowledge", "scope": "all"})),
        )
        .unwrap();
        assert!(acknowledged.events.is_empty());
        assert_eq!(attrs["alarmStates"], before);
        handle_command(
            DEVICE_ALARM_V1,
            &mut attrs,
            "command.alarmControl",
            &request(json!({"command": "reset", "scope": "all"})),
        )
        .unwrap();
        assert_eq!(
            project_state(DEVICE_ALARM_V1, &attrs, "state.alarm").unwrap()["state"],
            "clear"
        );
    }

    #[test]
    fn electrical_protection_is_independent_from_general_and_temperature_alarms() {
        let mut attrs = default_attributes(DEVICE_ALARM_V1).unwrap();
        apply_observed_payload(
            DEVICE_ALARM_V1,
            &mut attrs,
            "state.electricalProtection",
            &request(json!({
                "state": "active",
                "alarms": [
                    {"alarm": "overVoltage", "state": "active", "severity": "critical"},
                    {"alarm": "overCurrent", "state": "clear"}
                ]
            })),
        )
        .unwrap();
        assert_eq!(
            project_state(DEVICE_ALARM_V1, &attrs, "state.alarm").unwrap()["state"],
            "clear"
        );
        handle_command(
            DEVICE_ALARM_V1,
            &mut attrs,
            "command.electricalProtectionSetting",
            &request(json!({
                "overVoltageThreshold": 245.5,
                "alarm": "overCurrent",
                "enabledState": "disabled"
            })),
        )
        .unwrap();
        let setting =
            project_state(DEVICE_ALARM_V1, &attrs, "state.electricalProtectionSetting").unwrap();
        assert_eq!(setting["overVoltageThreshold"], 245.5);
        assert_eq!(setting["enabledAlarms"], json!(["overVoltage"]));
        handle_command(
            DEVICE_ALARM_V1,
            &mut attrs,
            "command.electricalProtectionControl",
            &request(json!({"command": "reset", "scope": "selected", "alarms": ["overVoltage"]})),
        )
        .unwrap();
        assert_eq!(
            project_state(DEVICE_ALARM_V1, &attrs, "state.electricalProtection").unwrap()["state"],
            "clear"
        );
    }

    #[test]
    fn malformed_partial_unknown_and_duplicate_snapshots_do_not_silently_clear_alarms() {
        let mut attrs = default_attributes(DEVICE_ALARM_V1).unwrap();
        for snapshot in [
            json!({"state":"clear","alarms":[{"alarm":"waterDrainFault","state":"active"},{"alarm":"doorFault","state":"clear"}]}),
            json!({"state":"clear","alarms":[{"alarm":"waterDrainFault","state":"clear"}]}),
            json!({"state":"clear","alarms":[{"alarm":"waterDrainFault","state":"clear"},{"alarm":"waterDrainFault","state":"clear"}]}),
            json!({"state":"clear","alarms":[{"alarm":"waterDrainFault","state":"clear","severity":"fatal"},{"alarm":"doorFault","state":"clear"}]}),
        ] {
            let before = attrs.clone();
            assert!(apply_observed_payload(
                DEVICE_ALARM_V1,
                &mut attrs,
                "state.alarm",
                &request(snapshot)
            )
            .is_err());
            assert_eq!(attrs, before);
        }
        for (a, b, overall) in [
            (Value::Null, json!("clear"), Value::Null),
            (Value::Null, json!("active"), json!("active")),
            (json!("clear"), json!("clear"), json!("clear")),
        ] {
            apply_observed_payload(
                DEVICE_ALARM_V1,
                &mut attrs,
                "state.alarm",
                &request(json!({
                    "state": overall,
                    "alarms": [
                        {"alarm": "waterDrainFault", "state": a},
                        {"alarm": "doorFault", "state": b}
                    ]
                })),
            )
            .unwrap();
            assert_eq!(
                project_state(DEVICE_ALARM_V1, &attrs, "state.alarm").unwrap()["state"],
                overall
            );
        }
        for req in [
            json!({"command":"reset","scope":"all","alarms":[]}),
            json!({"command":"reset","scope":"selected","alarms":[]}),
            json!({"command":"reset","scope":"selected","alarms":["doorFault","doorFault"]}),
            json!({"command":"reset","scope":"selected","alarms":["notSupported"]}),
        ] {
            let before = attrs.clone();
            assert!(handle_command(
                DEVICE_ALARM_V1,
                &mut attrs,
                "command.alarmControl",
                &request(req)
            )
            .is_err());
            assert_eq!(attrs, before);
        }
    }

    #[test]
    fn siren_activation_and_security_arming_have_independent_native_effects() {
        let mut siren = default_attributes(SIREN_V1).unwrap();
        let mut system = default_attributes(SECURITY_SYSTEM_V1).unwrap();
        handle_command(
            SIREN_V1,
            &mut siren,
            "command.sirenControl",
            &request(json!({"command":"soundAndLight","tone":"warning","volume":42.5})),
        )
        .unwrap();
        assert_eq!(siren["sirenVolume"], 42.5);
        assert_eq!(
            project_state(SIREN_V1, &siren, "state.siren").unwrap(),
            request(json!({"state":"on","mode":"soundAndLight"}))
        );
        handle_command(
            SECURITY_SYSTEM_V1,
            &mut system,
            "command.securitySystemControl",
            &request(json!({"command":"armAway"})),
        )
        .unwrap();
        assert_eq!(system["securitySystemState"], "armedAway");
        assert_eq!(siren["sirenState"], "on");
        for req in [
            json!({"command":"off","tone":"warning"}),
            json!({"command":"light","volume":50}),
            json!({"command":"on","volume":100.1}),
            json!({"command":"on","tone":"missing"}),
        ] {
            let before = siren.clone();
            assert!(
                handle_command(SIREN_V1, &mut siren, "command.sirenControl", &request(req))
                    .is_err()
            );
            assert_eq!(siren, before);
        }
        let before = system.clone();
        assert!(handle_command(
            SECURITY_SYSTEM_V1,
            &mut system,
            "command.securitySystemControl",
            &request(json!({"command":"arm"}))
        )
        .is_err());
        assert_eq!(system, before);
        assert!(handle_command(
            SECURITY_SYSTEM_V1,
            &mut system,
            "command.sirenControl",
            &request(json!({"command":"on"}))
        )
        .is_err());
        assert_eq!(system, before);
        assert_eq!(
            project_discovery(
                DEVICE_ALARM_V1,
                &default_attributes(DEVICE_ALARM_V1).unwrap(),
                "command.alarmControl",
                "reset"
            )
            .unwrap()["availableScopes"],
            json!(["all", "selected"])
        );
        assert_eq!(
            project_discovery(
                SECURITY_SYSTEM_V1,
                &system,
                "command.securitySystemControl",
                "armAway"
            )
            .unwrap()["codeRequirement"],
            "unsupported"
        );
    }

    #[test]
    fn discovery_and_direct_reads_reject_invalid_tone_catalogs_and_wrong_model_capabilities() {
        let mut attrs = default_attributes(SIREN_V1).unwrap();
        assert_eq!(
            project_state(SIREN_V1, &attrs, "data.sirenAttributes").unwrap(),
            project_discovery(SIREN_V1, &attrs, "state.siren", "$f1").unwrap()
        );
        assert!(project_discovery(SIREN_V1, &attrs, "state.securitySystem", "$f1").is_err());
        assert!(project_state(SIREN_V1, &attrs, "state.alarm").is_err());
        for invalid in [
            Value::Null,
            json!([]),
            json!(["alarm", "alarm"]),
            json!([true]),
            json!([""]),
        ] {
            attrs.insert("availableSirenTones".into(), invalid);
            assert!(project_discovery(SIREN_V1, &attrs, "state.siren", "$f1").is_err());
            let before = attrs.clone();
            assert!(handle_command(
                SIREN_V1,
                &mut attrs,
                "command.sirenControl",
                &request(json!({"command":"sound","tone":"alarm"}))
            )
            .is_err());
            assert_eq!(attrs, before);
        }
    }

    #[test]
    fn explicit_unknown_output_mode_replaces_observation_without_changing_activation_behavior() {
        let mut attrs = default_attributes(SIREN_V1).unwrap();
        handle_command(
            SIREN_V1,
            &mut attrs,
            "command.sirenControl",
            &request(json!({"command":"light"})),
        )
        .unwrap();
        for mode in [Value::Null, json!("sound"), Value::Null] {
            apply_observed_payload(
                SIREN_V1,
                &mut attrs,
                "state.siren",
                &request(json!({"state":"on","mode":mode})),
            )
            .unwrap();
            assert_eq!(
                project_state(SIREN_V1, &attrs, "state.siren").unwrap()["mode"],
                mode
            );
            assert_eq!(attrs["sirenActivationMode"], "light");
        }
        apply_observed_payload(
            SIREN_V1,
            &mut attrs,
            "state.siren",
            &request(json!({"state":"off","mode":null})),
        )
        .unwrap();
        assert_eq!(
            project_state(SIREN_V1, &attrs, "state.siren").unwrap(),
            request(json!({"state":"off","mode":null}))
        );
        let activated = handle_command(
            SIREN_V1,
            &mut attrs,
            "command.sirenControl",
            &request(json!({"command":"on"})),
        )
        .unwrap();
        assert_eq!(
            activated.events[0].payload,
            json!({"state":"on","mode":"light"})
        );
        for bad in [json!("unknown"), json!(7), json!({})] {
            let before = attrs.clone();
            assert!(apply_observed_payload(
                SIREN_V1,
                &mut attrs,
                "state.siren",
                &request(json!({"state":"on","mode":bad}))
            )
            .is_err());
            assert_eq!(attrs, before);
        }
        handle_command(
            SIREN_V1,
            &mut attrs,
            "command.sirenControl",
            &request(json!({"command":"off"})),
        )
        .unwrap();
        assert_eq!(attrs["sirenMode"], Value::Null);
        assert_eq!(attrs["sirenActivationMode"], "light");
    }
}
