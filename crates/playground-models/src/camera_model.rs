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
        "command.ptzControl",
        "command.setVideoViewport",
        "data.audioDetectionAttributes",
        "data.capturePrivacyAttributes",
        "data.imageSettingAttributes",
        "data.microphoneAttributes",
        "data.objectDetectionAttributes",
        "data.ptzAttributes",
        "data.videoViewportAttributes",
        "event.audioDetection",
        "state.capturePrivacy",
        "state.imageSetting",
        "state.microphoneSetting",
        "state.objectDetection",
        "state.videoViewport",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}
pub fn defaults() -> Map<String, Value> {
    object_map(json!({"online":true,"videoZones":video_zones::defaults(),"privacy":{"mode":"off","liveMode":"off","recordingMode":"off","hardwareMode":"off"},"image":{"nightVisionMode":"auto","illuminationMode":"auto","mirrorMode":"off","flipMode":"off"},"microphone":{"muteState":"unmute","volume":65},"viewport":{"x":0,"y":0,"width":100,"height":100},"detections":[],"audioDetection":{"occurred":true,"detectionType":"glassBreak","confidence":0.9},"ptz":{"pan":0,"tilt":0,"zoom":1}})).unwrap()
}
fn group(c: &str) -> Result<&'static str> {
    Ok(match c {
        "state.capturePrivacy" | "command.capturePrivacy" => "privacy",
        "state.imageSetting" | "command.imageSetting" => "image",
        "state.microphoneSetting" | "command.microphoneSetting" => "microphone",
        "state.videoViewport" | "command.setVideoViewport" => "viewport",
        "event.audioDetection" => "audioDetection",
        _ => bail!("Unsupported camera control"),
    })
}
fn choices(key: &str) -> Value {
    match key {
        "nightVisionMode" | "illuminationMode" => json!(["off", "on", "auto"]),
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
pub fn discovery(c: &str) -> Result<Map<String, Value>> {
    object_map(match c {
        "data.capturePrivacyAttributes" | "state.capturePrivacy" | "command.capturePrivacy" => {
            catalog(
                &["mode", "liveMode", "recordingMode", "hardwareMode"],
                &["mode", "liveMode", "recordingMode"],
            )
        }
        "data.imageSettingAttributes" | "state.imageSetting" | "command.imageSetting" => catalog(
            &[
                "nightVisionMode",
                "illuminationMode",
                "mirrorMode",
                "flipMode",
            ],
            &[
                "nightVisionMode",
                "illuminationMode",
                "mirrorMode",
                "flipMode",
            ],
        ),
        "data.microphoneAttributes" | "state.microphoneSetting" | "command.microphoneSetting" => {
            catalog(&["muteState", "volume"], &["muteState", "volume"])
        }
        "data.ptzAttributes" | "command.ptzControl" => {
            json!({"supportedCommands":["stop","left","right","up","down","leftUp","leftDown","rightUp","rightDown","zoomIn","zoomOut"],"presets":[{"id":"home","name":"Home"},{"id":"door","name":"Door"}],"supportedFeatures":[]})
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
            "Invalid microphone volume"
        );
    } else {
        ensure!(
            choices(k).as_array().unwrap().contains(v),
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
        return discovery(c);
    }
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
        for (k, v) in &value {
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
        "command.ptzControl" => {
            ensure!(r.len()==1,"This PTZ fixture accepts one bounded command or preset; variable speed and duration are unsupported");
            let mut ptz = object_attr(a, "ptz")?;
            if let Some(p) = r.get("preset") {
                ensure!(
                    [json!("home"), json!("door")].contains(p),
                    "Unknown PTZ preset"
                );
                ptz = object_map(if p == "home" {
                    json!({"pan":0,"tilt":0,"zoom":1})
                } else {
                    json!({"pan":45,"tilt":-10,"zoom":2})
                })?;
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
        ensure!(
            r.keys().all(|k| old.contains_key(k)),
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
