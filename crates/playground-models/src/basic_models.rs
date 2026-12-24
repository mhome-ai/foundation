//! Small independent measurement and physical-control fixtures.
use super::*;
use anyhow::bail;

pub const SENSOR_STATION_V1: &str = "playground.sensor.station.v1";
pub const CONTROL_PANEL_V1: &str = "playground.control.panel.v1";
pub fn supported(model: &str) -> bool {
    [SENSOR_STATION_V1, CONTROL_PANEL_V1].contains(&model)
}
pub fn defaults(model: &str) -> Map<String, Value> {
    if model == SENSOR_STATION_V1 {
        object_map(json!({"online":true,"flowRate":1.25,"pressure":101.325,"soilMoisture":45,"freezeState":"notDetected","rainState":"notDetected","freezeSensitivity":2,"rainSensitivity":2})).unwrap()
    } else {
        object_map(json!({"online":true,"position":"up","positions":["up","down"],"mode":"unlocked","reportableModes":["unlocked","locked"],"selectableModes":["unlocked","locked"],"identifySeconds":0})).unwrap()
    }
}
pub fn capabilities(model: &str) -> Vec<String> {
    let caps: &[&str] = if model == SENSOR_STATION_V1 {
        &[
            "state.flowRate",
            "state.pressure",
            "state.soilMoisture",
            "state.freezeDetection",
            "state.rainDetection",
            "data.freezeDetectionAttributes",
            "state.freezeDetectionSetting",
            "command.freezeDetectionSetting",
            "data.rainDetectionAttributes",
            "state.rainDetectionSetting",
            "command.rainDetectionSetting",
        ]
    } else {
        &[
            "state.buttonPosition",
            "data.buttonPositionAttributes",
            "state.controlLock",
            "data.controlLockAttributes",
            "command.setControlLock",
            "command.identify",
        ]
    };
    caps.iter().map(|c| c.to_string()).collect()
}
pub fn discovery(model: &str, attrs: &Map<String, Value>, cap: &str) -> Result<Map<String, Value>> {
    ensure!(
        capabilities(model).iter().any(|c| c == cap),
        "Unsupported measurement/control capability"
    );
    match cap {
        "data.rainDetectionAttributes"
        | "state.rainDetectionSetting"
        | "command.rainDetectionSetting"
        | "data.freezeDetectionAttributes"
        | "state.freezeDetectionSetting"
        | "command.freezeDetectionSetting" => settings::attributes(attrs, cap),
        "data.buttonPositionAttributes" => {
            object_map(json!({"positions":value_attr(attrs,"positions")?}))
        }
        "data.controlLockAttributes" => object_map(
            json!({"reportableModes":value_attr(attrs,"reportableModes")?,"selectableModes":value_attr(attrs,"selectableModes")?}),
        ),
        _ => Ok(Map::new()),
    }
}
pub fn state(model: &str, attrs: &Map<String, Value>, cap: &str) -> Result<Map<String, Value>> {
    ensure!(
        capabilities(model).iter().any(|c| c == cap),
        "Unsupported measurement/control capability"
    );
    if cap.starts_with("data.") {
        return discovery(model, attrs, cap);
    }
    let (field, key) = observation(cap)?;
    let value = value_attr(attrs, key)?;
    if field == "sensitivity" {
        return object_map(json!({"sensitivity":settings::sensitivity(Some(&value))?}));
    }
    if !value.is_null() {
        match cap {
            "state.freezeDetection" | "state.rainDetection" => ensure!(
                value
                    .as_str()
                    .is_some_and(|s| ["detected", "notDetected", "unknown"].contains(&s)),
                "Invalid detection state"
            ),
            "state.buttonPosition" => ensure_in_string_list(
                attrs,
                "positions",
                value.as_str().ok_or_else(|| anyhow!("Invalid position"))?,
            )?,
            "state.controlLock" => ensure_in_string_list(
                attrs,
                "reportableModes",
                value
                    .as_str()
                    .ok_or_else(|| anyhow!("Invalid control lock"))?,
            )?,
            _ => {
                let number = value
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| anyhow!("Invalid measurement"))?;
                if cap == "state.soilMoisture" {
                    ensure!((0.0..=100.0).contains(&number), "Invalid soil moisture");
                }
            }
        }
    }
    object_map(json!({field:value}))
}
fn observation(cap: &str) -> Result<(&'static str, &'static str)> {
    Ok(match cap {
        "state.flowRate" => ("flowRate", "flowRate"),
        "state.pressure" => ("pressure", "pressure"),
        "state.soilMoisture" => ("soilMoisture", "soilMoisture"),
        "state.freezeDetection" => ("state", "freezeState"),
        "state.rainDetection" => ("state", "rainState"),
        "state.buttonPosition" => ("position", "position"),
        "state.controlLock" => ("mode", "mode"),
        "state.freezeDetectionSetting" => ("sensitivity", "freezeSensitivity"),
        "state.rainDetectionSetting" => ("sensitivity", "rainSensitivity"),
        _ => bail!("Unsupported observation"),
    })
}
pub fn observe(
    model: &str,
    attrs: &mut Map<String, Value>,
    cap: &str,
    input: &Map<String, Value>,
) -> Result<()> {
    let (field, key) = observation(cap)?;
    ensure!(
        input.len() == 1 && input.contains_key(field),
        "Invalid observation fields"
    );
    let mut next = attrs.clone();
    next.insert(key.into(), input[field].clone());
    state(model, &next, cap)?;
    *attrs = next;
    Ok(())
}
pub fn command(
    model: &str,
    attrs: &mut Map<String, Value>,
    cap: &str,
    input: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        capabilities(model).iter().any(|c| c == cap),
        "Unsupported control capability"
    );
    match cap {
        "command.rainDetectionSetting" | "command.freezeDetectionSetting" => {
            let report = if cap == "command.rainDetectionSetting" {
                "state.rainDetectionSetting"
            } else {
                "state.freezeDetectionSetting"
            };
            observe(model, attrs, report, input)?;
            Ok(CommandOutcome::with_event(
                report,
                json!(state(model, attrs, report)?),
            ))
        }
        "command.setControlLock" => {
            ensure!(input.len() == 1, "Specify only the control-lock mode");
            let mode = required_string(input, "mode")?;
            ensure_in_string_list(attrs, "selectableModes", &mode)?;
            let mut next = attrs.clone();
            next.insert("mode".into(), json!(mode));
            let report = state(model, &next, "state.controlLock")?;
            *attrs = next;
            Ok(CommandOutcome::with_event(
                "state.controlLock",
                json!(report),
            ))
        }
        "command.identify" => {
            ensure!(
                input.keys().all(|k| k == "duration"),
                "Invalid identification fields"
            );
            let seconds = match input.get("duration") {
                None => 5.0,
                Some(value) => duration_seconds(Some(value))
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .ok_or_else(|| anyhow!("Invalid identification duration"))?,
            };
            attrs.insert("identifySeconds".into(), json!(seconds));
            Ok(CommandOutcome::no_response())
        }
        _ => bail!("Unsupported control operation"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_measurements_and_control_selection_preserve_identity_and_reject_invalid_updates()
    {
        let mut attrs = defaults(SENSOR_STATION_V1);
        observe(
            SENSOR_STATION_V1,
            &mut attrs,
            "state.pressure",
            json!({"pressure":-0.5}).as_object().unwrap(),
        )
        .unwrap();
        observe(
            SENSOR_STATION_V1,
            &mut attrs,
            "state.flowRate",
            json!({"flowRate":null}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(
            state(SENSOR_STATION_V1, &attrs, "state.pressure").unwrap()["pressure"],
            -0.5
        );
        let before = attrs.clone();
        assert!(observe(
            SENSOR_STATION_V1,
            &mut attrs,
            "state.soilMoisture",
            json!({"soilMoisture":101}).as_object().unwrap()
        )
        .is_err());
        assert_eq!(attrs, before);
        let mut panel = defaults(CONTROL_PANEL_V1);
        panel.insert("selectableModes".into(), json!(["locked"]));
        assert!(command(
            CONTROL_PANEL_V1,
            &mut panel,
            "command.setControlLock",
            json!({"mode":"unlocked"}).as_object().unwrap()
        )
        .is_err());
        command(
            CONTROL_PANEL_V1,
            &mut panel,
            "command.setControlLock",
            json!({"mode":"locked"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(
            state(CONTROL_PANEL_V1, &panel, "state.buttonPosition").unwrap()["position"],
            "up"
        );
        command(
            CONTROL_PANEL_V1,
            &mut panel,
            "command.identify",
            &Map::new(),
        )
        .unwrap();
        assert_eq!(panel["identifySeconds"], 5.0);
    }
}
