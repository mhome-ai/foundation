//! Robot jobs and individually selected consumables. Names remain device-local.
use super::*;
use anyhow::bail;
pub const VACUUM_V1: &str = "playground.vacuum.cleaner.v1";
pub fn supported(model: &str) -> bool {
    model == VACUUM_V1
}
pub fn capabilities() -> Vec<String> {
    [
        "state.vacuum",
        "state.vacuumSetting",
        "state.vacuumPose",
        "state.vacuumAreaProgress",
        "data.vacuumAttributes",
        "data.vacuumAreas",
        "data.vacuumMap",
        "command.vacuumControl",
        "command.vacuumSetting",
        "command.vacuumSkipArea",
        "command.vacuumCleanAreas",
        "data.consumables",
        "data.consumableAttributes",
        "state.consumable",
        "command.resetConsumable",
    ]
    .iter()
    .map(|v| v.to_string())
    .collect()
}
pub fn parameterized(cap: &str) -> bool {
    matches!(cap, "state.consumable" | "data.consumableAttributes")
}
pub fn defaults() -> Map<String, Value> {
    object_map(json!({"online":true,"vacuumState":"docked","errors":[],"cleaningMode":"vacuum","program":"auto","suction":"normal","waterFlow":"off","areas":[{"id":"living","name":"Living room"},{"id":"kitchen","name":"Kitchen"}],"selectedAreas":[],"skippedAreas":[],"consumables":{"hepaFilter":{"remaining":75,"state":"normal","installed":true},"activatedCarbonFilter":{"remaining":20,"state":"warning","installed":true}},"pose":{"localization":"unlocalized","receivedAt":{"_type":"Timestamp","value":1796688000000_u64}},"mapContent":{"schemaVersion":1,"deviceUid":"","mapId":"playground-map","frameId":"playground-frame","coordinateSystem":{"unit":"m","xAxis":"right","yAxis":"up","angleUnit":"rad","angleDirection":"counterclockwise","angleZeroAxis":"+x"},"requiredLayerIds":["rooms"],"layers":[{"id":"rooms","kind":"regions","data":{"regions":[]}}]}})).unwrap()
}
fn catalog() -> Value {
    json!({"supportedStates":["errors","cleaningAreas","pendingAreas","skippedAreas","cleaningMode","program","suction","waterFlow"],"supportedCommands":["start","cleanAll","pause","stop","returnToDock","locate"],"supportedSettings":["cleaningMode","program","suction","waterFlow"],"availableCleaningModes":["vacuum","mop","vacuumAndMop"],"availablePrograms":["auto","edge"],"availableSuctionLevels":["quiet","normal","turbo"],"availableWaterFlowLevels":["off","low","high"]})
}
fn consumable<'a>(
    attrs: &'a Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<&'a Map<String, Value>> {
    let name = required_string(request, "consumable")?;
    attrs
        .get("consumables")
        .and_then(|v| v.get(&name))
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("Unknown consumable"))
}
pub fn discovery(
    a: &Map<String, Value>,
    cap: &str,
    r: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    match cap {
        "state.vacuum"
        | "state.vacuumSetting"
        | "state.vacuumAreaProgress"
        | "command.vacuumControl"
        | "command.vacuumSetting"
        | "data.vacuumAttributes" => object_map(catalog()),
        "state.consumable" | "command.resetConsumable" if r.contains_key("consumable") => {
            read(a, "data.consumableAttributes", r)
        }
        _ => Ok(Map::new()),
    }
}
// In the simulator the first unfinished area is active. Physical location and
// completion times are deliberately not inferred from the selection.
fn area_progress(attrs: &Map<String, Value>) -> Result<Map<String, Value>> {
    let catalog = read(attrs, "data.vacuumAreas", &Map::new())?;
    let rows = catalog["areas"].as_array().unwrap();
    let lookup = |id: &Value| {
        rows.iter()
            .find(|row| row["id"] == *id)
            .cloned()
            .ok_or_else(|| anyhow!("Unknown or stale-map cleaning area"))
    };
    let skipped = attrs["skippedAreas"]
        .as_array()
        .ok_or_else(|| anyhow!("Invalid skipped areas"))?
        .iter()
        .map(lookup)
        .collect::<Result<Vec<_>>>()?;
    let mut queue = Vec::new();
    if matches!(attrs["vacuumState"].as_str(), Some("cleaning" | "paused")) {
        let selection = attrs["selectedAreas"]
            .as_array()
            .ok_or_else(|| anyhow!("Invalid selection"))?;
        queue = if selection.is_empty() {
            rows.clone()
        } else {
            selection.iter().map(lookup).collect::<Result<Vec<_>>>()?
        };
        queue.retain(|row| !skipped.contains(row));
    }
    let active = usize::from(attrs["vacuumState"] == "cleaning" && !queue.is_empty());
    let (cleaning, pending) = queue.split_at(active);
    object_map(json!({"cleaningAreas":cleaning,"pendingAreas":pending,"skippedAreas":skipped}))
}

pub fn read(
    attrs: &Map<String, Value>,
    cap: &str,
    request: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    let out = match cap {
        "data.vacuumAttributes" => object_map(catalog()),
        "data.vacuumAreas" => {
            let rows = attrs["areas"]
                .as_array()
                .ok_or_else(|| anyhow!("Invalid cleaning catalog"))?;
            let map = attrs["mapContent"]["mapId"]
                .as_str()
                .ok_or_else(|| anyhow!("Missing map identity"))?;
            let areas = rows
                .iter()
                .map(|row| json!({"id":json!([map,row["id"]]).to_string(),"name":row["name"]}))
                .collect::<Vec<_>>();
            object_map(json!({"areas":areas}))
        }
        "state.vacuumAreaProgress" => area_progress(attrs),
        "data.vacuumMap" => object_map(json!({"mapContent":value_attr(attrs,"mapContent")?})),
        "state.vacuum" => object_map(
            json!({"state":value_attr(attrs,"vacuumState")?,"errors":value_attr(attrs,"errors")?}),
        ),
        "state.vacuumSetting" => Ok(["cleaningMode", "program", "suction", "waterFlow"]
            .iter()
            .map(|k| Ok((k.to_string(), value_attr(attrs, k)?)))
            .collect::<Result<_>>()?),
        "state.vacuumPose" => object_attr(attrs, "pose"),
        "data.consumables" => object_map(
            json!({"consumables":attrs.get("consumables").and_then(Value::as_object).ok_or_else(||anyhow!("Missing consumables"))?.keys().collect::<Vec<_>>()}),
        ),
        "data.consumableAttributes" => {
            consumable(attrs, request)?;
            object_map(
                json!({"supportedStates":["remaining","state","installed"],"supportedCommands":["reset"],"maintenanceStates":["normal","warning","critical"]}),
            )
        }
        "state.consumable" => Ok(consumable(attrs, request)?.clone()),
        _ if cap.starts_with("command.") && capabilities().iter().any(|c| c == cap) => {
            Ok(Map::new())
        }
        _ => bail!("Unsupported robot observation"),
    }?;
    match cap {
        "state.vacuum" => {
            let v = &out["state"];
            ensure!(
                v.is_null()
                    || v.as_str().is_some_and(|s| [
                        "idle",
                        "cleaning",
                        "paused",
                        "returning",
                        "docked",
                        "mapping",
                        "updatingMap",
                        "emptyingDustbin",
                        "washingMop",
                        "dryingMop",
                        "fillingWater",
                        "off",
                        "error",
                        "unknown"
                    ]
                    .contains(&s)),
                "Invalid vacuum activity"
            );
            ensure!(
                out["errors"]
                    .as_array()
                    .is_some_and(|v| v.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty()))),
                "Invalid vacuum faults"
            );
        }
        "state.vacuumSetting" => {
            ensure!(
                out.values()
                    .all(|v| v.is_null() || v.as_str().is_some_and(|s| !s.is_empty())),
                "Invalid cleaning setting feedback"
            );
        }
        "state.vacuumPose" => validate_pose(&out)?,
        "data.vacuumAreas" => {
            let areas = out["areas"]
                .as_array()
                .ok_or_else(|| anyhow!("Invalid cleaning areas"))?;
            let mut ids = std::collections::BTreeSet::new();
            ensure!(
                areas.iter().all(|row| row["id"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty() && ids.insert(id))
                    && row["name"]
                        .as_str()
                        .is_some_and(|name| !name.trim().is_empty())),
                "Invalid cleaning area identity or name"
            );
        }
        "data.vacuumMap" => ensure!(out["mapContent"].is_object(), "Invalid map fixture"),
        "state.consumable" => validate_consumable(&out)?,
        "data.consumables" => {
            for (name, v) in attrs["consumables"].as_object().unwrap() {
                ensure!(!name.is_empty(), "Empty consumable name");
                validate_consumable(
                    v.as_object()
                        .ok_or_else(|| anyhow!("Invalid consumable fixture"))?,
                )?;
            }
        }
        _ => {}
    }
    Ok(out)
}

fn clear_area_job(attrs: &mut Map<String, Value>) {
    attrs.insert("skippedAreas".into(), json!([]));
    attrs.insert("selectedAreas".into(), json!([]));
}

fn new_cleaning_job(previous: &Value) -> bool {
    previous != "paused" && previous != "cleaning"
}

pub fn command(
    attrs: &mut Map<String, Value>,
    cap: &str,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let mut next = attrs.clone();
    let report = match cap {
        "command.vacuumSetting" => {
            ensure!(!request.is_empty(), "Specify cleaning settings");
            let choices = catalog();
            for (field, value) in request {
                let key = match field.as_str() {
                    "cleaningMode" => "availableCleaningModes",
                    "program" => "availablePrograms",
                    "suction" => "availableSuctionLevels",
                    "waterFlow" => "availableWaterFlowLevels",
                    _ => bail!("Unsupported cleaning setting"),
                };
                ensure!(
                    choices[key].as_array().unwrap().contains(value),
                    "Unsupported setting value"
                );
                next.insert(field.clone(), value.clone());
            }
            "state.vacuumSetting"
        }
        "command.vacuumCleanAreas" => {
            ensure!(request.len() == 1, "Invalid area request");
            let values = request
                .get("areas")
                .and_then(Value::as_array)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| anyhow!("Select cleaning areas"))?;
            let mut seen = std::collections::BTreeSet::new();
            for value in values {
                let key: (String, String) =
                    serde_json::from_str(value.as_str().ok_or_else(|| anyhow!("Invalid area ID"))?)
                        .map_err(|_| anyhow!("Invalid cleaning area identity"))?;
                ensure!(
                    attrs["mapContent"]["mapId"] == key.0
                        && seen.insert(key.1.clone())
                        && attrs["areas"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|row| row["id"] == key.1),
                    "Unknown, stale-map or duplicate area"
                );
            }
            next.insert("skippedAreas".into(), json!([]));
            next.insert("selectedAreas".into(), json!(values));
            next.insert("vacuumState".into(), json!("cleaning"));
            "state.vacuum"
        }
        "command.vacuumSkipArea" => {
            ensure!(
                request.len() == 1 && attrs["vacuumState"] == "cleaning",
                "Expected a running area job"
            );
            let target = required_string(request, "area")?;
            let progress = area_progress(attrs)?;
            let available = ["cleaningAreas", "pendingAreas"]
                .into_iter()
                .flat_map(|field| progress[field].as_array().unwrap().iter());
            ensure!(
                available.clone().any(|row| row["id"] == target),
                "Area is not in this job or was already skipped"
            );
            next.get_mut("skippedAreas")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| anyhow!("Invalid skipped areas"))?
                .push(json!(target));
            if available.count() == 1 {
                next.insert("vacuumState".into(), json!("idle"));
            }
            "state.vacuum"
        }
        "command.vacuumControl" => {
            ensure!(request.len() == 1, "Invalid vacuum control");
            let action = required_string(request, "command")?;
            let state = match action.as_str() {
                "start" | "cleanAll" => "cleaning",
                "pause" => {
                    ensure!(
                        attrs["vacuumState"] == "cleaning",
                        "No cleaning job to pause"
                    );
                    "paused"
                }
                "stop" => "idle",
                "returnToDock" => "returning",
                "locate" => {
                    next.insert("located".into(), json!(true));
                    *attrs = next;
                    return Ok(CommandOutcome::no_response());
                }
                _ => bail!("Unsupported vacuum action"),
            };
            if action == "cleanAll"
                || (action == "start" && new_cleaning_job(&attrs["vacuumState"]))
            {
                clear_area_job(&mut next);
            }
            next.insert("vacuumState".into(), json!(state));
            "state.vacuum"
        }
        "command.resetConsumable" => {
            ensure!(request.len() == 1, "Invalid consumable reset");
            consumable(attrs, request)?;
            let name = required_string(request, "consumable")?;
            next.get_mut("consumables").unwrap()[name.clone()]["remaining"] = json!(100);
            next.get_mut("consumables").unwrap()[name]["state"] = json!("normal");
            *attrs = next;
            return Ok(CommandOutcome::no_response());
        }
        _ => bail!("Unsupported robot command"),
    };
    let state = read(&next, report, &Map::new())?;
    *attrs = next;
    Ok(CommandOutcome::with_event(report, json!(state)))
}
pub fn observe(
    attrs: &mut Map<String, Value>,
    cap: &str,
    input: &Map<String, Value>,
) -> Result<()> {
    let mut next = attrs.clone();
    match cap {
        "state.vacuum" => {
            ensure!(
                !input.is_empty()
                    && input
                        .keys()
                        .all(|k| ["state", "errors"].contains(&k.as_str())),
                "Invalid vacuum observation"
            );
            if let Some(v) = input.get("state") {
                ensure!(
                    v.is_null()
                        || v.as_str().is_some_and(|s| [
                            "idle",
                            "cleaning",
                            "paused",
                            "returning",
                            "docked",
                            "mapping",
                            "updatingMap",
                            "emptyingDustbin",
                            "washingMop",
                            "dryingMop",
                            "fillingWater",
                            "off",
                            "error",
                            "unknown"
                        ]
                        .contains(&s)),
                    "Invalid vacuum activity"
                );
                if v == "cleaning" && new_cleaning_job(&attrs["vacuumState"]) {
                    clear_area_job(&mut next);
                }
                next.insert("vacuumState".into(), v.clone());
            }
            if let Some(v) = input.get("errors") {
                ensure!(
                    v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
                    "Invalid faults"
                );
                next.insert("errors".into(), v.clone());
            }
        }
        "state.vacuumSetting" => {
            ensure!(
                !input.is_empty()
                    && input
                        .keys()
                        .all(|k| ["cleaningMode", "program", "suction", "waterFlow"]
                            .contains(&k.as_str())),
                "Invalid cleaning setting feedback"
            );
            for (k, v) in input {
                ensure!(
                    v.is_null() || v.as_str().is_some_and(|s| !s.is_empty()),
                    "Invalid cleaning setting feedback"
                );
                next.insert(k.clone(), v.clone());
            }
        }
        "state.vacuumPose" => {
            validate_pose(input)?;
            next.insert("pose".into(), json!(input));
        }
        "state.consumable" => {
            let selected = required_string(input, "consumable")?;
            let query = object_map(json!({"consumable": selected}))?;
            consumable(attrs, &query)?;
            ensure!(
                input.len() > 1
                    && input
                        .keys()
                        .all(|k| ["consumable", "remaining", "state", "installed"]
                            .contains(&k.as_str())),
                "Invalid consumable observation"
            );
            for (key, value) in input.iter().filter(|(key, _)| key.as_str() != "consumable") {
                ensure!(
                    value.is_null()
                        || match key.as_str() {
                            "remaining" => value
                                .as_f64()
                                .is_some_and(|n| n.is_finite() && (0.0..=100.0).contains(&n)),
                            "state" => value
                                .as_str()
                                .is_some_and(|s| ["normal", "warning", "critical"].contains(&s)),
                            "installed" => value.is_boolean(),
                            _ => false,
                        },
                    "Invalid consumable observation value"
                );
                next.get_mut("consumables").unwrap()[selected.clone()][key.clone()] = value.clone();
            }
        }
        _ => bail!("Observation requires a supported robot state"),
    }
    if cap == "state.consumable" {
        let q = object_map(json!({"consumable":input["consumable"]}))?;
        read(&next, cap, &q)?;
    } else {
        read(&next, cap, &Map::new())?;
    }
    *attrs = next;
    Ok(())
}
fn validate_consumable(v: &Map<String, Value>) -> Result<()> {
    ensure!(
        v.len() == 3
            && ["remaining", "state", "installed"]
                .iter()
                .all(|k| v.contains_key(*k)),
        "Incomplete consumable fixture"
    );
    for (k, v) in v {
        ensure!(
            v.is_null()
                || match k.as_str() {
                    "remaining" => v
                        .as_f64()
                        .is_some_and(|n| n.is_finite() && (0.0..=100.0).contains(&n)),
                    "state" => v
                        .as_str()
                        .is_some_and(|s| ["normal", "warning", "critical"].contains(&s)),
                    "installed" => v.is_boolean(),
                    _ => false,
                },
            "Invalid consumable fixture"
        );
    }
    Ok(())
}
fn validate_pose(input: &Map<String, Value>) -> Result<()> {
    ensure!(
        input.keys().all(|k| [
            "localization",
            "receivedAt",
            "mapId",
            "frameId",
            "xM",
            "yM",
            "headingRad",
            "observedAt"
        ]
        .contains(&k.as_str())),
        "Unknown pose fields"
    );
    let loc = input
        .get("localization")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Missing localization"))?;
    ensure!(
        ["localized", "unlocalized", "unknown"].contains(&loc),
        "Invalid localization"
    );
    ensure!(
        input.get("receivedAt").is_some(),
        "Missing observation time"
    );
    if loc == "localized" {
        for key in ["mapId", "frameId"] {
            ensure!(
                input
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.is_empty()),
                "Missing localized frame identity"
            );
        }
        for key in ["xM", "yM"] {
            ensure!(
                input
                    .get(key)
                    .and_then(Value::as_f64)
                    .is_some_and(f64::is_finite),
                "Invalid localized coordinate"
            );
        }
    } else {
        ensure!(
            !input.contains_key("xM")
                && !input.contains_key("yM")
                && !input.contains_key("headingRad"),
            "Unlocalized observation cannot carry position"
        );
    }
    if let Some(time) = input.get("observedAt") {
        ensure!(
            time["_type"] == "Timestamp"
                && time["value"]
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n >= 0.),
            "Invalid source observation time"
        );
    }
    if let Some(heading) = input.get("headingRad") {
        ensure!(
            heading
                .as_f64()
                .is_some_and(|v| v.is_finite() && (0.0..std::f64::consts::TAU).contains(&v)),
            "Invalid heading"
        );
    }
    ensure!(
        input["receivedAt"]["_type"] == "Timestamp"
            && input["receivedAt"]["value"]
                .as_f64()
                .is_some_and(|v| v.is_finite() && v >= 0.0),
        "Invalid observation time"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn job_queue_skips_only_live_areas_and_never_restarts_when_exhausted() {
        let mut attrs = defaults();
        let rows = read(&attrs, "data.vacuumAreas", &Map::new()).unwrap();
        let a = &rows["areas"][0];
        let b = &rows["areas"][1];
        let skip = |attrs: &mut Map<String, Value>, row: &Value| {
            command(
                attrs,
                "command.vacuumSkipArea",
                json!({"area":row["id"]}).as_object().unwrap(),
            )
        };
        assert!(skip(&mut attrs, a).is_err());
        command(
            &mut attrs,
            "command.vacuumCleanAreas",
            json!({"areas":[b["id"],a["id"]]}).as_object().unwrap(),
        )
        .unwrap();
        let progress = read(&attrs, "state.vacuumAreaProgress", &Map::new()).unwrap();
        assert_eq!(progress["cleaningAreas"], json!([b]));
        assert_eq!(progress["pendingAreas"], json!([a]));
        skip(&mut attrs, b).unwrap();
        let before = attrs.clone();
        for bad in [b, &json!({"id":"stale"})] {
            assert!(skip(&mut attrs, bad).is_err());
        }
        assert_eq!(attrs, before);
        let progress = area_progress(&attrs).unwrap();
        assert_eq!(progress["cleaningAreas"], json!([a]));
        assert_eq!(progress["skippedAreas"], json!([b]));
        skip(&mut attrs, a).unwrap();
        assert_eq!(attrs["vacuumState"], "idle");
        command(
            &mut attrs,
            "command.vacuumControl",
            json!({"command":"cleanAll"}).as_object().unwrap(),
        )
        .unwrap();
        skip(&mut attrs, b).unwrap();
        assert_eq!(area_progress(&attrs).unwrap()["cleaningAreas"], json!([a]));
        attrs["mapContent"]["mapId"] = json!("another");
        assert!(skip(&mut attrs, a).is_err());
    }

    #[test]
    fn area_labels_can_repeat_and_change_but_map_identity_cannot() {
        let mut attrs = defaults();
        attrs["areas"] = json!([{"id":"a","name":"Room"},{"id":"b","name":"Room"}]);
        let first = read(&attrs, "data.vacuumAreas", &Map::new()).unwrap()["areas"][0].clone();
        attrs["areas"][0]["name"] = json!("Renamed");
        assert_eq!(
            read(&attrs, "data.vacuumAreas", &Map::new()).unwrap()["areas"][0]["id"],
            first["id"]
        );
        command(
            &mut attrs,
            "command.vacuumCleanAreas",
            json!({"areas":[first["id"]]}).as_object().unwrap(),
        )
        .unwrap();
        attrs["mapContent"]["mapId"] = json!("replacement-map");
        for values in [
            json!([first["id"]]),
            json!(["Room"]),
            json!(["[]"]),
            json!([json!(["replacement-map", "a"]).to_string(), "bad"]),
        ] {
            let before = attrs.clone();
            assert!(command(
                &mut attrs,
                "command.vacuumCleanAreas",
                json!({"areas":values}).as_object().unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
    }
    #[test]
    fn selection_settings_and_consumable_resets_are_atomic_and_device_local() {
        let mut a = defaults();
        let mut b = defaults();
        command(
            &mut a,
            "command.vacuumCleanAreas",
            json!({"areas":[json!(["playground-map","kitchen"]).to_string()]})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        let before = a.clone();
        assert!(command(
            &mut a,
            "command.vacuumCleanAreas",
            json!({"areas":[json!(["playground-map","kitchen"]).to_string(), "missing"]})
                .as_object()
                .unwrap()
        )
        .is_err());
        assert_eq!(a, before);
        command(
            &mut a,
            "command.vacuumControl",
            json!({"command":"pause"}).as_object().unwrap(),
        )
        .unwrap();
        command(
            &mut a,
            "command.vacuumControl",
            json!({"command":"start"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(
            a["selectedAreas"],
            json!([json!(["playground-map", "kitchen"]).to_string()])
        );
        command(
            &mut a,
            "command.vacuumControl",
            json!({"command":"cleanAll"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(a["selectedAreas"], json!([]));
        let req = json!({"consumable":"hepaFilter"});
        command(&mut a, "command.resetConsumable", req.as_object().unwrap()).unwrap();
        assert_eq!(
            read(&a, "state.consumable", req.as_object().unwrap()).unwrap()["remaining"],
            100
        );
        assert_eq!(
            read(&b, "state.consumable", req.as_object().unwrap()).unwrap()["remaining"],
            75
        );
        assert!(read(
            &b,
            "data.consumableAttributes",
            json!({"consumable":"missing"}).as_object().unwrap()
        )
        .is_err());
        let old = b.clone();
        assert!(command(
            &mut b,
            "command.vacuumSetting",
            json!({"suction":"turbo","waterFlow":"invalid"})
                .as_object()
                .unwrap()
        )
        .is_err());
        assert_eq!(b, old);
    }
}
