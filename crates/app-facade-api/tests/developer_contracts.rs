use app_facade_api::{authorization, developer_contracts::*, routing};
use serde_json::json;

#[test]
fn contracts_require_a_hub_and_space_read_authority() {
    for target in [LIST_TARGET, EXPORT_TARGET] {
        assert_eq!(
            routing::route_policy_for_target(target).unwrap().execution,
            routing::ExecutionSelector::Hub
        );
        assert_eq!(
            authorization::required(target),
            authorization::required("/app/integration/preview/status")
        );
    }
}

#[test]
fn input_selects_only_a_defined_source_without_injecting_versions_or_preview() {
    let request: ExportRequest =
        serde_json::from_value(json!({"selected":["basic.device.command.powerOnOff"]})).unwrap();
    request.validate().unwrap();
    for field in [
        "spaceId",
        "schemaMode",
        "environment",
        "version",
        "snapshot",
    ] {
        let mut value = serde_json::to_value(&request).unwrap();
        value[field] = json!("forbidden");
        assert!(serde_json::from_value::<ExportRequest>(value).is_err());
    }
    for selected in [
        vec![],
        vec![
            "basic.device.command.powerOnOff",
            "basic.device.command.powerOnOff",
        ],
        vec!["basic.device.command.bad/name"],
    ] {
        let request: ExportRequest = serde_json::from_value(json!({"selected":selected})).unwrap();
        assert!(request.validate().is_err());
    }
    assert!(serde_json::from_value::<ExportRequest>(
        json!({"selected":["basic.device.command.powerOnOff"],"ifNoneMatch":"latest"})
    )
    .unwrap()
    .validate()
    .is_err());
}

#[test]
fn source_is_explicit_and_rejects_arbitrary_channels() {
    for (name, expected) in [
        ("published", ContractSource::Published),
        ("space", ContractSource::Space),
    ] {
        let input: ExportRequest = serde_json::from_value(
            json!({"selected":["U-alice_lamp.device.command.set"],"source":name}),
        )
        .unwrap();
        input.validate().unwrap();
        assert_eq!(input.source, expected);
        let list: ListRequest =
            serde_json::from_value(json!({"integrationId":"U-alice_lamp.device","source":name}))
                .unwrap();
        list.validate().unwrap();
        assert_eq!(list.source, expected);
    }
    for source in [
        json!("preview"),
        json!("stg"),
        json!(null),
        json!({"snapshot":"forged"}),
    ] {
        assert!(serde_json::from_value::<ExportRequest>(
            json!({"selected":["basic.device.command.powerOnOff"],"source":source})
        )
        .is_err());
    }
}
