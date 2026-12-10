use core_api::messaging::{
    parse_messaging_command, MessagingCommandParse, MessagingSystemCommand,
    GATEWAY_BEHAVIOR_CONFORMANCE_JSON,
};
use serde_json::Value;
use std::collections::HashSet;

#[test]
fn messaging_gateway_behavior_conformance_fixture_is_valid_and_manifest_linked() {
    let manifest: Value = serde_json::from_str(include_str!("../manifest/core.v1.json")).unwrap();
    assert_eq!(
        manifest["protocols"]["messaging"]["gatewayBehaviorFixtures"].as_str(),
        Some("fixtures/messaging-gateway-behavior.conformance.json")
    );

    let fixture: Value = serde_json::from_str(GATEWAY_BEHAVIOR_CONFORMANCE_JSON).unwrap();
    assert_eq!(fixture["schemaVersion"].as_u64(), Some(1));
    assert_eq!(
        fixture["contract"].as_str(),
        Some("mhome.messaging.gateway-behavior.v1")
    );

    let mut seen_ids = HashSet::new();
    for section in [
        "inboundCommandCases",
        "inboundMediaCases",
        "inboundTurnAndActionCases",
    ] {
        let cases = fixture[section].as_array().unwrap();
        assert!(!cases.is_empty(), "{section} must not be empty");
        for case in cases {
            let id = case["id"].as_str().unwrap();
            assert!(seen_ids.insert(id.to_string()), "duplicate case id {id}");
        }
    }

    let outbound = fixture["outboundProjectionCases"].as_object().unwrap();
    for key in ["notificationPolicy", "dialogPolicy", "markdownProjection"] {
        let cases = outbound[key].as_array().unwrap();
        assert!(!cases.is_empty(), "outbound.{key} must not be empty");
        for case in cases {
            let id = case["id"].as_str().unwrap();
            assert!(seen_ids.insert(id.to_string()), "duplicate case id {id}");
        }
    }

    for case in outbound["notificationPolicy"].as_array().unwrap() {
        let level = case["eventLevel"].as_str().unwrap();
        assert!(
            matches!(level, "alert" | "notify" | "chat"),
            "invalid eventLevel {level}"
        );
        for item in case["routeLevels"].as_array().unwrap() {
            let item = item.as_str().unwrap();
            assert!(
                matches!(item, "alert" | "notify" | "chat"),
                "invalid routeLevel {item}"
            );
        }
    }

    // Verify command parsing agrees with INB-01..INB-04 switch cases.
    assert_eq!(
        parse_messaging_command("/switch 2"),
        MessagingCommandParse::Command(MessagingSystemCommand::Switch { selection: 2 })
    );
    assert_eq!(
        parse_messaging_command("/switch abc"),
        MessagingCommandParse::InvalidSwitch
    );
    assert_eq!(
        parse_messaging_command("/switch"),
        MessagingCommandParse::InvalidSwitch
    );

    let inb15 = fixture["inboundTurnAndActionCases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"].as_str() == Some("INB-15"))
        .expect("INB-15 case must exist");
    assert_eq!(
        inb15["scenario"].as_str(),
        Some("turn_submit_error_retries_quietly_then_notifies_once_and_terminates")
    );
    assert_eq!(inb15["maxAttempts"].as_u64(), Some(3));
    assert_eq!(inb15["expectError"].as_bool(), Some(false));
    assert_eq!(inb15["expectedReplyCount"].as_u64(), Some(1));
}
