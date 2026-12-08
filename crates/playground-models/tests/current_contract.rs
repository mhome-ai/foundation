use playground_models::*;
use serde_json::{json, Value};

#[test]
fn playback_accepts_current_sources_and_rejects_old_or_ambiguous_inputs_atomically() {
    let model = SPEAKER_MEDIA_BROADCAST_V1;
    let mut attrs = default_attributes(model).unwrap();
    let catalog = project_state(model, &attrs, "data.mediaBrowse").unwrap();
    assert_eq!(
        catalog["items"][0]["providerMediaContentId"],
        "playlist:dinner"
    );
    assert!(catalog["items"][0].get("mediaContentId").is_none());
    for input in [
        json!({"providerMediaContentId":"playlist:dinner"}),
        json!({"mediaContent":{"uri":"meow-artifact://fixture/audio"}}),
    ] {
        let result = handle_command(
            model,
            &mut attrs,
            "command.playMedia",
            input.as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(result.events[0].payload["state"], "playing");
    }
    for input in [
        json!({"mediaContentId":"playlist:dinner"}),
        json!({"providerMediaContentId":"missing"}),
        json!({"providerMediaContentId":"playlist:dinner","mediaContent":{"uri":"meow-artifact://fixture/audio"}}),
    ] {
        let before = attrs.clone();
        assert!(handle_command(
            model,
            &mut attrs,
            "command.playMedia",
            input.as_object().unwrap()
        )
        .is_err());
        assert_eq!(attrs, before);
    }
}

#[test]
fn humidity_reported_modes_and_selectable_modes_are_independent() {
    let mut attrs = default_attributes(HUMIDISTAT_V1).unwrap();
    attrs.insert(
        "selectableHumidityModes".into(),
        json!(["off", "dehumidify"]),
    );
    let data = project_discovery(HUMIDISTAT_V1, &attrs, "data.humidistatAttributes", "").unwrap();
    assert_eq!(data["selectableModes"], json!(["off", "dehumidify"]));
    assert!(data["reportableModes"]
        .as_array()
        .unwrap()
        .contains(&json!("auto")));
    assert!(data.get("availableModes").is_none());
    assert_eq!(
        project_state(HUMIDISTAT_V1, &attrs, "state.humidistatSetting").unwrap()["mode"],
        "auto"
    );
    let before = attrs.clone();
    assert!(handle_command(
        HUMIDISTAT_V1,
        &mut attrs,
        "command.humidistatSetting",
        json!({"mode":"auto"}).as_object().unwrap()
    )
    .is_err());
    assert_eq!(attrs, before);
    assert_ne!(data["selectableModes"], Value::Null);
}
