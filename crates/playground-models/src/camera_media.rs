//! Real media is supplied by the Playground runtime, never fabricated by this library.
use super::*;
pub const CAMERA_MEDIA_V1: &str = "playground.camera.media.v1";
const RUNTIME: &[&str] = &[
    "data.videoSources",
    "data.rtspSource",
    "data.webrtcAttributes",
    "command.prepareWebrtcSession",
    "command.openWebrtcSession",
    "command.addWebrtcCandidates",
    "command.getWebrtcCandidates",
    "command.closeWebrtcSession",
    "command.captureSnapshots",
    "command.startAudioRecording",
    "command.stopAudioRecording",
    "state.audioRecording",
];
pub fn is_runtime_media_capability(c: &str) -> bool {
    RUNTIME.contains(&c)
}
pub fn capabilities() -> Vec<String> {
    RUNTIME
        .iter()
        .copied()
        .chain([
            "command.capturePrivacy",
            "state.capturePrivacy",
            "data.capturePrivacyAttributes",
            "command.imageSetting",
            "state.imageSetting",
            "data.imageSettingAttributes",
            "command.microphoneSetting",
            "command.speakerSetting",
            "state.microphoneSetting",
            "state.speakerSetting",
            "data.microphoneAttributes",
            "data.speakerAttributes",
            "command.setVideoViewport",
            "state.videoViewport",
            "data.videoViewportAttributes",
        ])
        .map(str::to_owned)
        .collect()
}
pub fn defaults() -> Map<String, Value> {
    object_map(json!({"online":true,"asset":"baseline",
        "privacy":{"mode":"off","liveMode":"off","recordingMode":"off"},
        "image":{"mirrorMode":"off","flipMode":"off"},
        "microphone":{"muteState":"unmute","volume":100},
        "speaker":{"muteState":"unmute","volume":50},
        "viewport":{"x":0,"y":0,"width":100,"height":100}}))
    .unwrap()
}
fn supported(c: &str) -> Result<()> {
    ensure!(
        capabilities().iter().any(|s| s == c),
        "Unsupported media camera capability"
    );
    ensure!(
        !is_runtime_media_capability(c),
        "This capability requires the Playground media runtime"
    );
    Ok(())
}
pub fn discovery(c: &str) -> Result<Map<String, Value>> {
    supported(c)?;
    let mut d = camera_model::discovery(c)?;
    let fields: &[&str] = if c.ends_with("imageSetting") || c.ends_with("imageSettingAttributes") {
        &["mirrorMode", "flipMode"]
    } else if c.ends_with("capturePrivacy") || c.ends_with("capturePrivacyAttributes") {
        &["mode", "liveMode", "recordingMode"]
    } else {
        return Ok(d);
    };
    d.insert("supportedStates".into(), json!(fields));
    d.insert("supportedSettings".into(), json!(fields));
    d.retain(|k, _| {
        !k.contains("Hdr")
            && !k.contains("Rotation")
            && !k.contains("Hardware")
            && !k.contains("NightVision")
            && !k.contains("Illumination")
    });
    Ok(d)
}
pub fn state(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    supported(c)?;
    ensure!(
        a.get("asset")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty() && s.len() <= 64),
        "Invalid media asset"
    );
    if c.starts_with("data.") {
        return discovery(c);
    }
    let result = camera_model::state(a, c)?;
    let expected = defaults();
    let group = match c {
        "state.capturePrivacy" => "privacy",
        "state.imageSetting" => "image",
        "state.microphoneSetting" => "microphone",
        "state.speakerSetting" => "speaker",
        _ => "viewport",
    };
    ensure!(
        result.len() == expected[group].as_object().unwrap().len()
            && result.keys().all(|key| expected[group].get(key).is_some()),
        "Unexpected or missing media setting"
    );
    ensure!(
        result.values().all(|v| !v.is_null()),
        "Media controls cannot be unknown"
    );
    Ok(result)
}
pub fn command(
    a: &mut Map<String, Value>,
    c: &str,
    r: &Map<String, Value>,
) -> Result<CommandOutcome> {
    supported(c)?;
    if c == "command.imageSetting" {
        ensure!(
            r.keys()
                .all(|k| ["mirrorMode", "flipMode"].contains(&k.as_str())),
            "Unsupported image setting"
        );
    }
    if c == "command.capturePrivacy" {
        ensure!(
            r.keys()
                .all(|k| ["mode", "liveMode", "recordingMode"].contains(&k.as_str())),
            "Unsupported privacy setting"
        );
    }
    let mut next = a.clone();
    let outcome = camera_model::command(&mut next, c, r)?;
    for s in [
        "state.capturePrivacy",
        "state.imageSetting",
        "state.microphoneSetting",
        "state.speakerSetting",
        "state.videoViewport",
    ] {
        state(&next, s)?;
    }
    *a = next;
    Ok(outcome)
}
pub fn observe(a: &mut Map<String, Value>, c: &str, r: &Map<String, Value>) -> Result<()> {
    supported(c)?;
    let mut next = a.clone();
    camera_model::observe(&mut next, c, r)?;
    state(&next, c)?;
    *a = next;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_media_is_not_a_fake_pure_projection() {
        let d = normalize_instance(DeviceInstance {
            id: "cam".into(),
            display_name: "Media camera".into(),
            model_id: CAMERA_MEDIA_V1.into(),
            attributes: Map::new(),
        })
        .unwrap();
        assert_eq!(capabilities().len(), 27);
        assert!(project_capability_data(CAMERA_MEDIA_V1, &d.attributes)
            .unwrap()
            .get("state.audioRecording")
            .is_none());
        assert!(project_state(CAMERA_MEDIA_V1, &d.attributes, "state.audioRecording").is_err());
        assert!(handle_command(
            CAMERA_MEDIA_V1,
            &mut d.attributes.clone(),
            "command.openWebrtcSession",
            &Map::new()
        )
        .is_err());
    }
    #[test]
    fn only_effectful_controls_are_declared_and_updates_are_atomic() {
        let mut a = defaults();
        let original = a.clone();
        assert_eq!(
            discovery("data.imageSettingAttributes").unwrap()["supportedSettings"],
            json!(["mirrorMode", "flipMode"])
        );
        assert!(command(
            &mut a,
            "command.imageSetting",
            &object_map(json!({"nightVisionMode":"on"})).unwrap()
        )
        .is_err());
        assert!(command(
            &mut a,
            "command.microphoneSetting",
            &object_map(json!({"volume":101})).unwrap()
        )
        .is_err());
        assert_eq!(a, original);
        command(
            &mut a,
            "command.setVideoViewport",
            &object_map(json!({"x":10,"y":10,"width":60,"height":50})).unwrap(),
        )
        .unwrap();
        assert_eq!(state(&a, "state.videoViewport").unwrap()["width"], 60);
    }
}
