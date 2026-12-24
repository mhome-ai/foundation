use super::*;
use std::collections::BTreeSet;

#[test]
fn every_catalog_data_capability_has_a_business_read_projection() {
    for model in known_model_ids() {
        let attrs = default_attributes(model).unwrap();
        let caps = capabilities(model).unwrap();
        assert_eq!(
            caps.len(),
            caps.iter().collect::<BTreeSet<_>>().len(),
            "{model}"
        );
        assert_eq!(with_attribute_capabilities(caps.clone()), caps, "{model}");
        let catalog = project_capability_data(model, &attrs).unwrap();
        for cap in caps.iter().filter(|c| c.starts_with("data.")) {
            if *model == CAMERA_MEDIA_V1 && is_runtime_media_capability(cap) {
                assert!(project_state_request(model, &attrs, cap, &Map::new()).is_err());
                assert!(!catalog.contains_key(cap));
                continue;
            }
            let request = match cap.as_str() {
                "data.videoZoneAttributes" => json!({"zone":"zone-1"}),
                "data.videoZoneCreationAttributes" => json!({"purpose":"privacy"}),
                "data.alarmControlAttributes" | "data.electricalProtectionControlAttributes" => {
                    json!({"command":"reset"})
                }
                "data.securitySystemCommandAttributes" => json!({"command":"disarm"}),
                "data.powerAdjustmentCheck" => {
                    json!({"power":1000,"duration":{"_type":"Duration","unit":"sec","value":30}})
                }
                _ => json!({}),
            };
            let read = project_state_request(model, &attrs, cap, request.as_object().unwrap())
                .unwrap_or_else(|e| panic!("{model} {cap}: {e}"));
            if let Some(expected) = catalog.get(cap).and_then(|v| v.get("states")) {
                assert_eq!(json!(read), *expected, "{model} {cap}");
            }
        }
    }
}

#[test]
fn common_metadata_is_visible_in_model_catalogs_and_standard_reads() {
    for (model, cap, required) in [
        (
            PLUG_ENERGY_V1,
            "data.powerAttributes",
            "supportedMeasurements",
        ),
        (PLUG_ENERGY_V1, "data.energyAttributes", "supportedCounters"),
        (
            LOCK_DEADBOLT_V1,
            "data.doorLockAttributes",
            "supportedCommands",
        ),
        (THERMOSTAT_FAN_V1, "data.fanAttributes", "supportedStates"),
        (
            THERMOSTAT_FAN_V1,
            "data.thermostatAttributes",
            "supportedSettings",
        ),
        (
            BUTTON_SCENE_V1,
            "data.buttonAttributes",
            "supportedPressTypes",
        ),
        (
            SMOKE_CO_ALARM_V1,
            "data.smokeDetectorAttributes",
            "supportedStates",
        ),
        (
            AIR_MONITOR_V1,
            "data.airCompositionAttributes",
            "supportedStates",
        ),
    ] {
        assert!(exposes_capability(model, cap), "{model} {cap}");
        let attrs = default_attributes(model).unwrap();
        let data = project_state_request(model, &attrs, cap, &Map::new()).unwrap();
        assert!(data.contains_key(required), "{model} {cap}: {data:?}");
        assert_eq!(
            project_capability_data(model, &attrs).unwrap()[cap]["states"],
            json!(data)
        );
    }
}

#[test]
fn parameterized_alarm_reads_use_business_command_and_reject_missing_or_invalid_selection() {
    for (model, cap, commands, key) in [
        (
            alarm_models::DEVICE_ALARM_V1,
            "data.alarmControlAttributes",
            vec!["reset", "acknowledge"],
            "availableScopes",
        ),
        (
            alarm_models::DEVICE_ALARM_V1,
            "data.electricalProtectionControlAttributes",
            vec!["reset", "acknowledge"],
            "availableScopes",
        ),
        (
            alarm_models::SECURITY_SYSTEM_V1,
            "data.securitySystemCommandAttributes",
            vec!["armHome", "armAway", "armNight", "disarm", "trigger"],
            "codeRequirement",
        ),
    ] {
        let attrs = default_attributes(model).unwrap();
        for command in commands {
            let request = object_map(json!({"command":command})).unwrap();
            let read = project_state_request(model, &attrs, cap, &request).unwrap();
            assert!(read.contains_key(key));
            assert_eq!(
                read,
                alarm_models::discovery(model, &attrs, cap, command)
                    .unwrap()
                    .unwrap()
            );
        }
        for request in [
            json!({}),
            json!({"command":null}),
            json!({"command":"unknown"}),
            json!({"alias":"reset"}),
        ] {
            assert!(
                project_state_request(model, &attrs, cap, request.as_object().unwrap()).is_err()
            );
        }
    }
}
