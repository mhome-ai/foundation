//! Camera controls and detections without pretending to supply a media transport.
use super::*;
use anyhow::bail;
pub const CAMERA_V1: &str = "playground.camera.controls.v1";
pub fn capabilities() -> Vec<String> {
    [
        "data.videoZones",
        "data.videoZoneAttributes",
        "data.videoZoneCreationAttributes",
        "command.createVideoZone",
        "command.updateVideoZone",
        "command.removeVideoZone",
        "command.setVideoZoneDetection",
        "event.videoZoneDetection",
        "state.videoZoneSetting",
        "command.capturePrivacy",
        "command.imageSetting",
        "command.microphoneSetting",
        "command.speakerSetting",
        "command.ptzControl",
        "command.createPtzPreset",
        "command.replacePtzPreset",
        "command.removePtzPreset",
        "command.statusLightSetting",
        "state.statusLightSetting",
        "data.statusLightAttributes",
        "command.localRecordingSetting",
        "state.localRecordingSetting",
        "data.localRecordingAttributes",
        "command.setVideoViewport",
        "data.audioDetectionAttributes",
        "data.capturePrivacyAttributes",
        "data.imageSettingAttributes",
        "data.microphoneAttributes",
        "data.speakerAttributes",
        "data.objectDetectionAttributes",
        "data.ptzAttributes",
        "data.videoViewportAttributes",
        "event.audioDetection",
        "state.capturePrivacy",
        "state.imageSetting",
        "state.microphoneSetting",
        "state.speakerSetting",
        "state.objectDetection",
        "state.videoViewport",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}
pub fn defaults() -> Map<String, Value> {
    object_map(json!({"online":true,"videoZones":video_zones::defaults(),"privacy":{"mode":"off","liveMode":"off","recordingMode":"off","hardwareMode":"off"},"image":{"nightVisionMode":"auto","illuminationMode":"auto","mirrorMode":"off","flipMode":"off","hdrMode":"off","rotation":0},"statusLight":{"mode":"on","brightnessLevel":"medium"},"localRecording":{"videoRecordingMode":"off","snapshotRecordingMode":"off"},"nextPreset":1,"presets":[{"id":"home","name":"Home","position":{"pan":0,"tilt":0,"zoom":1}},{"id":"door","name":"Door","position":{"pan":45,"tilt":-10,"zoom":2}}],"microphone":{"muteState":"unmute","volume":65},"speaker":{"muteState":"unmute","volume":50},"viewport":{"x":0,"y":0,"width":100,"height":100},"detections":[],"audioDetection":{"occurred":true,"detectionType":"glassBreak","confidence":0.9},"ptz":{"pan":0,"tilt":0,"zoom":1}})).unwrap()
}
fn group(c: &str) -> Result<&'static str> {
    Ok(match c {
        "state.capturePrivacy" | "command.capturePrivacy" => "privacy",
        "state.statusLightSetting" | "command.statusLightSetting" => "statusLight",
        "state.localRecordingSetting" | "command.localRecordingSetting" => "localRecording",
        "state.imageSetting" | "command.imageSetting" => "image",
        "state.microphoneSetting" | "command.microphoneSetting" => "microphone",
        "state.speakerSetting" | "command.speakerSetting" => "speaker",
        "state.videoViewport" | "command.setVideoViewport" => "viewport",
        "event.audioDetection" => "audioDetection",
        _ => bail!("Unsupported camera control"),
    })
}
fn choices(key: &str) -> Value {
    match key {
        "nightVisionMode" | "illuminationMode" => json!(["off", "on", "auto"]),
        "brightnessLevel" => json!(["auto", "low", "medium", "high"]),
        "rotation" => json!([0, 90, 180, 270]),
        "muteState" => json!(["mute", "unmute"]),
        _ => json!(["off", "on"]),
    }
}
fn catalog(fields: &[&str], writable: &[&str]) -> Value {
    let mut meta = json!({"supportedStates":fields,"supportedSettings":writable});
    for k in fields {
        if *k == "volume" {
            continue;
        }
        let middle = if *k == "mode" {
            "Modes".into()
        } else if *k == "muteState" {
            "MuteStates".into()
        } else {
            format!("{}{}s", k[..1].to_uppercase(), &k[1..])
        };
        meta[format!("reportable{middle}")] = choices(k);
        if writable.contains(k) {
            meta[format!("selectable{middle}")] = choices(k);
        }
    }
    meta
}
pub fn attributes(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    let mut result = discovery(c)?;
    if matches!(
        c,
        "data.ptzAttributes"
            | "command.ptzControl"
            | "command.replacePtzPreset"
            | "command.removePtzPreset"
    ) {
        let rows = a
            .get("presets")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("Invalid preset list"))?;
        result.insert(
            "presets".into(),
            Value::Array(
                rows.iter()
                    .map(|p| json!({"id":p["id"],"name":p["name"]}))
                    .collect(),
            ),
        );
    }
    Ok(result)
}
pub fn discovery(c: &str) -> Result<Map<String, Value>> {
    object_map(match c {
        "data.capturePrivacyAttributes" | "state.capturePrivacy" | "command.capturePrivacy" => {
            catalog(
                &["mode", "liveMode", "recordingMode", "hardwareMode"],
                &["mode", "liveMode", "recordingMode"],
            )
        }
        "data.imageSettingAttributes" | "state.imageSetting" | "command.imageSetting" => {
            let fields = &[
                "nightVisionMode",
                "illuminationMode",
                "mirrorMode",
                "flipMode",
                "hdrMode",
                "rotation",
            ];
            catalog(fields, fields)
        }
        "data.statusLightAttributes"
        | "state.statusLightSetting"
        | "command.statusLightSetting" => {
            catalog(&["mode", "brightnessLevel"], &["mode", "brightnessLevel"])
        }
        "data.localRecordingAttributes"
        | "state.localRecordingSetting"
        | "command.localRecordingSetting" => catalog(
            &["videoRecordingMode", "snapshotRecordingMode"],
            &["videoRecordingMode", "snapshotRecordingMode"],
        ),
        "data.microphoneAttributes"
        | "state.microphoneSetting"
        | "command.microphoneSetting"
        | "data.speakerAttributes"
        | "state.speakerSetting"
        | "command.speakerSetting" => catalog(&["muteState", "volume"], &["muteState", "volume"]),
        "data.ptzAttributes"
        | "command.ptzControl"
        | "command.replacePtzPreset"
        | "command.removePtzPreset" => {
            json!({"supportedCommands":["stop","left","right","up","down","leftUp","leftDown","rightUp","rightDown","zoomIn","zoomOut"],"supportedFeatures":[]})
        }
        "data.videoViewportAttributes" | "state.videoViewport" | "command.setVideoViewport" => {
            json!({"minWidth":10,"minHeight":10})
        }
        "data.objectDetectionAttributes" | "state.objectDetection" => {
            json!({"supportedDetectionTypes":["person","vehicle","animal"]})
        }
        "data.audioDetectionAttributes" | "event.audioDetection" => {
            json!({"supportedDetectionTypes":["glassBreak","smokeAlarm","babyCry"]})
        }
        "data.videoZones"
        | "command.createPtzPreset"
        | "command.createVideoZone"
        | "command.updateVideoZone"
        | "command.removeVideoZone"
        | "command.setVideoZoneDetection" => json!({}),
        _ => bail!("Unsupported camera metadata"),
    })
}
fn valid_field(k: &str, v: &Value) -> Result<()> {
    if v.is_null() {
        return Ok(());
    }
    if k == "volume" {
        ensure!(
            v.as_f64()
                .is_some_and(|n| n.is_finite() && (0.0..=100.0).contains(&n)),
            "Invalid audio volume"
        );
    } else {
        ensure!(
            choices(k)
                .as_array()
                .unwrap()
                .iter()
                .any(|choice| choice == v || (choice.is_number() && choice.as_f64() == v.as_f64())),
            "Invalid camera setting value"
        );
    }
    Ok(())
}
fn viewport(r: &Map<String, Value>) -> Result<()> {
    ensure!(r.len() == 4, "A viewport requires x, y, width and height");
    let mut n = [0.0; 4];
    for (i, k) in ["x", "y", "width", "height"].iter().enumerate() {
        n[i] = r
            .get(*k)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
            .ok_or_else(|| anyhow!("Invalid viewport geometry"))?;
    }
    ensure!(
        n[2] >= 10.0 && n[3] >= 10.0 && n[0] + n[2] <= 100.0 && n[1] + n[3] <= 100.0,
        "Viewport exceeds the image or minimum crop size"
    );
    Ok(())
}
pub fn state(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    if c == "data.videoZones" {
        return video_zones::catalog(a);
    }
    if c.starts_with("data.") {
        return attributes(a, c);
    }
    ensure!(
        c.starts_with("state.") || c.starts_with("event."),
        "Unsupported camera state"
    );
    if c == "state.objectDetection" {
        let v = value_attr(a, "detections")?;
        validate_detections(&v)?;
        return object_map(json!({"detections":v}));
    }
    let value = object_attr(a, group(c)?)?;
    if c == "state.videoViewport" {
        viewport(&value)?;
    } else if c == "event.audioDetection" {
        validate_audio(&value)?;
    } else {
        let allowed = discovery(c)?;
        let allowed = allowed
            .get("supportedStates")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("Unsupported camera state"))?;
        ensure!(
            !value.is_empty() && value.values().any(|v| !v.is_null()),
            "Empty camera setting"
        );
        for (k, v) in &value {
            ensure!(
                allowed.contains(&json!(k)),
                "Unsupported camera setting field"
            );
            valid_field(k, v)?;
        }
    }
    Ok(value)
}
fn validate_detections(v: &Value) -> Result<()> {
    let allowed = json!(["person", "vehicle", "animal"]);
    let list = v
        .as_array()
        .ok_or_else(|| anyhow!("Detections must be an array"))?;
    ensure!(
        list.iter().all(|v| allowed.as_array().unwrap().contains(v)),
        "Unsupported detected object type"
    );
    let unique: std::collections::BTreeSet<_> = list.iter().map(Value::to_string).collect();
    ensure!(unique.len() == list.len(), "Duplicate detections");
    Ok(())
}
fn validate_audio(r: &Map<String, Value>) -> Result<()> {
    ensure!(
        r.keys().all(
            |k| ["occurred", "detectionType", "confidence", "observedAt"].contains(&k.as_str())
        ) && r.get("occurred") == Some(&json!(true)),
        "Invalid audio occurrence"
    );
    ensure!(
        json!(["glassBreak", "smokeAlarm", "babyCry"])
            .as_array()
            .unwrap()
            .contains(r.get("detectionType").unwrap_or(&Value::Null)),
        "Unsupported audio detection"
    );
    if let Some(v) = r.get("confidence") {
        ensure!(
            v.as_f64()
                .is_some_and(|n| n.is_finite() && (0.0..=1.0).contains(&n)),
            "Invalid detection confidence"
        );
    }
    if let Some(v) = r.get("observedAt") {
        ensure!(
            v.as_str().is_some_and(|s| !s.is_empty()),
            "Invalid detection timestamp"
        );
    }
    Ok(())
}
pub fn command(
    a: &mut Map<String, Value>,
    c: &str,
    r: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        capabilities().iter().any(|v| v == c) && c.starts_with("command."),
        "Unsupported camera command"
    );
    if matches!(
        c,
        "command.createVideoZone"
            | "command.updateVideoZone"
            | "command.removeVideoZone"
            | "command.setVideoZoneDetection"
    ) {
        return video_zones::command(a, c, r);
    }
    let mut next = a.clone();
    let report = match c {
        "command.createPtzPreset" | "command.replacePtzPreset" | "command.removePtzPreset" => {
            ensure!(r.len() == 1, "Expected one preset argument");
            let mut rows = a["presets"]
                .as_array()
                .cloned()
                .ok_or_else(|| anyhow!("Invalid presets"))?;
            if c == "command.createPtzPreset" {
                let name = required_string(r, "name")?;
                ensure!(!name.trim().is_empty(), "Missing preset name");
                let n = a["nextPreset"]
                    .as_u64()
                    .ok_or_else(|| anyhow!("Invalid preset sequence"))?;
                rows.push(json!({"id":format!("preset-{n}"),"name":name,"position":a["ptz"]}));
                next.insert(
                    "nextPreset".into(),
                    json!(n.checked_add(1).ok_or_else(|| anyhow!("Preset limit"))?),
                );
            } else {
                let id = required_string(r, "preset")?;
                let i = rows
                    .iter()
                    .position(|p| p["id"] == id)
                    .ok_or_else(|| anyhow!("Unknown preset"))?;
                if c == "command.removePtzPreset" {
                    rows.remove(i);
                } else {
                    rows[i]["position"] = a["ptz"].clone();
                }
            }
            next.insert("presets".into(), json!(rows));
            *a = next;
            return Ok(CommandOutcome::no_response());
        }
        "command.ptzControl" => {
            ensure!(r.len() == 1, "Expected a command or preset");
            let mut ptz = object_attr(a, "ptz")?;
            if let Some(p) = r.get("preset") {
                let row = a["presets"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|row| &row["id"] == p))
                    .ok_or_else(|| anyhow!("Unknown preset"))?;
                ptz = object_map(row["position"].clone())?;
            } else {
                let cmd = required_string(r, "command")?;
                ensure!(
                    discovery(c)?["supportedCommands"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(cmd)),
                    "Unsupported PTZ movement"
                );
                let mut pan = ptz["pan"]
                    .as_f64()
                    .ok_or_else(|| anyhow!("Invalid PTZ position"))?;
                let mut tilt = ptz["tilt"]
                    .as_f64()
                    .ok_or_else(|| anyhow!("Invalid PTZ position"))?;
                let mut zoom = ptz["zoom"]
                    .as_f64()
                    .ok_or_else(|| anyhow!("Invalid PTZ zoom"))?;
                if cmd.starts_with("left") {
                    pan -= 5.0;
                }
                if cmd.starts_with("right") {
                    pan += 5.0;
                }
                if cmd == "up" || cmd.ends_with("Up") {
                    tilt += 5.0;
                }
                if cmd == "down" || cmd.ends_with("Down") {
                    tilt -= 5.0;
                }
                if cmd == "zoomIn" {
                    zoom += 1.0;
                }
                if cmd == "zoomOut" {
                    zoom -= 1.0;
                }
                ptz = object_map(
                    json!({"pan":pan.clamp(-180.0,180.0),"tilt":tilt.clamp(-90.0,90.0),"zoom":zoom.clamp(1.0,10.0)}),
                )?;
            }
            next.insert("ptz".into(), json!(ptz));
            *a = next;
            return Ok(CommandOutcome::no_response());
        }
        "command.setVideoViewport" => {
            viewport(r)?;
            next.insert("viewport".into(), json!(r));
            "state.videoViewport"
        }
        _ => {
            ensure!(!r.is_empty(), "Specify camera settings");
            let key = group(c)?;
            let mut settings = object_attr(a, key)?;
            let meta = discovery(c)?;
            for (k, v) in r {
                ensure!(
                    meta["supportedSettings"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(k))
                        && !v.is_null(),
                    "Unsupported camera setting"
                );
                valid_field(k, v)?;
                settings.insert(k.clone(), v.clone());
            }
            next.insert(key.into(), json!(settings));
            match c {
                "command.capturePrivacy" => "state.capturePrivacy",
                "command.imageSetting" => "state.imageSetting",
                "command.statusLightSetting" => "state.statusLightSetting",
                "command.localRecordingSetting" => "state.localRecordingSetting",
                "command.speakerSetting" => "state.speakerSetting",
                _ => "state.microphoneSetting",
            }
        }
    };
    let out = CommandOutcome::with_event(report, json!(state(&next, report)?));
    *a = next;
    Ok(out)
}
pub fn observe(a: &mut Map<String, Value>, c: &str, r: &Map<String, Value>) -> Result<()> {
    if video_zones::parameterized(c) {
        return video_zones::observe(a, c, r);
    }
    ensure!(!r.is_empty(), "Empty camera observation");
    ensure!(
        c.starts_with("state.") || c.starts_with("event."),
        "Unsupported camera observation"
    );
    let mut next = a.clone();
    if c == "state.objectDetection" {
        ensure!(r.len() == 1, "Unexpected detection fields");
        let v = r
            .get("detections")
            .ok_or_else(|| anyhow!("Missing detections"))?;
        validate_detections(v)?;
        next.insert("detections".into(), v.clone());
    } else if c == "event.audioDetection" {
        validate_audio(r)?;
        next.insert("audioDetection".into(), json!(r));
    } else if c == "state.videoViewport" {
        viewport(r)?;
        next.insert("viewport".into(), json!(r));
    } else {
        let key = group(c)?;
        let mut old = object_attr(a, key)?;
        let allowed = discovery(c)?;
        let allowed = allowed
            .get("supportedStates")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("Unsupported camera observation"))?;
        ensure!(
            r.keys().all(|k| allowed.contains(&json!(k))),
            "Unexpected camera observation fields"
        );
        for (k, v) in r {
            valid_field(k, v)?;
            old.insert(k.clone(), v.clone());
        }
        next.insert(key.into(), json!(old));
    }
    state(&next, c)?;
    *a = next;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewport_microphone_and_detection_validation_preserve_independent_controls() {
        let mut a = defaults();
        let before = a.clone();
        assert!(command(
            &mut a,
            "command.setVideoViewport",
            json!({"x":90,"y":0,"width":20,"height":100})
                .as_object()
                .unwrap()
        )
        .is_err());
        assert_eq!(a, before);
        command(
            &mut a,
            "command.microphoneSetting",
            json!({"muteState":"mute"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(a["microphone"]["volume"], 65);
        command(
            &mut a,
            "command.ptzControl",
            json!({"command":"left"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(a["viewport"], before["viewport"]);
        let before = a.clone();
        assert!(command(
            &mut a,
            "command.capturePrivacy",
            json!({"mode":"on","hardwareMode":"on"})
                .as_object()
                .unwrap()
        )
        .is_err());
        assert_eq!(a, before);
        observe(
            &mut a,
            "state.objectDetection",
            json!({"detections":["person"]}).as_object().unwrap(),
        )
        .unwrap();
        assert!(observe(
            &mut a,
            "event.audioDetection",
            json!({"occurred":true,"detectionType":"glassBreak","confidence":2})
                .as_object()
                .unwrap()
        )
        .is_err());
    }
}
