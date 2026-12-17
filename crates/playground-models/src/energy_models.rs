//! Energy fixtures use an explicit simulation clock; no real charger or grid effects.
use super::*;
use anyhow::bail;
pub const EV_CHARGER_V1: &str = "playground.energy.ev-charger.v1";
pub const ENERGY_MANAGER_V1: &str = "playground.energy.manager.v1";
pub const ENERGY_TARIFF_V1: &str = "playground.energy.tariff.v1";
pub fn supported(m: &str) -> bool {
    [EV_CHARGER_V1, ENERGY_MANAGER_V1, ENERGY_TARIFF_V1].contains(&m)
}
fn duration(s: f64) -> Value {
    json!({"_type":"Duration","value":s,"unit":"sec"})
}
pub fn capabilities(m: &str) -> Vec<String> {
    let ids: &[&str] = match m {
        EV_CHARGER_V1 => &[
            "state.evCharger",
            "state.evChargerSetting",
            "data.evChargerAttributes",
            "command.evChargerControl",
            "command.evChargerSetting",
        ],
        ENERGY_MANAGER_V1 => &[
            "state.powerAdjustment",
            "state.energyPlan",
            "data.powerAdjustmentAttributes",
            "data.powerAdjustmentCheck",
            "command.requestPowerAdjustment",
            "command.cancelPowerAdjustment",
            "data.energyPreferenceAttributes",
            "state.energyPreference",
            "command.setEnergyPreference",
        ],
        _ => &[
            "data.electricityPriceAttributes",
            "state.electricityPrice",
            "data.electricityCarbonIntensityAttributes",
            "state.electricityCarbonIntensity",
            "data.meterInfo",
        ],
    };
    ids.iter().map(|s| s.to_string()).collect()
}
pub fn defaults(m: &str) -> Map<String, Value> {
    object_map(match m {
 EV_CHARGER_V1=>json!({"online":true,"ev":{"state":"waiting","permissionState":"disabled","vehicleBatteryLevel":45.5,"vehicleBatteryCapacity":80,
    "sessionChargedEnergy":0,"sessionDischargedEnergy":0,
    "effectiveChargeCurrentLimit":16,"effectiveDischargeCurrentLimit":0,
    "nextChargeStartAt":null,"nextChargeTargetEndAt":null,
    "nextChargeEnergyToAdd":null,"nextChargeTargetBatteryLevel":null,"sessionDuration":duration(0.0),"errors":[]},"settings":{"mode":"manual","currentLimit":16}}),
 ENERGY_MANAGER_V1=>json!({"online":true,"clockSeconds":0,"adjustment":{"activity":"idle","power":null,"remainingDuration":duration(0.0)},"preferences":{"balance":"balanced","lowPowerSensitivity":"normal"},"plan":{"stages":[{"name":"Preheat","duration":duration(300.0),"power":2000},{"name":"Maintain","duration":duration(900.0),"power":500}]}}),
 _=>json!({"online":true,"price":{"price":125,"priceDecimalPlaces":3,"currency":"USD","priceLevel":2,"description":"Simulated import tariff"},"carbon":{"gridIntensity":320.5,"gridLevel":"medium","localIntensity":150.25,"localLevel":"low"},"meter":{"meterType":"private","serialNumber":"PLAYGROUND-001","deliveryPoint":"Playground supply"}})}).unwrap()
}
fn meta(cap: &str) -> Result<Value> {
    Ok(match cap {
        "data.evChargerAttributes" => {
            json!({"supportedStates":["permissionState","vehicleBatteryLevel","vehicleBatteryCapacity","sessionChargedEnergy","sessionDischargedEnergy",
                 "effectiveChargeCurrentLimit","effectiveDischargeCurrentLimit","nextChargeStartAt","nextChargeTargetEndAt",
                 "nextChargeEnergyToAdd","nextChargeTargetBatteryLevel","sessionDuration","errors","mode","currentLimit"],"supportedSettings":["mode","currentLimit"],"supportedCommands":["enableCharging","disable"],"operatingStates":["unplugged","waiting","charging","faulted"],"permissionStates":["enabled","disabled"],"reportableModes":["manual","solar","local"],"selectableModes":["manual","solar"],"enableChargingCurrentLimitRequirement":"optional","minCurrentLimit":6,"maxCurrentLimit":32})
        }
        "data.powerAdjustmentAttributes" => {
            json!({"supportedStates":["power","remainingDuration"],"activityStates":["idle","active"],"ranges":[{"minPower":500,"maxPower":1500,"minDuration":duration(10.0),"maxDuration":duration(60.0)},{"minPower":2000,"maxPower":3000,"minDuration":duration(120.0),"maxDuration":duration(600.0)}]})
        }
        "data.energyPreferenceAttributes" => {
            json!({"supportedStates":["balance","lowPowerSensitivity"],"supportedSettings":["balance","lowPowerSensitivity"],"balancePriorities":["comfort","efficiency"],"reportableBalances":["comfort","balanced","efficient","local"],"selectableBalances":["comfort","balanced","efficient"],"reportableLowPowerSensitivities":["low","normal","high"],"selectableLowPowerSensitivities":["low","normal","high"]})
        }
        "data.electricityPriceAttributes" => {
            json!({"supportedStates":["price","priceLevel"],"direction":"import"})
        }
        "data.electricityCarbonIntensityAttributes" => {
            json!({"supportedStates":["gridIntensity","gridLevel","localIntensity","localLevel"],"gridLevels":["low","medium","high"],"localLevels":["low","medium","high"]})
        }
        _ => bail!("Unsupported energy metadata"),
    })
}
fn selection(key: &str, v: &Value, meta: &Value) -> Result<()> {
    ensure!(
        v.is_string() && meta[key].as_array().is_some_and(|a| a.contains(v)),
        "Unsupported energy selection: {key}"
    );
    Ok(())
}
fn number(v: &Value, min: f64, max: f64) -> Result<f64> {
    v.as_f64()
        .filter(|n| n.is_finite() && *n >= min && *n <= max)
        .ok_or_else(|| anyhow!("Energy value outside range"))
}
fn seconds(v: &Value) -> Result<f64> {
    ensure!(v["_type"] == "Duration", "Expected Duration");
    duration_seconds(Some(v))
        .filter(|n| n.is_finite() && *n >= 0.0)
        .ok_or_else(|| anyhow!("Invalid duration"))
}
fn allowed(r: &Map<String, Value>) -> Result<bool> {
    let p = number(
        r.get("power").ok_or_else(|| anyhow!("Missing power"))?,
        -f64::MAX,
        f64::MAX,
    )?;
    let s = seconds(
        r.get("duration")
            .ok_or_else(|| anyhow!("Missing duration"))?,
    )?;
    ensure!(s > 0.0, "Duration must be positive");
    Ok((500.0..=1500.0).contains(&p) && (10.0..=60.0).contains(&s)
        || (2000.0..=3000.0).contains(&p) && (120.0..=600.0).contains(&s))
}
pub fn read(
    m: &str,
    a: &Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap),
        "Unsupported energy capability"
    );
    match cap {
        "data.powerAdjustmentCheck" => {
            let yes = allowed(r)?;
            object_map(if yes {
                json!({"allowed":true})
            } else {
                json!({"allowed":false,"reason":"The power and duration must fit the same offered range"})
            })
        }
        "data.meterInfo" => object_attr(a, "meter"),
        c if c.starts_with("data.") => object_map(meta(c)?),
        "state.evCharger" => validated_state(m, a, "ev", cap),
        "state.evChargerSetting" => validated_state(m, a, "settings", cap),
        "state.powerAdjustment" => validated_state(m, a, "adjustment", cap),
        "state.energyPlan" => validated_state(m, a, "plan", cap),
        "state.energyPreference" => validated_state(m, a, "preferences", cap),
        "state.electricityPrice" => validated_state(m, a, "price", cap),
        "state.electricityCarbonIntensity" => validated_state(m, a, "carbon", cap),
        _ => Ok(Map::new()),
    }
}
pub fn discovery(
    m: &str,
    a: &Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    if matches!(
        cap,
        "state.energyPlan" | "data.meterInfo" | "command.cancelPowerAdjustment"
    ) {
        return Ok(Map::new());
    }
    let target = match cap {
        "state.evCharger"
        | "state.evChargerSetting"
        | "command.evChargerControl"
        | "command.evChargerSetting" => "data.evChargerAttributes",
        "state.powerAdjustment" => "data.powerAdjustmentAttributes",
        "command.requestPowerAdjustment" => "data.powerAdjustmentAttributes",
        "state.energyPreference" | "command.setEnergyPreference" => {
            "data.energyPreferenceAttributes"
        }
        "state.electricityPrice" => "data.electricityPriceAttributes",
        "state.electricityCarbonIntensity" => "data.electricityCarbonIntensityAttributes",
        c => c,
    };
    read(m, a, target, r)
}
pub fn command(
    m: &str,
    a: &mut Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        capabilities(m).iter().any(|c| c == cap),
        "Unsupported energy command"
    );
    let mut next = a.clone();
    let report = match cap {
        "command.evChargerSetting" | "command.evChargerControl" => {
            let meta = meta("data.evChargerAttributes")?;
            if cap.ends_with("Setting") {
                ensure!(!r.is_empty(), "Specify charging settings");
                for (k, v) in r {
                    match k.as_str() {
                        "mode" => selection("selectableModes", v, &meta)?,
                        "currentLimit" => {
                            number(v, 6.0, 32.0)?;
                        }
                        _ => bail!("Unsupported charging setting"),
                    };
                    next.get_mut("settings").unwrap()[k] = v.clone();
                }
                "state.evChargerSetting"
            } else {
                let action = required_string(r, "command")?;
                ensure!(
                    r.keys()
                        .all(|k| k == "command"
                            || (k == "currentLimit" && action == "enableCharging")),
                    "Invalid charging control"
                );
                ensure!(
                    ["enableCharging", "disable"].contains(&action.as_str()),
                    "Unsupported charging action"
                );
                if let Some(v) = r.get("currentLimit") {
                    number(v, 6.0, 32.0)?;
                    next.insert("operationCurrentLimit".into(), v.clone());
                } else {
                    next.remove("operationCurrentLimit");
                }
                next.get_mut("ev").unwrap()["permissionState"] =
                    json!(if action == "enableCharging" {
                        "enabled"
                    } else {
                        "disabled"
                    });
                if action == "disable" && a["ev"]["state"] == "charging" {
                    next.get_mut("ev").unwrap()["state"] = json!("waiting");
                }
                "state.evCharger"
            }
        }
        "command.requestPowerAdjustment" => {
            ensure!(
                r.len() == 2 && allowed(r)?,
                "Unsupported power/duration combination"
            );
            let s = seconds(&r["duration"])?;
            let deadline = clock_after(a, s)?;
            next.insert(
                "adjustment".into(),
                json!({"activity":"active","power":r["power"],"remainingDuration":duration(s)}),
            );
            next.insert("adjustmentDeadline".into(), json!(deadline.as_secs_f64()));
            "state.powerAdjustment"
        }
        "command.cancelPowerAdjustment" => {
            ensure!(r.is_empty(), "Unexpected cancellation arguments");
            next.insert(
                "adjustment".into(),
                json!({"activity":"idle","power":null,"remainingDuration":duration(0.0)}),
            );
            next.remove("adjustmentDeadline");
            "state.powerAdjustment"
        }
        "command.setEnergyPreference" => {
            ensure!(!r.is_empty(), "Specify preferences");
            let meta = meta("data.energyPreferenceAttributes")?;
            for (k, v) in r {
                selection(
                    match k.as_str() {
                        "balance" => "selectableBalances",
                        "lowPowerSensitivity" => "selectableLowPowerSensitivities",
                        _ => bail!("Unsupported preference"),
                    },
                    v,
                    &meta,
                )?;
                next.get_mut("preferences").unwrap()[k] = v.clone();
            }
            "state.energyPreference"
        }
        _ => bail!("Unsupported energy command"),
    };
    if m == EV_CHARGER_V1 && (cap == "command.evChargerControl" || r.contains_key("currentLimit")) {
        // The simulated connector respects both the user's saved limit and the
        // current enable operation. A permission change never edits the setting.
        let saved = &next["settings"]["currentLimit"];
        let effective = match (saved.as_f64(), next.get("operationCurrentLimit")) {
            (Some(limit), Some(op)) if op.as_f64().is_some_and(|n| n < limit) => op.clone(),
            _ => saved.clone(),
        };
        next.get_mut("ev").unwrap()["effectiveChargeCurrentLimit"] = effective;
    }
    let out = CommandOutcome::with_event(report, json!(read(m, &next, report, &Map::new())?));
    *a = next;
    Ok(out)
}
fn clock_after(a: &Map<String, Value>, elapsed: f64) -> Result<std::time::Duration> {
    simulation_duration(required_number(a, "clockSeconds")?)?
        .checked_add(simulation_duration(elapsed)?)
        .ok_or_else(|| anyhow!("Simulation clock overflow"))
}

/// Advance only this fixture's time. Callers publish the returned complete state reports.
pub fn advance(a: &mut Map<String, Value>, elapsed: f64) -> Result<CommandOutcome> {
    let now = clock_after(a, elapsed)?;
    let mut next = a.clone();
    next.insert("clockSeconds".into(), json!(now.as_secs_f64()));
    let out = if let Some(end) = a.get("adjustmentDeadline").and_then(Value::as_f64) {
        let left = simulation_duration(end)?.saturating_sub(now);
        next.get_mut("adjustment").unwrap()["remainingDuration"] = duration(left.as_secs_f64());
        if left.is_zero() {
            next.get_mut("adjustment").unwrap()["activity"] = json!("idle");
            next.get_mut("adjustment").unwrap()["power"] = Value::Null;
            next.remove("adjustmentDeadline");
        }
        CommandOutcome::with_event("state.powerAdjustment", next["adjustment"].clone())
    } else {
        CommandOutcome::no_response()
    };
    *a = next;
    Ok(out)
}
pub fn observe(
    m: &str,
    a: &mut Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<()> {
    ensure!(
        cap.starts_with("state.") && !r.is_empty(),
        "Expected energy state observation"
    );
    let old = read(m, a, cap, &Map::new())?;
    ensure!(
        r.keys().all(|k| old.contains_key(k)),
        "Unsupported energy observation"
    );
    let mut next = a.clone();
    let key = match cap {
        "state.evCharger" => "ev",
        "state.evChargerSetting" => "settings",
        "state.energyPreference" => "preferences",
        "state.electricityPrice" => "price",
        "state.electricityCarbonIntensity" => "carbon",
        _ => bail!(
            "Use the simulation clock for adjustments; energy plans use fixture configuration"
        ),
    };
    for (k, v) in r {
        next.get_mut(key).unwrap()[k] = v.clone();
    }
    read(m, &next, cap, &Map::new())?;
    *a = next;
    Ok(())
}
fn validated_state(
    m: &str,
    a: &Map<String, Value>,
    key: &str,
    cap: &str,
) -> Result<Map<String, Value>> {
    let r = object_attr(a, key)?;
    let expected = defaults(m);
    ensure!(
        r.keys().eq(expected[key].as_object().unwrap().keys()),
        "Incomplete or unknown energy feedback fields"
    );
    if cap == "state.energyPlan" {
        let stages = r["stages"]
            .as_array()
            .ok_or_else(|| anyhow!("Invalid energy plan"))?;
        for stage in stages {
            ensure!(stage.is_object(), "Invalid plan stage");
            seconds(&stage["duration"])?;
            for key in ["elapsedDuration", "remainingDuration"] {
                if let Some(v) = stage.get(key) {
                    seconds(v)?;
                }
            }
            for key in ["power", "energy"] {
                if let Some(v) = stage.get(key) {
                    number(v, -f64::MAX, f64::MAX)?;
                }
            }
        }
        return Ok(r);
    }
    for (k, v) in &r {
        if !v.is_null() {
            match k.as_str() {
                "activity" => selection(
                    "activityStates",
                    v,
                    &meta("data.powerAdjustmentAttributes")?,
                )?,
                "state" => selection("operatingStates", v, &meta("data.evChargerAttributes")?)?,
                "permissionState" => {
                    selection("permissionStates", v, &meta("data.evChargerAttributes")?)?
                }
                "mode" => selection("reportableModes", v, &meta("data.evChargerAttributes")?)?,
                "balance" => selection(
                    "reportableBalances",
                    v,
                    &meta("data.energyPreferenceAttributes")?,
                )?,
                "lowPowerSensitivity" => selection(
                    "reportableLowPowerSensitivities",
                    v,
                    &meta("data.energyPreferenceAttributes")?,
                )?,
                "vehicleBatteryLevel" | "nextChargeTargetBatteryLevel" => {
                    number(v, 0.0, 100.0)?;
                }
                "nextChargeStartAt" | "nextChargeTargetEndAt" => {
                    ensure!(
                        v["_type"] == "Timestamp"
                            && v["value"].as_f64().is_some_and(|n| n.is_finite()
                                && n >= 0.
                                && n.fract() == 0.
                                && n <= 9007199254740991.),
                        "Invalid charge timestamp"
                    );
                }
                "vehicleBatteryCapacity"
                | "sessionChargedEnergy"
                | "sessionDischargedEnergy"
                | "effectiveChargeCurrentLimit"
                | "effectiveDischargeCurrentLimit"
                | "nextChargeEnergyToAdd"
                | "currentLimit" => {
                    number(v, 0.0, f64::MAX)?;
                }
                "sessionDuration" | "remainingDuration" => {
                    seconds(v)?;
                }
                "errors" => ensure!(
                    v.as_array().is_some_and(|a| a
                        .iter()
                        .all(|v| v.as_str().is_some_and(|s| !s.is_empty()))),
                    "Invalid charging errors"
                ),
                "price" => {
                    ensure!(
                        number(v, -9007199254740991.0, 9007199254740991.0)?.fract() == 0.0,
                        "Price must be integer"
                    );
                }
                "priceDecimalPlaces" => {
                    ensure!(
                        number(v, 0.0, 255.0)?.fract() == 0.0,
                        "Price scale must be integer"
                    );
                }
                "priceLevel" | "gridIntensity" | "localIntensity" | "power" => {
                    number(v, -f64::MAX, f64::MAX)?;
                }
                "gridLevel" => selection(
                    "gridLevels",
                    v,
                    &meta("data.electricityCarbonIntensityAttributes")?,
                )?,
                "localLevel" => selection(
                    "localLevels",
                    v,
                    &meta("data.electricityCarbonIntensityAttributes")?,
                )?,
                "currency" => ensure!(
                    v.as_str()
                        .is_some_and(|s| s.len() == 3 && s.bytes().all(|c| c.is_ascii_uppercase())),
                    "Invalid currency"
                ),
                "description" => ensure!(
                    v.as_str().is_some_and(|s| !s.is_empty()),
                    "Invalid price description"
                ),
                _ => bail!("Unsupported energy observation"),
            }
        } else {
            ensure!(k != "errors", "Fault list must be an array");
        }
    }

    if cap == "state.electricityPrice" && !r["price"].is_null() {
        ensure!(
            !r["currency"].is_null() && !r["priceDecimalPlaces"].is_null(),
            "Monetary prices require currency and scale"
        );
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_pairs_clock_expiry_and_cancellation_do_not_guess_support() {
        let mut a = defaults(ENERGY_MANAGER_V1);
        let bad = json!({"power":1000,"duration":duration(300.0)});
        assert!(!read(
            ENERGY_MANAGER_V1,
            &a,
            "data.powerAdjustmentCheck",
            bad.as_object().unwrap()
        )
        .unwrap()["allowed"]
            .as_bool()
            .unwrap());
        let before = a.clone();
        assert!(command(
            ENERGY_MANAGER_V1,
            &mut a,
            "command.requestPowerAdjustment",
            bad.as_object().unwrap()
        )
        .is_err());
        assert_eq!(a, before);
        command(
            ENERGY_MANAGER_V1,
            &mut a,
            "command.requestPowerAdjustment",
            json!({"power":1000.5,"duration":duration(30.0)})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        advance(&mut a, 29.5).unwrap();
        assert_eq!(a["adjustment"]["activity"], "active");
        advance(&mut a, 0.5).unwrap();
        assert_eq!(a["adjustment"]["activity"], "idle");
        assert!(advance(&mut a, 10.0).unwrap().events.is_empty());
    }
    #[test]
    fn permission_does_not_claim_charging_and_price_scale_and_preferences_are_independent() {
        let mut a = defaults(EV_CHARGER_V1);
        command(
            EV_CHARGER_V1,
            &mut a,
            "command.evChargerControl",
            json!({"command":"enableCharging","currentLimit":20.5})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(a["ev"]["state"], "waiting");
        assert_eq!(a["ev"]["permissionState"], "enabled");
        let mut p = defaults(ENERGY_TARIFF_V1);
        let before = p.clone();
        assert!(observe(
            ENERGY_TARIFF_V1,
            &mut p,
            "state.electricityPrice",
            json!({"price":1.5}).as_object().unwrap()
        )
        .is_err());
        assert_eq!(p, before);
        observe(
            ENERGY_TARIFF_V1,
            &mut p,
            "state.electricityPrice",
            json!({"price":-20}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(p["price"]["priceDecimalPlaces"], 3);
    }
}
