use app_facade_api::{
    authorization::{required, OperationPolicy},
    recording, response,
    routing::{route_policy_for_target, ExecutionSelector},
    widget_presentation::{self, ListInput, ListOutput, SummaryInput, WidgetType},
    FacadeResponse, ResponseDetail,
};
use serde_json::{json, Value};

#[test]
fn widget_presentation_conformance_fixture_validates_all_types_and_projections() {
    let fixture: Value = serde_json::from_str(widget_presentation::CONFORMANCE).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);

    let mut items = Vec::new();
    for case in cases {
        let widget_type: WidgetType = serde_json::from_value(case["type"].clone()).unwrap();
        let expected = case["expectedFields"].as_object().unwrap();
        assert_eq!(expected["type"], widget_type.as_str());
        assert_eq!(expected["id"], case["id"]);
        assert_eq!(expected["displayName"], case["displayName"]);
        for absent in case["absentFields"].as_array().unwrap() {
            let key = absent.as_str().unwrap();
            assert!(
                !expected.contains_key(key),
                "case {} unexpectedly contains absent field {key}",
                case["id"]
            );
        }
        items.push(case["expectedFields"].clone());
    }

    let payload = serde_json::to_value(ListOutput {
        items: items.clone(),
        automation_names: Default::default(),
    })
    .unwrap();
    let full = serde_json::to_value(
        response::present(
            widget_presentation::LIST,
            payload.clone(),
            ResponseDetail::Full,
        )
        .unwrap(),
    )
    .unwrap();
    let essential = serde_json::to_value(
        response::present_in_timezone(
            widget_presentation::LIST,
            payload,
            ResponseDetail::Essential,
            "UTC",
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(full["status"], "success");
    assert_eq!(essential["status"], "success");
    assert_eq!(full["data"]["items"], Value::Array(items));
    let parsed_essential: Value =
        serde_yaml::from_str(essential["data"].as_str().unwrap()).unwrap();
    assert_eq!(
        parsed_essential["items"][2]["nextTimestamp"],
        "2026-11-06 21:20:00 +00:00 (UTC)"
    );
}

#[test]
fn widget_summary_input_rejects_unknown_fields_and_blank_sources() {
    assert!(serde_json::from_str::<SummaryInput>(r#"{"mode":"full"}"#).is_err());
    assert!(serde_json::from_str::<SummaryInput>(r#"{"type":"title"}"#).is_err());
    assert!(serde_json::from_str::<ListInput>(r#"{"type":"title"}"#).is_err());

    for invalid_source in ["", " ", "unknown", "DATA"] {
        let input: SummaryInput =
            serde_json::from_value(json!({"excludeSources": [invalid_source]})).unwrap();
        assert!(
            input.validate().is_err(),
            "expected invalid source {invalid_source:?} to fail validation"
        );
    }

    for valid_source in ["widget", "automation", "special", "twin", "weather"] {
        let input: SummaryInput = serde_json::from_value(json!({
            "type": "data",
            "excludeSources": [valid_source]
        }))
        .unwrap();
        input.validate().unwrap();
    }
}

#[test]
fn widget_resource_read_manifest_includes_all_shared_widget_reads() {
    let manifest: Value =
        serde_json::from_str(include_str!("../manifest/app-facade.v1.json")).unwrap();
    let targets: Vec<&str> = manifest["domains"]["resourceRead"]["requestTargets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for target in [
        "/app/widget/list",
        "/app/widget/detail/get",
        "/app/widget/value/get",
        "/app/widget/history/list",
    ] {
        assert!(
            targets.contains(&target),
            "missing {target} in resourceRead"
        );
        assert_eq!(
            required(target),
            Some(OperationPolicy::SpaceRead),
            "{target}"
        );
        assert_eq!(
            route_policy_for_target(target).unwrap().execution,
            ExecutionSelector::SpaceMode,
            "{target}"
        );
    }
}

#[test]
fn widget_list_and_detail_handle_pending_deletion_and_option_labels_consistently() {
    let list_data = json!({
        "widgets": [
            {
                "id": "live-d",
                "type": "basic.widget.DataWidget",
                "displayName": "Mode",
                "pendingDeletion": null
            },
            {
                "id": "deleting-d",
                "type": "basic.widget.DataWidget",
                "displayName": "Old Mode",
                "pendingDeletion": true
            }
        ]
    });
    let list_essential = response::essential("/app/widget/list", &list_data);
    assert!(list_essential["widgets"][0]
        .get("pendingDeletion")
        .is_none());
    assert_eq!(list_essential["widgets"][1]["pendingDeletion"], true);

    let detail_data = json!({
        "items": [
            {
                "requestedId": "live-d",
                "found": true,
                "widget": {
                    "id": "live-d",
                    "type": "data",
                    "displayName": "Mode",
                    "options": ["home", "away"],
                    "optionLabelRef": "basic.widget#home_mode",
                    "valueOptions": [
                        {"value": "home", "title": "Home"},
                        {"value": "away", "title": "Away"}
                    ],
                    "pendingDeletion": null
                }
            },
            {
                "requestedId": "deleting-d",
                "found": true,
                "widget": {
                    "id": "deleting-d",
                    "type": "data",
                    "displayName": "Old Mode",
                    "optionLabelRef": null,
                    "valueOptions": null,
                    "pendingDeletion": true
                }
            }
        ]
    });
    let detail_essential = response::essential("/app/widget/detail/get", &detail_data);
    let live = &detail_essential["items"][0]["widget"];
    assert_eq!(live["optionLabelRef"], "basic.widget#home_mode");
    assert_eq!(live["valueOptions"].as_array().unwrap().len(), 2);
    assert!(live.get("pendingDeletion").is_none());

    let deleting = &detail_essential["items"][1]["widget"];
    assert!(deleting.get("optionLabelRef").is_none());
    assert!(deleting.get("valueOptions").is_none());
    assert_eq!(deleting["pendingDeletion"], true);
}

#[test]
fn widget_recording_uses_only_canonical_camel_case_fields() {
    let ok = FacadeResponse::acknowledged();
    let canonical = recording::project(
        "/app/widget/circadian/config/update",
        &json!({"widgetId": "sun-c", "locationId": "loc-1"}),
        &ok,
    )
    .unwrap();
    assert_eq!(canonical["widgetId"], "sun-c");
    assert_eq!(canonical["locationId"], "loc-1");

    assert!(recording::project(
        "/app/widget/circadian/config/update",
        &json!({"widget_id": "sun-c", "location_id": "loc-1"}),
        &ok,
    )
    .is_none());
}
