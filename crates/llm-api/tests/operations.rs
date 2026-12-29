use llm_api::operations::*;
use serde_json::{json, Value};
#[test]
fn shared_operations() {
    let operations: Value =
        serde_json::from_str(include_str!("../schema/model-operations.v1.schema.json")).unwrap();
    let inputs: Value = serde_json::from_str(include_str!(
        "../fixtures/model-operations.conformance.json"
    ))
    .unwrap();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for case in inputs[group].as_array().unwrap() {
            let name = case["type"].as_str().unwrap();
            let def = json!({"$defs":operations["$defs"],"$ref":format!("#/$defs/{name}")});
            assert_eq!(
                jsonschema::validator_for(&def)
                    .unwrap()
                    .is_valid(&case["value"]),
                expected,
                "{case}"
            );
            let v = case["value"].clone();
            let ok = match name {
                "Capabilities" => serde_json::from_value::<LlmCapabilitiesResponse>(v).is_ok(),
                "DecisionRequest" => serde_json::from_value::<DecisionRequest>(v).is_ok(),
                "DecisionResult" => serde_json::from_value::<DecisionResult>(v).is_ok(),
                "AsrRequest" => serde_json::from_value::<llm_api::service::AsrRequest>(v).is_ok(),
                "CapabilitiesInput" => serde_json::from_value::<CapabilitiesInput>(v).is_ok(),
                "Transcript" => serde_json::from_value::<Transcript>(v).is_ok(),
                _ => panic!("unexpected case {case}"),
            };
            assert_eq!(ok, expected, "{case}");
        }
    }
}
