use core_api::MwsMessage;
use serde_json::{json, Value};

#[test]
fn preference_reports_are_scoped_field_only_invalidations() {
    let manifest: Value = serde_json::from_str(include_str!("../manifest/core.v1.json")).unwrap();
    let protocol = &manifest["protocols"]["spacePreferenceReport"];
    let target = protocol["target"].as_str().unwrap();
    assert_eq!(target, "/space/preference/reportUpdate");
    let examples: Vec<Value> = serde_json::from_str(include_str!(
        "../fixtures/space-preference-report.conformance.json"
    ))
    .unwrap();
    let cases = [vec!["language", "temperatureUnit"], vec![]];
    assert_eq!(examples.len(), cases.len());
    for (example, fields) in examples.into_iter().zip(cases) {
        let report = MwsMessage::space_server_data(
            "s".into(),
            target.into(),
            json!({"fields": fields}).to_string(),
            None,
        );
        assert_eq!(serde_json::to_value(&report).unwrap(), example);
        let parsed: MwsMessage = serde_json::from_value(example).unwrap();
        assert_eq!(parsed.space_id, report.space_id);
        assert_eq!(parsed.payload, report.payload);
    }
}
