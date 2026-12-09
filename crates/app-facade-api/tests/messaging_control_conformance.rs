use app_facade_api::messaging::{is_management_target, CONTROL_CONFORMANCE_JSON};
use serde_json::Value;
use std::collections::HashSet;

#[test]
fn messaging_control_conformance_fixture_is_valid_and_manifest_linked() {
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    assert_eq!(
        manifest["domains"]["messaging"]["controlConformance"].as_str(),
        Some("fixtures/messaging-control.conformance.json")
    );

    let fixture: Value = serde_json::from_str(CONTROL_CONFORMANCE_JSON).unwrap();
    assert_eq!(fixture["schemaVersion"].as_u64(), Some(1));
    assert_eq!(
        fixture["contract"].as_str(),
        Some("mhome.messaging.control-behavior.v1")
    );
    assert_eq!(
        fixture["errorTaxonomy"]["invalidInputOrUnsupportedCapability"].as_str(),
        Some("BAD_REQUEST")
    );
    assert_eq!(
        fixture["errorTaxonomy"]["spacePermissionDenied"].as_str(),
        Some("UNAUTHORIZED")
    );
    assert_eq!(
        fixture["errorTaxonomy"]["missingOrForeignPrivateResource"].as_str(),
        Some("NOT_FOUND")
    );

    let mut seen_ids = HashSet::new();
    let admission_cases = fixture["admissionCases"].as_array().unwrap();
    assert_eq!(admission_cases.len(), 3);
    for case in admission_cases {
        let id = case["id"].as_str().unwrap();
        assert!(seen_ids.insert(id.to_string()), "duplicate case id {id}");
        assert_eq!(case["expectedCode"].as_str(), Some("UNAUTHORIZED"));
    }

    let control_cases = fixture["controlCases"].as_array().unwrap();
    assert_eq!(control_cases.len(), 15);
    for case in control_cases {
        let id = case["id"].as_str().unwrap();
        assert!(seen_ids.insert(id.to_string()), "duplicate case id {id}");
        let code = case["expectedCode"].as_str().unwrap();
        assert!(
            matches!(
                code,
                "BAD_REQUEST" | "UNAUTHORIZED" | "NOT_FOUND" | "SUCCESS"
            ),
            "unexpected code {code} in {id}"
        );
        if let Some(target) = case.get("target").and_then(Value::as_str) {
            assert!(
                is_management_target(target),
                "unknown target {target} in {id}"
            );
        }
        if let Some(targets) = case.get("targets").and_then(Value::as_array) {
            assert!(!targets.is_empty(), "empty targets in {id}");
            for target in targets {
                let target = target.as_str().unwrap();
                assert!(
                    is_management_target(target),
                    "unknown target {target} in {id}"
                );
            }
        }
    }
}
