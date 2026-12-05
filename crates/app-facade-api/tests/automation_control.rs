use app_facade_api::{automation::ControlOutput, response, ResponseDetail};
use serde_json::json;

#[test]
fn receipts_preserve_acceptance_and_unknown_state_in_both_formats() {
    for target in [
        "/app/automation/start",
        "/app/automation/stop",
        "/app/presentation/automation/generated/enable",
        "/app/presentation/automation/generated/disable",
    ] {
        for receipt in [
            ControlOutput::known("a".into(), true, false),
            ControlOutput::unknown("a".into()),
        ] {
            let raw = serde_json::to_value(&receipt).unwrap();
            let settled = response::outcome(target, raw.clone());
            let full = serde_json::to_value(&settled).unwrap();
            assert_eq!(full["status"], "success");
            assert_eq!(full["data"], raw);
            let essential = serde_json::to_value(
                response::render(target, settled, ResponseDetail::Essential).unwrap(),
            )
            .unwrap();
            let data: serde_json::Value =
                serde_yaml::from_str(essential["data"].as_str().unwrap()).unwrap();
            assert_eq!(data, raw);
            assert_eq!(full.get("warnings"), essential.get("warnings"));
            if raw["stateStatus"] == "unknown" {
                assert_eq!(full["warnings"][0]["code"], "AUTOMATION_STATE_UNAVAILABLE");
                assert!(raw.get("enabled").is_none() && raw.get("running").is_none());
            }
        }
    }
}

#[test]
fn inconsistent_receipts_and_unacknowledged_controls_are_not_success() {
    for data in [
        json!({"automationId":"a","accepted":false,"stateStatus":"unknown"}),
        json!({"automationId":"a","accepted":true,"stateStatus":"known"}),
        json!({"automationId":"a","accepted":true,"stateStatus":"unknown","enabled":false}),
        json!({"automationId":"a","accepted":true,"stateStatus":"invented"}),
        json!({"automationId":"a","enabled":true,"running":false}),
    ] {
        for target in [
            "/app/automation/start",
            "/app/automation/stop",
            "/app/presentation/automation/generated/enable",
            "/app/presentation/automation/generated/disable",
        ] {
            let result = serde_json::to_value(response::outcome(target, data.clone())).unwrap();
            assert_eq!(result["status"], "error", "{target}: {result}");
        }
    }
}

#[test]
fn control_schema_accepts_only_acknowledged_and_consistent_observations() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/automation.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema["$defs"]["controlOutput"]).unwrap();
    for receipt in [
        ControlOutput::known("a".into(), false, false),
        ControlOutput::unknown("a".into()),
    ] {
        assert!(validator.is_valid(&serde_json::to_value(receipt).unwrap()));
    }
    for value in [
        json!({"automationId":"a","accepted":true,"stateStatus":"known"}),
        json!({"automationId":"a","accepted":true,"stateStatus":"unknown","running":false}),
        json!({"automationId":"a","accepted":false,"stateStatus":"unknown"}),
    ] {
        assert!(!validator.is_valid(&value));
    }
}
