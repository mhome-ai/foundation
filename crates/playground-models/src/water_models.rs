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
 VALVE_V1=>json!({"online":true,"state":"closed","position":0,"faults":[],"defaultOpening":100,"targetPosition":null,"targetState":null,"timeUntilAutoClose":null}),
 PUMP_V1=>json!({"online":true,"state":"stopped","speed":0,"totalRunTime":{"_type":"Duration","unit":"sec","value":0},"errors":[],"effectiveOperationMode":"normal","effectiveControlMode":"constantPressure","operationMode":"normal","controlMode":"constantPressure","level":50}),
 WATER_TANK_V1=>json!({"online":true,"level":75,"state":"normal","installed":true,"purpose":"supply"}),
 _=>json!({"online":true,"temperature":temperature(45.0,"C"),"heatingState":"idle","boostState":"inactive","hotWaterPercentage":70,"estimatedHeatRequired":null,"mode":"auto","targetTemperature":temperature(55.0,"C"),"awayState":"disabled"})}).unwrap()
}
fn metadata(m: &str, a: &Map<String, Value>) -> Result<Value> {
    Ok(match m {
        VALVE_V1 => {
            json!({
                "supportedCommands": ["open", "close", "stop"],
                "supportedStates": ["position", "targetState", "targetPosition", "timeUntilAutoClose", "faults", "defaultOpening"],
                "supportedSettings": ["position", "defaultOpening"],
                "reportableTargetStates": ["open", "closed"],
                "selectableDefaultOpenings": [25,50,75,100]
            })
        }
        PUMP_V1 => {
            json!({"supportedStates":["state","speed","totalRunTime","errors","effectiveOperationMode","effectiveControlMode","operationMode","controlMode","level"],"supportedSettings":["operationMode","controlMode","level"],"reportableErrors":["equipmentFault","supplyFault"],"operatingStates":["running","stopped"],"reportableOperationModes":["normal","minimum","maximum","local"],"selectableOperationModes":["normal","minimum","maximum"],"reportableControlModes":["constantPressure","constantSpeed","auto"],"selectableControlModes":["constantPressure","constantSpeed","auto"]})
        }
        WATER_TANK_V1 => {
            let purpose = value_attr(a, "purpose")?;
            choice(&purpose, &json!(["supply", "collection"]))?;
            json!({"supportedStates":["level","state","installed"],"purpose":purpose})
        }
        _ => {
            json!({"supportedStates":["temperature","heatingState","boostState","hotWaterPercentage","estimatedHeatRequired","mode","targetTemperature","awayState"],"supportedSettings":["mode","targetTemperature","awayState"],"supportedCommands":["startBoost","cancelBoost"],"availableModes":["off","auto","eco"],"minTargetTemperature":temperature(10.0,"C"),"maxTargetTemperature":temperature(80.0,"C"),"boostDurationRequirement":"unsupported","canSetBoostTargetTemperature":true,"minBoostTargetTemperature":temperature(10.0,"C"),"maxBoostTargetTemperature":temperature(80.0,"C"),"tankCapacity":150})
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
        "state.valve" => &[
            "state",
            "position",
            "targetState",
            "targetPosition",
            "timeUntilAutoClose",
            "faults",
        ],
        "state.pump" => &[
            "state",
            "speed",
            "totalRunTime",
            "errors",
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
            "estimatedHeatRequired",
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
            let target =
                next["targetPosition"]
                    .as_f64()
                    .map(|n| if n == 0.0 { "closed" } else { "open" });
            next.insert("targetState".into(), json!(target));
            next.insert("timeUntilAutoClose".into(), Value::Null);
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
    let settings_changed = cap == "command.waterHeaterControl"
        && next.get("targetTemperature") != a.get("targetTemperature");
    if m == WATER_HEATER_V1 && next.get("targetTemperature") != a.get("targetTemperature") {
        next.insert("estimatedHeatRequired".into(), Value::Null);
    }
    let response = state(m, &next, report)?;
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
    if m == VALVE_V1
        && matches!(
            r.get("state").and_then(Value::as_str),
            Some("open" | "closed")
        )
    {
        for field in ["targetState", "targetPosition"] {
            if !r.contains_key(field) {
                next.insert(field.into(), Value::Null);
            }
        }
        if r["state"] == "closed" && !r.contains_key("timeUntilAutoClose") {
            next.insert("timeUntilAutoClose".into(), Value::Null);
        }
    }
    // An externally observed boost completion also ends the saved-target lifetime.
    if m == WATER_HEATER_V1 && r.get("boostState").is_some_and(|v| v == "inactive") {
        if let Some(saved) = next.remove("savedTargetTemperature") {
            next.insert("targetTemperature".into(), saved);
        }
    }
    if m == WATER_HEATER_V1
        && !r.contains_key("estimatedHeatRequired")
        && (next.get("temperature") != a.get("temperature")
            || next.get("hotWaterPercentage") != a.get("hotWaterPercentage")
            || next.get("targetTemperature") != a.get("targetTemperature"))
    {
        next.insert("estimatedHeatRequired".into(), Value::Null);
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
        if k == "errors" {
            let errors = v.as_array().ok_or_else(|| anyhow!("Invalid pump faults"))?;
            for (i, error) in errors.iter().enumerate() {
                choice(error, &meta["reportableErrors"])?;
                ensure!(!errors[..i].contains(error), "Duplicate pump fault");
            }
            continue;
        }
        ensure!(k != "faults" || v.is_array(), "Faults must be an array");
        if !v.is_null() {
            match k.as_str() {
                "level" | "position" | "targetPosition" | "hotWaterPercentage" => {
                    number(v, 0.0, 100.0)?;
                }
                "targetState" => choice(v, &meta["reportableTargetStates"])?,
                "totalRunTime" | "timeUntilAutoClose" => observed_duration(v)?,
                "estimatedHeatRequired" | "speed" => {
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
            json!([
                "position",
                "targetState",
                "targetPosition",
                "timeUntilAutoClose",
                "faults",
                "defaultOpening"
            ])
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
    fn water_feedback_is_discovered_observed_and_validated_atomically() {
        for (model, cap, data, good, bad) in [
            (
                VALVE_V1,
                "state.valve",
                "data.valveAttributes",
                json!({"targetPosition":40, "targetState":"open", "timeUntilAutoClose":{"_type":"Duration","unit":"sec","value":30}}),
                vec![
                    json!({"targetPosition":101}),
                    json!({"targetState":"moving"}),
                    json!({"timeUntilAutoClose":30}),
                ],
            ),
            (
                PUMP_V1,
                "state.pump",
                "data.pumpAttributes",
                json!({"errors":["equipmentFault","supplyFault"],"totalRunTime":{"_type":"Duration","value":80,"unit":"hour"}}),
                vec![
                    json!({"speed":200,"errors":["other"]}),
                    json!({"errors":null}),
                    json!({"errors":["equipmentFault","equipmentFault"]}),
                    json!({"totalRunTime":{"_type":"Duration","unit":"sec","value":-1}}),
                ],
            ),
            (
                WATER_HEATER_V1,
                "state.waterHeater",
                "data.waterHeaterAttributes",
                json!({"estimatedHeatRequired":2.35}),
                vec![
                    json!({"estimatedHeatRequired":-0.001}),
                    json!({"estimatedHeatRequired":"1"}),
                ],
            ),
        ] {
            let mut attrs = defaults(model);
            let catalog = discovery(model, &attrs, data).unwrap();
            observe(model, &mut attrs, cap, good.as_object().unwrap()).unwrap();
            let snapshot = state(model, &attrs, cap).unwrap();
            for (name, value) in good.as_object().unwrap() {
                assert!(catalog["supportedStates"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(name)));
                assert_eq!(snapshot[name], *value);
            }
            let before = attrs.clone();
            for invalid in bad {
                assert!(observe(model, &mut attrs, cap, invalid.as_object().unwrap()).is_err());
                assert_eq!(attrs, before);
            }
        }
    }

    #[test]
    fn valve_target_is_separate_from_position_and_cleared_on_completion_or_stop() {
        let mut a = defaults(VALVE_V1);
        for (req, expected) in [
            (json!({"command":"open"}), json!("open")),
            (json!({"position":0}), json!("closed")),
            (json!({"command":"stop"}), Value::Null),
        ] {
            command(
                VALVE_V1,
                &mut a,
                "command.setValve",
                req.as_object().unwrap(),
            )
            .unwrap();
            assert_eq!(a["targetState"], expected);
            assert_eq!(a["position"], 0);
        }
        command(
            VALVE_V1,
            &mut a,
            "command.setValve",
            json!({"position":70}).as_object().unwrap(),
        )
        .unwrap();
        observe(
            VALVE_V1,
            &mut a,
            "state.valve",
            json!({"state":"open","position":70}).as_object().unwrap(),
        )
        .unwrap();
        assert!(a["targetState"].is_null() && a["targetPosition"].is_null());
    }

    #[test]
    fn boost_and_temperature_changes_invalidate_only_stale_estimates() {
        let mut a = defaults(WATER_HEATER_V1);
        let observe_heat = |a: &mut Map<String, Value>, v: Value| {
            observe(
                WATER_HEATER_V1,
                a,
                "state.waterHeater",
                v.as_object().unwrap(),
            )
            .unwrap()
        };
        observe_heat(&mut a, json!({"estimatedHeatRequired":1.25}));
        let out = command(
            WATER_HEATER_V1,
            &mut a,
            "command.waterHeaterControl",
            json!({"command":"startBoost","temporaryTargetTemperature":temperature(70.0,"C")})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert!(out.events[0].payload["estimatedHeatRequired"].is_null());
        observe_heat(&mut a, json!({"estimatedHeatRequired":3.5}));
        observe_heat(&mut a, json!({"boostState":"inactive"}));
        assert!(a["estimatedHeatRequired"].is_null());
        observe_heat(
            &mut a,
            json!({"estimatedHeatRequired":0,"temperature":temperature(55.0,"C")}),
        );
        assert_eq!(a["estimatedHeatRequired"], 0);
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
