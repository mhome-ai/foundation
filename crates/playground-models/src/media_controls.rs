//! TV port selection, navigation, messages and remote presses are distinct operations.
use super::*;
use anyhow::bail;
pub fn capabilities() -> Vec<String> {
    [
        "command.cancelMessage",
        "command.displayMessage",
        "command.enterStandby",
        "command.hideMediaApplication",
        "command.navigateMediaTarget",
        "command.pressMediaKey",
        "command.seekMediaPlayback",
        "command.selectAudioOutput",
        "command.selectMediaInput",
        "command.stopMediaApplication",
        "command.wake",
        "data.audioOutputAttributes",
        "data.mediaInputAttributes",
        "data.mediaNavigationAttributes",
        "data.mediaRemoteAttributes",
        "data.messageAttributes",
        "state.audioOutput",
        "state.mediaInput",
        "state.mediaNavigation",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}
pub fn defaults() -> Map<String, Value> {
    object_map(json!({"audioOutput":"Speakers","mediaInput":"HDMI 1","mediaTarget":"Home","standby":false,"messages":{},"messageSequence":0,"reportableOutputs":["Speakers","HDMI ARC","Local headphones"],"selectableOutputs":["Speakers","HDMI ARC"],"availableInputs":["HDMI 1","HDMI 2"],"reportableTargets":["Home","Settings","System menu"],"selectableTargets":["Home","Settings"],"supportedKeys":["up","down","left","right","select","back","home","settings"]})).unwrap()
}
pub fn handles(c: &str) -> bool {
    capabilities().iter().any(|v| v == c)
}
pub fn discovery(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    let names: &[&str] = match c {
        "data.audioOutputAttributes" | "state.audioOutput" | "command.selectAudioOutput" => {
            &["reportableOutputs", "selectableOutputs"]
        }
        "data.mediaInputAttributes" | "state.mediaInput" | "command.selectMediaInput" => {
            &["availableInputs"]
        }
        "data.mediaNavigationAttributes"
        | "state.mediaNavigation"
        | "command.navigateMediaTarget" => &["reportableTargets", "selectableTargets"],
        "data.mediaRemoteAttributes" | "command.pressMediaKey" => &["supportedKeys"],
        "data.messageAttributes" | "command.displayMessage" => {
            return object_map(json!({"supportedSettings":[]}))
        }
        _ => &[],
    };
    names
        .iter()
        .map(|k| {
            let v = value_attr(a, k)?;
            let list = v
                .as_array()
                .ok_or_else(|| anyhow!("Invalid media choice catalog"))?;
            ensure!(
                !list.is_empty()
                    && list
                        .iter()
                        .all(|v| v.as_str().is_some_and(|s| !s.is_empty())),
                "Invalid media choices"
            );
            let unique: std::collections::BTreeSet<_> = list.iter().map(Value::to_string).collect();
            ensure!(unique.len() == list.len(), "Duplicate media choices");
            Ok((k.to_string(), v))
        })
        .collect()
}
pub fn state(a: &Map<String, Value>, c: &str) -> Result<Map<String, Value>> {
    if c.starts_with("data.") {
        return discovery(a, c);
    }
    let (field, key, list) = match c {
        "state.audioOutput" => ("output", "audioOutput", "reportableOutputs"),
        "state.mediaInput" => ("input", "mediaInput", "availableInputs"),
        "state.mediaNavigation" => ("target", "mediaTarget", "reportableTargets"),
        _ => bail!("Unsupported TV state"),
    };
    let v = value_attr(a, key)?;
    ensure!(
        v.is_null() || v.as_str().is_some_and(|s| !s.is_empty()),
        "Invalid media selection feedback"
    );
    if c != "state.mediaInput" && !v.is_null() {
        ensure!(
            a[list].as_array().is_some_and(|list| list.contains(&v)),
            "Invalid media selection feedback"
        );
    }
    Ok(Map::from_iter([(field.into(), v)]))
}
pub fn command(
    a: &mut Map<String, Value>,
    c: &str,
    r: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let mut next = a.clone();
    let mut response = Value::Null;
    let mut report = None;
    match c {
        "command.selectAudioOutput"
        | "command.selectMediaInput"
        | "command.navigateMediaTarget"
        | "command.pressMediaKey" => {
            let (field, key, list, state) = match c {
                "command.selectAudioOutput" => (
                    "output",
                    "audioOutput",
                    "selectableOutputs",
                    Some("state.audioOutput"),
                ),
                "command.selectMediaInput" => (
                    "input",
                    "mediaInput",
                    "availableInputs",
                    Some("state.mediaInput"),
                ),
                "command.navigateMediaTarget" => (
                    "target",
                    "mediaTarget",
                    "selectableTargets",
                    Some("state.mediaNavigation"),
                ),
                _ => ("key", "lastMediaKey", "supportedKeys", None),
            };
            ensure!(r.len() == 1, "Unexpected media selection fields");
            let v = required_string(r, field)?;
            ensure!(
                a[list]
                    .as_array()
                    .is_some_and(|items| items.contains(&json!(v))),
                "Media selection is unavailable"
            );
            next.insert(key.into(), json!(v));
            report = state;
        }
        "command.enterStandby" | "command.wake" => {
            ensure!(r.is_empty(), "Unexpected standby arguments");
            next.insert("standby".into(), json!(c == "command.enterStandby"));
        }
        "command.hideMediaApplication" | "command.stopMediaApplication" => {
            ensure!(r.len() == 1, "Unexpected application arguments");
            let id = required_string(r, "applicationId")?;
            let list = if c == "command.hideMediaApplication" {
                "hideableApplicationIds"
            } else {
                "stoppableApplicationIds"
            };
            ensure!(
                a[list]
                    .as_array()
                    .is_some_and(|items| items.contains(&json!(id))),
                "Application action unavailable"
            );
            ensure!(
                a["applicationId"] == id,
                "The selected application is not current"
            );
            next.insert(
                "activity".into(),
                json!(if c == "command.hideMediaApplication" {
                    "hidden"
                } else {
                    "stopped"
                }),
            );
            report = Some("state.mediaApplication");
        }
        "command.seekMediaPlayback" => {
            ensure!(r.len() == 1, "Unexpected seek fields");
            let position = r
                .get("position")
                .ok_or_else(|| anyhow!("Missing playback position"))?;
            observed_duration(position)?;
            let n = duration_seconds(Some(position)).unwrap();
            let total = number_attr(a, "totalTime")?
                .as_f64()
                .ok_or_else(|| anyhow!("Invalid playback duration"))?;
            ensure!(
                n < total,
                "Seek requires an item and position before its end"
            );
            next.insert("elapsedTime".into(), json!(n));
            report = Some("state.mediaPlayback");
        }
        "command.displayMessage" => {
            ensure!(
                r.len() == 1,
                "This display fixture does not accept message duration"
            );
            let text = required_string(r, "text")?;
            ensure!(!text.is_empty(), "Message text must not be empty");
            let seq = a["messageSequence"]
                .as_u64()
                .ok_or_else(|| anyhow!("Invalid message sequence"))?
                .checked_add(1)
                .ok_or_else(|| anyhow!("Message sequence exhausted"))?;
            let id = format!("message-{seq}");
            next.get_mut("messages")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| anyhow!("Invalid message state"))?
                .insert(id.clone(), json!(text));
            next.insert("messageSequence".into(), json!(seq));
            response = json!({"messageId":id});
        }
        "command.cancelMessage" => {
            ensure!(r.len() == 1, "Unexpected message cancellation fields");
            let id = required_string(r, "messageId")?;
            ensure!(
                next.get_mut("messages")
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| anyhow!("Invalid message state"))?
                    .remove(&id)
                    .is_some(),
                "Message not found on this device"
            );
        }
        _ => bail!("Unsupported TV command"),
    };
    let events = if let Some(cap) = report {
        vec![CommandEvent {
            capability: cap.into(),
            payload: json!(media_targets::state(TV_V1, &next, cap)?),
        }]
    } else {
        vec![]
    };
    *a = next;
    Ok(CommandOutcome { response, events })
}
pub fn observe(a: &mut Map<String, Value>, c: &str, r: &Map<String, Value>) -> Result<()> {
    let (field, key) = match c {
        "state.audioOutput" => ("output", "audioOutput"),
        "state.mediaInput" => ("input", "mediaInput"),
        "state.mediaNavigation" => ("target", "mediaTarget"),
        _ => bail!("Unsupported TV observation"),
    };
    ensure!(r.len() == 1, "Unexpected TV feedback fields");
    let v = r.get(field).ok_or_else(|| anyhow!("Missing TV feedback"))?;
    let mut next = a.clone();
    next.insert(key.into(), v.clone());
    state(&next, c)?;
    *a = next;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selections_remote_keys_messages_and_app_actions_keep_independent_effects() {
        let mut a = media_targets::defaults(TV_V1);
        let before = a.clone();
        assert!(command(
            &mut a,
            "command.selectAudioOutput",
            json!({"output":"Local headphones"}).as_object().unwrap()
        )
        .is_err());
        assert_eq!(a, before);
        command(
            &mut a,
            "command.pressMediaKey",
            json!({"key":"home"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(a["mediaTarget"], before["mediaTarget"]);
        let response = command(
            &mut a,
            "command.displayMessage",
            json!({"text":"Hello"}).as_object().unwrap(),
        )
        .unwrap()
        .response;
        let mut b = media_targets::defaults(TV_V1);
        assert!(command(
            &mut b,
            "command.cancelMessage",
            response.as_object().unwrap()
        )
        .is_err());
        command(
            &mut a,
            "command.cancelMessage",
            response.as_object().unwrap(),
        )
        .unwrap();
        assert!(a["messages"].as_object().unwrap().is_empty());
        command(
            &mut a,
            "command.hideMediaApplication",
            json!({"applicationId":"app.video"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(a["activity"], "hidden");
    }
}
