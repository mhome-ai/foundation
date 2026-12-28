//! Explicit appliance settings and jobs, with separately supplied measurements.
use super::*;
use anyhow::bail;
pub const DISHWASHER_V1: &str = "playground.kitchen.dishwasher.v1";
pub const REFRIGERATOR_V1: &str = "playground.kitchen.refrigerator.v1";
pub const OVEN_V1: &str = "playground.kitchen.oven.v1";
pub const MICROWAVE_V1: &str = "playground.kitchen.microwave.v1";
pub const COOKTOP_V1: &str = "playground.kitchen.cooktop.v1";
pub const PET_FEEDER_V1: &str = "playground.pet.feeder.v1";
pub const PET_LITTER_BOX_V1: &str = "playground.pet.litter-box.v1";
pub fn supported(m: &str) -> bool {
    [
        DISHWASHER_V1,
        REFRIGERATOR_V1,
        OVEN_V1,
        MICROWAVE_V1,
        COOKTOP_V1,
        PET_FEEDER_V1,
        PET_LITTER_BOX_V1,
    ]
    .contains(&m)
}
fn topic(m: &str) -> &str {
    match m {
        DISHWASHER_V1 => "dishwasher",
        REFRIGERATOR_V1 => "refrigerator",
        OVEN_V1 => "oven",
        MICROWAVE_V1 => "microwave",
        COOKTOP_V1 => "cooktop",
        PET_LITTER_BOX_V1 => "petLitterBox",
        _ => "petFeeder",
    }
}
fn duration(n: f64) -> Value {
    json!({"_type":"Duration","value":n,"unit":"sec"})
}
pub fn capabilities(m: &str) -> Vec<String> {
    let t = topic(m);
    let mut out = vec![format!("data.{t}Attributes"), format!("state.{t}")];
    if m == PET_FEEDER_V1 {
        out.push("command.dispensePetFood".into());
    } else if m != PET_LITTER_BOX_V1 {
        out.extend([format!("state.{t}Setting"), format!("command.{t}Setting")]);
        if m != REFRIGERATOR_V1 {
            out.push(format!("command.{t}Control"));
        }
    }
    out
}
pub fn defaults(m: &str) -> Map<String, Value> {
    let (reading, settings, metadata) = match m {
        DISHWASHER_V1 => (
            json!({"state":"idle","activeProgram":null,"errors":[],"expectedFinishAt":null,"phase":null,"remainingTime":duration(0.0),"progress":0}),
            json!({"program":"eco"}),
            json!({
                "supportedStates":["activeProgram","expectedFinishAt","errors","phase","remainingTime","progress","program"],
                "supportedSettings":["program"], "supportedCommands":["start","pause","resume","stop"],
                "operatingStates":["idle","running","paused","stopped","completed","error","failed"],
                "phaseStates":["prewashing","washing","rinsing","drying"],
                "reportableErrors":["cannotStartOrResume","cannotComplete"],
                "reportableActivePrograms":["eco","normal","maintenance"],
                "reportablePrograms":["eco","normal","quick"],
                "selectablePrograms":["eco","normal"],
                "startablePrograms":["eco","normal","maintenance"]
            }),
        ),
        REFRIGERATOR_V1 => (
            json!({"temperature":temperature(4.0,"C")}),
            json!({"mode":"auto","targetTemperature":temperature(4.0,"C"),"temperatureLevel":"normal","rapidCooling":"disabled","rapidFreezing":"disabled"}),
            json!({"supportedStates":["mode","targetTemperature","temperatureLevel","rapidCooling","rapidFreezing"],"supportedSettings":["mode","targetTemperature","temperatureLevel","rapidCooling","rapidFreezing"],"reportableModes":["auto","eco","holiday"],"selectableModes":["auto","eco"],"reportableTemperatureLevels":["low","normal","high"],"selectableTemperatureLevels":["low","normal","high"],"reportableRapidCoolingStates":["enabled","disabled"],"selectableRapidCoolingStates":["enabled","disabled"],"reportableRapidFreezingStates":["enabled","disabled"],"selectableRapidFreezingStates":["enabled","disabled"],"minTargetTemperature":temperature(0.0,"C"),"maxTargetTemperature":temperature(10.0,"C")}),
        ),
        PET_LITTER_BOX_V1 => (
            json!({"workState":"idle","petPresent":false,"wasteBinState":"normal","wasteBinLevel":20,"litterLevel":80}),
            json!({}),
            json!({
                "supportedStates":["workState","petPresent","wasteBinState","wasteBinLevel","litterLevel"],
                "reportableWorkStates":["idle","cleaning","paused","emptying","leveling","maintenance","fault"],
                "reportableWasteBinStates":["normal","full","missing"]
            }),
        ),
        PET_FEEDER_V1 => (
            json!({"feedingState":"idle","foodLevel":"normal"}),
            json!({}),
            json!({"supportPortions":true,"availablePortions":[1,2,3,4,5],"supportWeight":true,"availableWeights":[{"_type":"Weight","value":20,"unit":"g"},{"_type":"Weight","value":40,"unit":"g"}],"canGetFeedingState":true,"canGetFoodLevel":true}),
        ),
        _ => {
            let microwave = m == MICROWAVE_V1;
            let cooktop = m == COOKTOP_V1;
            let mut r = json!({"state":if cooktop{"off"}else{"idle"},"temperature":temperature(22.0,"C"),"errors":[]});
            if !cooktop {
                for key in [
                    "phase",
                    "activeProgram",
                    "progress",
                    "elapsedTime",
                    "expectedFinishAt",
                ] {
                    r[key] = Value::Null;
                }
                r["remainingTime"] = duration(0.0);
            }
            let mut setting =
                json!({"mode":if microwave{"heat"}else if cooktop{"manual"}else{"bake"}});
            if microwave || cooktop {
                setting["powerLevel"] = json!("medium");
            }
            if !microwave {
                setting["targetTemperature"] = temperature(180.0, "C");
                setting["temperatureLevel"] = json!("medium");
            }
            if !cooktop {
                setting["cookTime"] = duration(60.0);
            }
            let mut meta = json!({"supportedStates":[],"supportedSettings":[],"supportedCommands":if cooktop{vec!["on","off"]}else{vec!["start","pause","resume","stop"]},"operatingStates":if cooktop{vec!["off","heating","error"]}else{vec!["idle","running","paused","stopped","completed","error","failed"]},"reportableModes":if microwave{vec!["heat","defrost"]}else if cooktop{vec!["manual","simmer"]}else{vec!["bake","grill"]},"selectableModes":if microwave{vec!["heat","defrost"]}else if cooktop{vec!["manual","simmer"]}else{vec!["bake","grill"]}});
            meta["reportableErrors"] = json!(["cannotStartOrResume", "cannotComplete", "overheat"]);
            if microwave {
                meta["supportedCommands"] = json!(["start", "pause", "resume", "stop", "addTime"]);
                meta["maxAdditionalTime"] = duration(86400.);
            }
            if !cooktop {
                meta["reportableActivePrograms"] = if microwave {
                    json!(["popcorn", "reheat"])
                } else {
                    json!(["pizza", "bread"])
                };
                meta["phaseStates"] = json!(["preheat", "cook", "cooking", "cooling"]);
                meta["startModeRequirement"] = json!("optional");
                meta["startableModes"] = meta["selectableModes"].clone();
                meta["startCookTimeRequirement"] = json!("optional");
                meta["minCookTime"] = duration(1.0);
                meta["maxCookTime"] = duration(86400.0);
            }
            if microwave || cooktop {
                meta["reportablePowerLevels"] = json!(["low", "medium", "high"]);
                meta["selectablePowerLevels"] = json!(["low", "medium", "high"]);
            }
            if !microwave {
                meta["reportableTemperatureLevels"] = json!(["low", "medium", "high"]);
                meta["selectableTemperatureLevels"] = json!(["low", "medium", "high"]);
                meta["minTargetTemperature"] = temperature(30.0, "C");
                meta["maxTargetTemperature"] = temperature(300.0, "C");
            }
            meta["supportedStates"] = json!(r
                .as_object()
                .unwrap()
                .keys()
                .filter(|k| k.as_str() != "state")
                .chain(setting.as_object().unwrap().keys())
                .collect::<Vec<_>>());
            meta["supportedSettings"] =
                json!(setting.as_object().unwrap().keys().collect::<Vec<_>>());
            (r, setting, meta)
        }
    };
    object_map(json!({"online":true,"reading":reading,"settings":settings,"metadata":metadata}))
        .unwrap()
}
pub fn validate_metadata(m: &str, a: &Map<String, Value>) -> Result<()> {
    let actual = object_attr(a, "metadata")?;
    let expected = defaults(m);
    let expected = expected["metadata"].as_object().unwrap();
    if m == PET_LITTER_BOX_V1 {
        let fields = actual
            .get("supportedStates")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("Missing litter box observations"))?;
        for (field, catalog) in [
            ("workState", "reportableWorkStates"),
            ("wasteBinState", "reportableWasteBinStates"),
        ] {
            ensure!(
                !fields.iter().any(|v| v == field) || actual.contains_key(catalog),
                "Missing {catalog}"
            );
        }
        for (key, value) in &actual {
            let allowed = expected
                .get(key)
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow!("Unknown litter box catalog: {key}"))?;
            ensure!(
                value.as_array().is_some_and(
                    |items| !items.is_empty() && items.iter().all(|v| allowed.contains(v))
                ),
                "Invalid litter box catalog: {key}"
            );
        }
        return Ok(());
    }
    ensure!(
        actual.keys().eq(expected.keys()),
        "Incomplete or unknown appliance metadata"
    );
    for (key, sample) in expected {
        let value = &actual[key];
        if matches!(
            key.as_str(),
            "phaseStates"
                | "reportableErrors"
                | "reportableActivePrograms"
                | "reportablePrograms"
                | "startablePrograms"
                | "selectablePrograms"
        ) {
            ensure!(
                value.as_array().is_some_and(|items| !items.is_empty()
                    && items
                        .iter()
                        .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))),
                "Invalid appliance catalog: {key}"
            );
        }
        ensure!(
            match sample {
                Value::Bool(_) => value.is_boolean(),
                Value::Array(_) => value.as_array().is_some_and(|items| items.iter().all(|v| {
                    if key == "availablePortions" {
                        v.as_f64()
                            .is_some_and(|n| n.is_finite() && n > 0. && n.fract() == 0.)
                    } else if key == "availableWeights" {
                        weight_grams(v).is_ok()
                    } else {
                        v.as_str().is_some_and(|s| !s.is_empty())
                    }
                })),
                Value::Object(_) =>
                    if key == "maxAdditionalTime" {
                        value["_type"] == "Duration"
                            && duration_seconds(Some(value))
                                .is_some_and(|n| (1.0..=86400.0).contains(&n) && n.fract() == 0.)
                    } else if sample["_type"] == "Temperature" {
                        celsius(value).is_ok()
                    } else {
                        duration_seconds(Some(value)).is_some_and(|n| n.is_finite() && n >= 0.)
                    },
                Value::String(_) => value.as_str().is_some_and(|s| !s.is_empty()),
                _ => false,
            },
            "Invalid appliance metadata: {key}"
        );
    }
    if m == PET_FEEDER_V1 {
        let sp = actual["supportPortions"] == true;
        let sw = actual["supportWeight"] == true;
        let portions = actual["availablePortions"].as_array().unwrap();
        let weights = actual["availableWeights"].as_array().unwrap();
        ensure!(sp || sw, "Pet feeder must support portions or weight");
        ensure!(
            sp != portions.is_empty(),
            "Portion choices must match supportPortions"
        );
        ensure!(
            sw != weights.is_empty(),
            "Weight choices must match supportWeight"
        );
        for (i, p) in portions.iter().enumerate() {
            ensure!(
                !portions[..i].iter().any(|prev| prev.as_f64() == p.as_f64()),
                "Duplicate portion choice"
            );
        }
        for (i, w) in weights.iter().enumerate() {
            ensure!(
                !weights[..i]
                    .iter()
                    .any(|prev| weights_match(prev, w).unwrap_or(false)),
                "Duplicate weight choice"
            );
        }
        ensure!(
            actual["canGetFeedingState"] == true || actual["canGetFoodLevel"] == true,
            "Pet feeder must support feedingState or foodLevel"
        );
    }
    Ok(())
}
fn weight_grams(v: &Value) -> Result<f64> {
    ensure!(v["_type"] == "Weight", "Expected Weight");
    let raw = v["value"]
        .as_f64()
        .ok_or_else(|| anyhow!("Invalid food weight"))?;
    let n = match v["unit"].as_str() {
        Some("g") => raw,
        Some("kg") => raw * 1000.,
        _ => bail!("Unsupported weight unit"),
    };
    ensure!(n.is_finite() && n > 0., "Invalid food weight");
    Ok(n)
}
fn weights_match(a: &Value, b: &Value) -> Result<bool> {
    let ga = weight_grams(a)?;
    let gb = weight_grams(b)?;
    if a["unit"] == b["unit"] {
        Ok(a["value"].as_f64() == b["value"].as_f64())
    } else {
        Ok((ga - gb).abs() <= 1e-12 * ga.max(gb).max(1.0))
    }
}
pub fn discovery(m: &str, a: &Map<String, Value>, cap: &str) -> Result<Map<String, Value>> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap),
        "Unsupported appliance capability"
    );
    validate_metadata(m, a)?;
    object_attr(a, "metadata")
}
pub fn state(m: &str, a: &Map<String, Value>, cap: &str) -> Result<Map<String, Value>> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap),
        "Unsupported appliance state"
    );
    if cap.starts_with("data.") {
        return discovery(m, a, cap);
    }
    ensure!(cap.starts_with("state."), "Not appliance feedback");
    let mut out = object_attr(
        a,
        if cap.ends_with("Setting") {
            "settings"
        } else {
            "reading"
        },
    )?;
    let expected = defaults(m);
    let group = if cap.ends_with("Setting") {
        "settings"
    } else {
        "reading"
    };
    ensure!(
        out.keys().eq(expected[group].as_object().unwrap().keys()),
        "Incomplete or unknown appliance feedback fields"
    );
    // Cabinet temperature and dishwasher cycle state are unconditional readings.
    let meta = &a["metadata"];
    if m == PET_FEEDER_V1 {
        validate_metadata(m, a)?;
        out.retain(|key, value| {
            !value.is_null()
                && match key.as_str() {
                    "foodLevel" => meta["canGetFoodLevel"] == true,
                    "feedingState" => meta["canGetFeedingState"] == true,
                    _ => false,
                }
        });
    } else if cap != "state.refrigerator" {
        let fields = meta["supportedStates"]
            .as_array()
            .ok_or_else(|| anyhow!("Missing supported readings"))?;
        out.retain(|key, _| {
            (matches!(
                cap,
                "state.dishwasher" | "state.oven" | "state.microwave" | "state.cooktop"
            ) && key == "state")
                || fields.iter().any(|field| field == key.as_str())
        });
    }
    if m == PET_LITTER_BOX_V1 {
        ensure!(
            out.values().all(|v| !v.is_null()),
            "Missing litter box reading"
        );
    }
    ensure!(!out.is_empty(), "No supported appliance readings");
    validate_feedback(&a["metadata"], &out)?;
    Ok(out)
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
fn catalog(meta: &Value, key: &str, value: &Value) -> Result<()> {
    ensure!(
        value.is_string() && meta[key].as_array().is_some_and(|a| a.contains(value)),
        "Unsupported appliance selection: {key}"
    );
    Ok(())
}
fn check_cook_time(meta: &Value, value: &Value) -> Result<()> {
    let seconds = duration_seconds(Some(value)).ok_or_else(|| anyhow!("Invalid cooking time"))?;
    let min = duration_seconds(meta.get("minCookTime"))
        .ok_or_else(|| anyhow!("Missing minimum cook time"))?;
    let max = duration_seconds(meta.get("maxCookTime"))
        .ok_or_else(|| anyhow!("Missing maximum cook time"))?;
    ensure!(
        value["_type"] == "Duration" && seconds > 0. && (min..=max).contains(&seconds),
        "Cooking time is outside range"
    );
    Ok(())
}

fn check_start_argument(requirement: &Value, supplied: bool) -> Result<()> {
    ensure!(
        match requirement.as_str() {
            Some("required") => supplied,
            Some("unsupported") => !supplied,
            Some("optional") => true,
            _ => false,
        },
        "Invalid cooking start arguments"
    );
    Ok(())
}

fn setting(meta: &Value, current: &Value, key: &str, value: &Value) -> Result<()> {
    ensure!(
        current.get(key).is_some(),
        "Unsupported appliance setting: {key}"
    );
    catalog(meta, "supportedSettings", &json!(key))?;
    match key {
        "mode" => catalog(meta, "selectableModes", value),
        "program" => catalog(meta, "selectablePrograms", value),
        "powerLevel" => catalog(meta, "selectablePowerLevels", value),
        "temperatureLevel" => catalog(meta, "selectableTemperatureLevels", value),
        "rapidCooling" => catalog(meta, "selectableRapidCoolingStates", value),
        "rapidFreezing" => catalog(meta, "selectableRapidFreezingStates", value),
        "targetTemperature" => {
            let n = celsius(value)?;
            ensure!(
                n >= celsius(&meta["minTargetTemperature"])? - 0.0001
                    && n <= celsius(&meta["maxTargetTemperature"])? + 0.0001,
                "Target temperature is outside range"
            );
            Ok(())
        }
        "cookTime" => check_cook_time(meta, value),
        _ => bail!("Unsupported appliance setting"),
    }
}
fn extend_cooking(a: &mut Map<String, Value>, r: &Map<String, Value>) -> Result<()> {
    ensure!(
        r.len() == 2 && r.contains_key("additionalTime"),
        "Specify only the time to add"
    );
    ensure!(
        matches!(a["reading"]["state"].as_str(), Some("running" | "paused")),
        "No active cooking task"
    );
    let increment = &r["additionalTime"];
    let delta =
        duration_seconds(Some(increment)).ok_or_else(|| anyhow!("Invalid time increment"))?;
    let max = duration_seconds(a["metadata"].get("maxAdditionalTime"))
        .ok_or_else(|| anyhow!("Missing increment limit"))?;
    ensure!(
        increment["_type"] == "Duration" && delta.fract() == 0. && (1.0..=max).contains(&delta),
        "Invalid time increment"
    );
    let limit = duration_seconds(a["metadata"].get("maxCookTime"))
        .ok_or_else(|| anyhow!("Missing cooking time limit"))?;
    let extend = |v: &Value| -> Result<Value> {
        let current =
            duration_seconds(Some(v)).ok_or_else(|| anyhow!("Invalid current cooking duration"))?;
        ensure!(
            current >= 0. && current + delta <= limit,
            "Cooking duration would exceed the limit"
        );
        Ok(duration(current + delta))
    };
    let total = extend(&a["settings"]["cookTime"])?;
    let reading = a
        .get_mut("reading")
        .ok_or_else(|| anyhow!("Missing task state"))?;
    if !reading["remainingTime"].is_null() {
        reading["remainingTime"] = extend(&reading["remainingTime"])?;
    }
    reading["progress"] = Value::Null;
    reading["expectedFinishAt"] = Value::Null;
    a.get_mut("settings").unwrap()["cookTime"] = total;
    Ok(())
}
pub fn command(
    m: &str,
    a: &mut Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap) && cap.starts_with("command."),
        "Unsupported appliance command"
    );
    validate_metadata(m, a)?;
    let mut next = a.clone();
    let meta = &a["metadata"];
    let t = topic(m);
    let report = if m == PET_FEEDER_V1 {
        ensure!(r.len() == 1, "Select one feed quantity");
        let tracks_activity = meta["canGetFeedingState"] == true;
        let tracks_food = meta["canGetFoodLevel"] == true;
        ensure!(
            (!tracks_activity || a["reading"]["feedingState"] == "idle")
                && (!tracks_food || a["reading"]["foodLevel"] != "empty"),
            "Feeder is not ready"
        );
        if let Some(p) = r.get("portions") {
            ensure!(
                meta["supportPortions"] == true
                    && meta["availablePortions"]
                        .as_array()
                        .ok_or_else(|| anyhow!("Missing portion catalog"))?
                        .iter()
                        .any(|v| v.as_f64() == p.as_f64())
                    && p.as_f64()
                        .is_some_and(|n| n.is_finite() && n > 0.0 && n.fract() == 0.0),
                "Unsupported portion count"
            );
        } else if let Some(w) = r.get("weight") {
            let _ = weight_grams(w)?;
            ensure!(
                meta["supportWeight"] == true
                    && meta["availableWeights"]
                        .as_array()
                        .is_some_and(|items| items
                            .iter()
                            .any(|v| weights_match(v, w).unwrap_or(false))),
                "Unsupported food weight"
            );
        } else {
            bail!("Specify a feed quantity")
        };
        if tracks_activity {
            next.get_mut("reading").unwrap()["feedingState"] = json!("dispensing");
        }
        next.insert("lastDispense".into(), json!(r));
        if tracks_activity {
            Some(format!("state.{t}"))
        } else {
            None
        }
    } else if m == MICROWAVE_V1
        && cap == "command.microwaveControl"
        && r.get("command").is_some_and(|v| v == "addTime")
    {
        catalog(meta, "supportedCommands", &json!("addTime"))?;
        extend_cooking(&mut next, r)?;
        Some(format!("state.{t}"))
    } else if cap.ends_with("Setting") {
        ensure!(!r.is_empty(), "Specify appliance settings");
        ensure!(
            !(r.contains_key("targetTemperature") && r.contains_key("temperatureLevel")),
            "Select one temperature setting"
        );
        for (k, v) in r {
            setting(meta, &a["settings"], k, v)?;
            next.get_mut("settings").unwrap()[k] = v.clone();
        }
        Some(format!("state.{t}Setting"))
    } else {
        let action = required_string(r, "command")?;
        catalog(meta, "supportedCommands", &json!(action))?;
        ensure!(
            r.keys().all(|k| k == "command"
                || (action == "start"
                    && if m == DISHWASHER_V1 {
                        k == "program"
                    } else {
                        k == "mode" || k == "cookTime"
                    })),
            "Unsupported start parameters"
        );
        if action == "start" {
            clear_task(next.get_mut("reading").unwrap());
            next.get_mut("reading").unwrap()["progress"] = json!(0);
            if m == DISHWASHER_V1 {
                // Direct start and preselection have different choice domains.
                let program = r.get("program").unwrap_or(&a["settings"]["program"]);
                catalog(meta, "startablePrograms", program)?;
                next.get_mut("reading").unwrap()["activeProgram"] = program.clone();
                next.get_mut("reading").unwrap()["errors"] = json!([]);
            } else {
                check_start_argument(&meta["startModeRequirement"], r.contains_key("mode"))?;
                check_start_argument(
                    &meta["startCookTimeRequirement"],
                    r.contains_key("cookTime"),
                )?;
                // A directly startable mode need not be selectable or reportable.
                if let Some(mode) = r.get("mode") {
                    catalog(meta, "startableModes", mode)?;
                    if meta["reportableModes"]
                        .as_array()
                        .is_some_and(|modes| modes.contains(mode))
                    {
                        next.get_mut("settings").unwrap()["mode"] = mode.clone();
                    }
                }
                let time = r.get("cookTime").unwrap_or(&a["settings"]["cookTime"]);
                check_cook_time(meta, time)?;
                next.get_mut("settings").unwrap()["cookTime"] = time.clone();
                let task = next.get_mut("reading").unwrap();
                task["elapsedTime"] = duration(0.);
                task["remainingTime"] = time.clone();
            }
        }
        let state = match action.as_str() {
            "start" => "running",
            "on" => "heating",
            "off" => "off",
            "pause" => {
                ensure!(
                    a["reading"]["state"] == "running",
                    "Appliance is not running"
                );
                "paused"
            }
            "resume" => {
                ensure!(a["reading"]["state"] == "paused", "Appliance is not paused");
                "running"
            }
            _ => "stopped",
        };
        if matches!(m, DISHWASHER_V1 | OVEN_V1 | MICROWAVE_V1) && state == "stopped" {
            clear_task(next.get_mut("reading").unwrap());
        }
        next.get_mut("reading").unwrap()["state"] = json!(state);
        Some(format!("state.{t}"))
    };
    let settings_changed = next["settings"] != a["settings"];
    let mut out = match &report {
        Some(cap_name) => CommandOutcome::with_event(cap_name, json!(state(m, &next, cap_name)?)),
        None => CommandOutcome::no_response(),
    };
    if settings_changed && !report.as_deref().is_some_and(|r| r.ends_with("Setting")) {
        out.events.push(CommandEvent {
            capability: format!("state.{t}Setting"),
            payload: json!(state(m, &next, &format!("state.{t}Setting"))?),
        });
    }
    *a = next;
    Ok(out)
}

fn clear_task(reading: &mut Value) {
    for key in [
        "activeProgram",
        "phase",
        "remainingTime",
        "expectedFinishAt",
    ] {
        reading[key] = Value::Null;
    }
}

pub(super) fn terminal(state: Option<&Value>) -> bool {
    matches!(
        state.and_then(Value::as_str),
        Some("idle" | "stopped" | "completed" | "failed")
    )
}

// Pauses and live faults belong to the same task.
pub(super) fn starts_cycle(previous: Option<&Value>, update: &Map<String, Value>) -> bool {
    terminal(previous)
        && matches!(
            update.get("state").and_then(Value::as_str),
            Some("running" | "paused")
        )
}

pub fn observe(
    m: &str,
    a: &mut Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<()> {
    let old = state(m, a, cap)?;
    let allowed = |k: &String| {
        if m == PET_FEEDER_V1 {
            match k.as_str() {
                "foodLevel" => a["metadata"]["canGetFoodLevel"] == true,
                "feedingState" => a["metadata"]["canGetFeedingState"] == true,
                _ => false,
            }
        } else {
            old.contains_key(k)
        }
    };
    ensure!(
        cap.starts_with("state.") && !r.is_empty() && r.keys().all(allowed),
        "Invalid appliance observation fields"
    );
    let mut next = a.clone();
    if matches!(cap, "state.dishwasher" | "state.oven" | "state.microwave") {
        let starting = starts_cycle(old.get("state"), r);
        let reading = next.get_mut("reading").unwrap();
        if starting || terminal(r.get("state")) {
            clear_task(reading);
        }
        if starting {
            reading["progress"] = Value::Null;
            if old.contains_key("elapsedTime") {
                reading["elapsedTime"] = Value::Null;
            }
        }
    }
    for (k, v) in r {
        next.get_mut(if cap.ends_with("Setting") {
            "settings"
        } else {
            "reading"
        })
        .unwrap()[k] = v.clone();
    }
    state(m, &next, cap)?;
    *a = next;
    Ok(())
}
pub(super) fn validate_finish(value: &Value) -> Result<()> {
    ensure!(
        value["_type"] == "Timestamp"
            && value["value"]
                .as_f64()
                .is_some_and(|n| n.fract() == 0. && (0.0..=9007199254740991.0).contains(&n)),
        "Invalid expected finish time"
    );
    Ok(())
}
fn validate_feedback(meta: &Value, r: &Map<String, Value>) -> Result<()> {
    for (k, v) in r {
        if !v.is_null() {
            match k.as_str() {
                "temperature" | "targetTemperature" => {
                    celsius(v)?;
                }
                "cookTime" | "remainingTime" | "elapsedTime" => ensure!(
                    v["_type"] == "Duration"
                        && duration_seconds(Some(v)).is_some_and(|n| n.is_finite() && n >= 0.0),
                    "Invalid time observation"
                ),
                "workState" => catalog(meta, "reportableWorkStates", v)?,
                "wasteBinState" => catalog(meta, "reportableWasteBinStates", v)?,
                "petPresent" => ensure!(v.is_boolean(), "Invalid occupancy"),
                "progress" | "wasteBinLevel" | "litterLevel" => ensure!(
                    v.as_f64()
                        .is_some_and(|n| n.is_finite() && (0.0..=100.0).contains(&n)),
                    "Invalid percentage"
                ),
                "state" => catalog(meta, "operatingStates", v)?,
                "phase" => catalog(meta, "phaseStates", v)?,
                "activeProgram" => catalog(meta, "reportableActivePrograms", v)?,
                "expectedFinishAt" => validate_finish(v)?,
                "program" => catalog(meta, "reportablePrograms", v)?,
                "mode" => catalog(meta, "reportableModes", v)?,
                "powerLevel" => catalog(meta, "reportablePowerLevels", v)?,
                "temperatureLevel" => catalog(meta, "reportableTemperatureLevels", v)?,
                "rapidCooling" => catalog(meta, "reportableRapidCoolingStates", v)?,
                "rapidFreezing" => catalog(meta, "reportableRapidFreezingStates", v)?,
                "errors" if meta.get("reportableErrors").is_some() => {
                    for code in v.as_array().ok_or_else(|| anyhow!("Invalid faults"))? {
                        catalog(meta, "reportableErrors", code)?;
                    }
                }
                "errors" => ensure!(
                    v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
                    "Invalid faults"
                ),
                "feedingState" => ensure!(
                    v.as_str()
                        .is_some_and(|s| ["idle", "dispensing"].contains(&s)),
                    "Invalid feeding state"
                ),
                "foodLevel" => ensure!(
                    v.as_str()
                        .is_some_and(|s| ["normal", "low", "empty"].contains(&s)),
                    "Invalid food level"
                ),
                _ => bail!("Unsupported observation"),
            }
        } else {
            ensure!(
                k != "errors",
                "Unknown faults must not be reported as an array value"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_do_not_start_jobs_and_failed_combinations_have_no_effect() {
        for m in [
            DISHWASHER_V1,
            OVEN_V1,
            MICROWAVE_V1,
            COOKTOP_V1,
            REFRIGERATOR_V1,
        ] {
            let mut a = defaults(m);
            let t = topic(m);
            let input = if m == DISHWASHER_V1 {
                json!({"program":"normal"})
            } else if m == COOKTOP_V1 {
                json!({"powerLevel":"high"})
            } else {
                json!({"mode":if m==OVEN_V1{"grill"}else if m==MICROWAVE_V1{"defrost"}else{"eco"}})
            };
            let reading = a["reading"].clone();
            command(
                m,
                &mut a,
                &format!("command.{t}Setting"),
                input.as_object().unwrap(),
            )
            .unwrap();
            assert_eq!(a["reading"], reading);
            let before = a.clone();
            assert!(command(
                m,
                &mut a,
                &format!("command.{t}Setting"),
                json!({"mode":"invalid","targetTemperature":temperature(500.0,"C")})
                    .as_object()
                    .unwrap()
            )
            .is_err());
            assert_eq!(a, before);
        }
    }
    #[test]
    fn direct_start_can_run_a_non_selectable_program_without_replacing_preselection() {
        let mut a = defaults(DISHWASHER_V1);
        let before = a.clone();
        assert!(command(
            DISHWASHER_V1,
            &mut a,
            "command.dishwasherSetting",
            json!({"program":"maintenance"}).as_object().unwrap()
        )
        .is_err());
        assert_eq!(before, a);
        let run = command(
            DISHWASHER_V1,
            &mut a,
            "command.dishwasherControl",
            json!({"command":"start","program":"maintenance"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(run.events.len(), 1);
        assert_eq!(run.events[0].payload["activeProgram"], "maintenance");
        assert_eq!(a["settings"]["program"], "eco");
        a.get_mut("metadata").unwrap()["reportableActivePrograms"] = json!([]);
        assert!(validate_metadata(DISHWASHER_V1, &a).is_err());
    }
    #[test]
    fn completion_is_an_observation_and_feeding_does_not_silently_complete() {
        let mut a = defaults(DISHWASHER_V1);
        assert_eq!(a["metadata"]["supportedSettings"], json!(["program"]));
        for field in ["activeProgram", "program"] {
            assert!(a["metadata"]["supportedStates"]
                .as_array()
                .unwrap()
                .contains(&json!(field)));
        }
        command(
            DISHWASHER_V1,
            &mut a,
            "command.dishwasherControl",
            json!({"command":"start","program":"normal"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(a["reading"]["state"], "running");
        observe(
            DISHWASHER_V1,
            &mut a,
            "state.dishwasher",
            json!({"state":"completed","progress":100})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(a["reading"]["state"], "completed");
        let mut f = defaults(PET_FEEDER_V1);
        command(
            PET_FEEDER_V1,
            &mut f,
            "command.dispensePetFood",
            json!({"portions":2}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(f["reading"]["feedingState"], "dispensing");
        let before = f.clone();
        assert!(command(
            PET_FEEDER_V1,
            &mut f,
            "command.dispensePetFood",
            json!({"portions":1}).as_object().unwrap()
        )
        .is_err());
        assert_eq!(f, before);
    }
}
