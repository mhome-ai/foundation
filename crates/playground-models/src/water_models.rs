//! Independent water-system units; command acceptance is separate from measured feedback.
use super::*;
use anyhow::bail;
pub const VALVE_V1: &str = "playground.water.valve.v1";
pub const PUMP_V1: &str = "playground.water.pump.v1";
pub const WATER_TANK_V1: &str = "playground.water.tank.v1";
pub const WATER_HEATER_V1: &str = "playground.water.heater.v1";
pub fn supported(m: &str) -> bool {
    [VALVE_V1, PUMP_V1, WATER_TANK_V1, WATER_HEATER_V1].contains(&m)
}
pub fn capabilities(m: &str) -> Vec<String> {
    let c: &[&str] = match m {
        VALVE_V1 => &[
            "state.valve",
            "state.valveSetting",
            "data.valveAttributes",
            "command.setValve",
            "command.valveSetting",
        ],
        PUMP_V1 => &[
            "state.pump",
            "state.pumpSetting",
            "data.pumpAttributes",
            "command.pumpSetting",
        ],
        WATER_TANK_V1 => &["state.waterTank", "data.waterTankAttributes"],
        _ => &[
            "state.waterHeater",
            "state.waterHeaterSetting",
            "data.waterHeaterAttributes",
            "command.waterHeaterSetting",
            "command.waterHeaterControl",
        ],
    };
    c.iter().map(|s| s.to_string()).collect()
}
pub fn defaults(m: &str) -> Map<String, Value> {
    object_map(match m {
 VALVE_V1=>json!({"online":true,"state":"closed","position":0,"faults":[],"defaultOpening":100,"targetPosition":null}),
 PUMP_V1=>json!({"online":true,"state":"stopped","speed":0,"effectiveOperationMode":"normal","effectiveControlMode":"constantPressure","operationMode":"normal","controlMode":"constantPressure","level":50}),
 WATER_TANK_V1=>json!({"online":true,"level":75,"state":"normal","installed":true,"purpose":"supply"}),
 _=>json!({"online":true,"temperature":temperature(45.0,"C"),"heatingState":"idle","boostState":"inactive","hotWaterPercentage":70,"mode":"auto","targetTemperature":temperature(55.0,"C"),"awayState":"disabled"})}).unwrap()
}
fn metadata(m: &str, a: &Map<String, Value>) -> Result<Value> {
    Ok(match m {
        VALVE_V1 => {
            json!({
                "supportedCommands": ["open", "close", "stop"],
                "supportedStates": ["position", "faults", "defaultOpening"],
                "supportedSettings": ["position", "defaultOpening"],
                "selectableDefaultOpenings": [25,50,75,100]
            })
        }
        PUMP_V1 => {
            json!({"supportedStates":["state","speed","effectiveOperationMode","effectiveControlMode","operationMode","controlMode","level"],"supportedSettings":["operationMode","controlMode","level"],"operatingStates":["running","stopped"],"reportableOperationModes":["normal","minimum","maximum","local"],"selectableOperationModes":["normal","minimum","maximum"],"reportableControlModes":["constantPressure","constantSpeed","auto"],"selectableControlModes":["constantPressure","constantSpeed","auto"]})
        }
        WATER_TANK_V1 => {
            let purpose = value_attr(a, "purpose")?;
            choice(&purpose, &json!(["supply", "collection"]))?;
            json!({"supportedStates":["level","state","installed"],"purpose":purpose})
        }
        _ => {
            json!({"supportedStates":["temperature","heatingState","boostState","hotWaterPercentage","mode","targetTemperature","awayState"],"supportedSettings":["mode","targetTemperature","awayState"],"supportedCommands":["startBoost","cancelBoost"],"availableModes":["off","auto","eco"],"minTargetTemperature":temperature(10.0,"C"),"maxTargetTemperature":temperature(80.0,"C"),"boostDurationRequirement":"unsupported","canSetBoostTargetTemperature":true,"minBoostTargetTemperature":temperature(10.0,"C"),"maxBoostTargetTemperature":temperature(80.0,"C"),"tankCapacity":150})
        }
    })
}
pub fn discovery(m: &str, a: &Map<String, Value>, cap: &str) -> Result<Map<String, Value>> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap),
        "Unsupported water-system capability"
    );
    object_map(metadata(m, a)?)
}
pub fn state(m: &str, a: &Map<String, Value>, cap: &str) -> Result<Map<String, Value>> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap),
        "Unsupported water-system capability"
    );
    if cap.starts_with("data.") {
        return discovery(m, a, cap);
    };
    let fields: &[&str] = match cap {
        "state.valveSetting" => &["defaultOpening"],
        "state.valve" => &["state", "position", "faults"],
        "state.pump" => &[
            "state",
            "speed",
            "effectiveOperationMode",
            "effectiveControlMode",
        ],
        "state.pumpSetting" => &["operationMode", "controlMode", "level"],
        "state.waterTank" => &["level", "state", "installed"],
        "state.waterHeater" => &[
            "temperature",
            "heatingState",
            "boostState",
            "hotWaterPercentage",
        ],
        "state.waterHeaterSetting" => &["mode", "targetTemperature", "awayState"],
        _ => bail!("Not a readable water state"),
    };
    let result: Map<String, Value> = fields
        .iter()
        .map(|k| Ok((k.to_string(), value_attr(a, k)?)))
        .collect::<Result<_>>()?;
    validate_feedback(m, &metadata(m, a)?, &result)?;
    Ok(result)
}
fn number(v: &Value, min: f64, max: f64) -> Result<f64> {
    v.as_f64()
        .filter(|n| n.is_finite() && *n >= min && *n <= max)
        .ok_or_else(|| anyhow!("Number is outside the supported range"))
}
fn celsius(v: &Value) -> Result<f64> {
    let n = v["value"]
        .as_f64()
        .ok_or_else(|| anyhow!("Invalid temperature"))?;
    let c = match v["unit"].as_str() {
        Some("C") => n,
        Some("F") => (n - 32.0) * 5.0 / 9.0,
        _ => bail!("Invalid temperature unit"),
    };
    ensure!(
        v["_type"] == "Temperature" && c.is_finite(),
        "Invalid temperature"
    );
    Ok(c)
}
fn target(v: &Value) -> Result<()> {
    let c = celsius(v)?;
    ensure!(
        (10.0 - 0.0001..=80.0 + 0.0001).contains(&c),
        "Target temperature is outside the supported range"
    );
    Ok(())
}

fn choice(v: &Value, choices: &Value) -> Result<()> {
    ensure!(
        v.is_string() && choices.as_array().is_some_and(|a| a.contains(v)),
        "Unsupported selection"
    );
    Ok(())
}
pub fn command(
    m: &str,
    a: &mut Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap),
        "Unsupported water command"
    );
    let mut next = a.clone();
    let meta = metadata(m, a)?;
    let report = match cap {
        "command.valveSetting" => {
            ensure!(r.len() == 1, "Only defaultOpening is supported");
            let opening = required_number(r, "defaultOpening")?;
            ensure!(opening.fract() == 0.0, "Invalid default opening");
            next.insert("defaultOpening".into(), json!(opening as u64));
            "state.valveSetting"
        }
        "command.setValve" => {
            ensure!(r.len() == 1, "Select one valve target or action");
            if let Some(p) = r.get("position") {
                number(p, 0.0, 100.0)?;
                next.insert("targetPosition".into(), p.clone());
                next.insert("state".into(), json!("moving"));
            } else {
                let action = required_string(r, "command")?;
                choice(&json!(action), &meta["supportedCommands"])?;
                next.insert(
                    "targetPosition".into(),
                    match action.as_str() {
                        "open" => value_attr(a, "defaultOpening")?,
                        "close" => json!(0),
                        _ => Value::Null,
                    },
                );
                let state = match action.as_str() {
                    "open" => json!("opening"),
                    "close" => json!("closing"),
                    _ => match a["position"].as_f64() {
                        Some(0.0) => json!("closed"),
                        Some(_) => json!("open"),
                        None => Value::Null,
                    },
                };
                next.insert("state".into(), json!(state));
            }
            "state.valve"
        }
        "command.pumpSetting" => {
            ensure!(!r.is_empty(), "Specify pump settings");
            for (k, v) in r {
                match k.as_str() {
                    "operationMode" => choice(v, &meta["selectableOperationModes"])?,
                    "controlMode" => choice(v, &meta["selectableControlModes"])?,
                    "level" => {
                        number(v, 0.0, 100.0)?;
                    }
                    _ => bail!("Unsupported pump setting"),
                };
                next.insert(k.clone(), v.clone());
            }
            "state.pumpSetting"
        }
        "command.waterHeaterSetting" => {
            ensure!(!r.is_empty(), "Specify heating settings");
            for (k, v) in r {
                match k.as_str() {
                    "mode" => choice(v, &meta["availableModes"])?,
                    "targetTemperature" => {
                        ensure!(
                            a["boostState"] != "active",
                            "Cancel the temporary boost before changing its normal target"
                        );
                        target(v)?;
                    }
                    "awayState" => choice(v, &json!(["enabled", "disabled"]))?,
                    _ => bail!("Unsupported heating setting"),
                };
                next.insert(k.clone(), v.clone());
            }
            "state.waterHeaterSetting"
        }
        "command.waterHeaterControl" => {
            let action = required_string(r, "command")?;
            choice(&json!(action), &meta["supportedCommands"])?;
            ensure!(
                r.keys().all(|k| k == "command"
                    || (action == "startBoost" && k == "temporaryTargetTemperature")),
                "Unsupported boost parameter"
            );
            if action == "startBoost" {
                if let Some(t) = r.get("temporaryTargetTemperature") {
                    target(t)?;
                    if a["boostState"] != "active" {
                        next.insert(
                            "savedTargetTemperature".into(),
                            a["targetTemperature"].clone(),
                        );
                    }
                    next.insert("targetTemperature".into(), t.clone());
                }
                next.insert("boostState".into(), json!("active"));
            } else {
                next.insert("boostState".into(), json!("inactive"));
                if let Some(t) = next.remove("savedTargetTemperature") {
                    next.insert("targetTemperature".into(), t);
                }
            }
            "state.waterHeater"
        }
        _ => bail!("Unsupported water-system command"),
    };
    let response = state(m, &next, report)?;
    let settings_changed = cap == "command.waterHeaterControl"
        && next.get("targetTemperature") != a.get("targetTemperature");
    let mut outcome = CommandOutcome::with_event(report, json!(response));
    if settings_changed {
        outcome.events.push(CommandEvent {
            capability: "state.waterHeaterSetting".into(),
            payload: json!(state(m, &next, "state.waterHeaterSetting")?),
        });
    }
    *a = next;
    Ok(outcome)
}
pub fn observe(
    m: &str,
    a: &mut Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<()> {
    let current = state(m, a, cap)?;
    ensure!(
        cap.starts_with("state.") && !r.is_empty() && r.keys().all(|k| current.contains_key(k)),
        "Invalid water observation fields"
    );
    let mut next = a.clone();
    for (k, v) in r {
        next.insert(k.clone(), v.clone());
    }
    // An externally observed boost completion also ends the saved-target lifetime.
    if m == WATER_HEATER_V1 && r.get("boostState").is_some_and(|v| v == "inactive") {
        if let Some(saved) = next.remove("savedTargetTemperature") {
            next.insert("targetTemperature".into(), saved);
        }
    }
    state(m, &next, cap)?;
    *a = next;
    Ok(())
}
fn validate_feedback(m: &str, meta: &Value, r: &Map<String, Value>) -> Result<()> {
    for (k, v) in r {
        if k == "defaultOpening" {
            ensure!(
                v.as_f64().is_some_and(|x| meta["selectableDefaultOpenings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n.as_f64() == Some(x))),
                "Invalid valve default"
            );
            continue;
        }
        ensure!(k != "faults" || v.is_array(), "Faults must be an array");
        if !v.is_null() {
            match k.as_str() {
                "level" | "position" | "hotWaterPercentage" => {
                    number(v, 0.0, 100.0)?;
                }
                "speed" => {
                    number(v, 0.0, f64::MAX)?;
                }
                "installed" => ensure!(v.is_boolean(), "Invalid installed reading"),
                "temperature" | "targetTemperature" => {
                    celsius(v)?;
                }
                "state" => choice(
                    v,
                    &match m {
                        VALVE_V1 => json!(["open", "closed", "opening", "closing", "moving"]),
                        PUMP_V1 => json!(["running", "stopped"]),
                        _ => json!(["normal", "warning", "critical"]),
                    },
                )?,
                "faults" => ensure!(
                    v.as_array().is_some_and(|a| a.iter().all(|v| json!([
                        "general",
                        "blocked",
                        "leaking",
                        "notConnected",
                        "shortCircuit",
                        "overCurrent"
                    ])
                    .as_array()
                    .unwrap()
                    .contains(v))),
                    "Invalid valve faults"
                ),
                "effectiveOperationMode" | "operationMode" => {
                    choice(v, &meta["reportableOperationModes"])?
                }
                "effectiveControlMode" | "controlMode" => {
                    choice(v, &meta["reportableControlModes"])?
                }
                "heatingState" => choice(v, &json!(["heating", "idle"]))?,
                "boostState" => choice(v, &json!(["active", "inactive"]))?,
                "mode" => ensure!(
                    v.as_str().is_some_and(|s| !s.is_empty()),
                    "Invalid reported mode"
                ),
                "awayState" => choice(v, &json!(["enabled", "disabled"]))?,
                _ => bail!("Unsupported observation"),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valve_discovery_only_exposes_simulated_controls_and_feedback() {
        let attrs = defaults(VALVE_V1);
        let mut observed = state(VALVE_V1, &attrs, "state.valve").unwrap();
        observed.extend(state(VALVE_V1, &attrs, "state.valveSetting").unwrap());
        let facts = discovery(VALVE_V1, &attrs, "data.valveAttributes").unwrap();
        assert_eq!(
            facts["supportedStates"],
            json!(["position", "faults", "defaultOpening"])
        );
        assert_eq!(
            facts["supportedSettings"],
            json!(["position", "defaultOpening"])
        );
        for field in facts["supportedStates"].as_array().unwrap() {
            assert!(observed.contains_key(field.as_str().unwrap()));
        }
        assert_eq!(facts["selectableDefaultOpenings"], json!([25, 50, 75, 100]));
        assert!(capabilities(VALVE_V1).contains(&"command.valveSetting".into()));
    }

    #[test]
    fn commands_preserve_measured_feedback_and_reject_partial_changes() {
        let mut valve = defaults(VALVE_V1);
        command(
            VALVE_V1,
            &mut valve,
            "command.setValve",
            json!({"position":42.5}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(valve["position"], 0);
        assert_eq!(valve["targetPosition"], 42.5);
        let mut pump = defaults(PUMP_V1);
        let before = pump.clone();
        assert!(command(
            PUMP_V1,
            &mut pump,
            "command.pumpSetting",
            json!({"level":40,"controlMode":"invalid"})
                .as_object()
                .unwrap()
        )
        .is_err());
        assert_eq!(pump, before);
        command(
            PUMP_V1,
            &mut pump,
            "command.pumpSetting",
            json!({"level":30.5}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(pump["speed"], 0);
        let mut heater = defaults(WATER_HEATER_V1);
        command(
            WATER_HEATER_V1,
            &mut heater,
            "command.waterHeaterControl",
            json!({"command":"startBoost","temporaryTargetTemperature":temperature(70.0,"C")})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(heater["heatingState"], "idle");
        command(
            WATER_HEATER_V1,
            &mut heater,
            "command.waterHeaterControl",
            json!({"command":"cancelBoost"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(heater["targetTemperature"], temperature(55.0, "C"));
    }
}
