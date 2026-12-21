use app_facade_api::object_reference::ObjectReference;
use serde_json::Value;

#[test]
fn object_reference_shared_contract() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../fixtures/object-reference.v1.json")).unwrap();
    let schema: Value =
        serde_json::from_str(include_str!("../schema/object-reference.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for input in fixtures["valid"].as_array().unwrap() {
        assert!(validator.is_valid(input), "{input}");
        let reference: ObjectReference = serde_json::from_value(input.clone()).unwrap();
        reference.validate().unwrap();
        assert_eq!(serde_json::to_value(reference).unwrap(), *input);
    }
    for input in fixtures["invalid"].as_array().unwrap() {
        assert!(!validator.is_valid(input), "{input}");
        assert!(
            serde_json::from_value::<ObjectReference>(input.clone())
                .map(|r| r.validate().is_err())
                .unwrap_or(true),
            "{input}"
        );
    }
    for case in fixtures["identity"].as_array().unwrap() {
        let a: ObjectReference = serde_json::from_value(case["left"].clone()).unwrap();
        let b: ObjectReference = serde_json::from_value(case["right"].clone()).unwrap();
        assert_eq!(a.same_identity(&b), case["equal"].as_bool().unwrap());
        assert_eq!(a.same_binding(&b), case["sameBinding"].as_bool().unwrap());
    }
}

#[test]
fn deserialize_reference_before_internal_tag_buffering() {
    use app_facade_api::reference_resolution::ResolveInput;
    for case in
        serde_json::from_str::<Vec<Value>>(include_str!("../fixtures/reference-integers.v1.json"))
            .unwrap()
    {
        let literal = case["literal"].as_str().unwrap();
        let raw = r#"{"context":{"index":NUMBER},"id":"1","type":"a.Item","source":{"packageId":"a"},"_type":"EntityRef"}"#.replace("NUMBER", literal);
        let batch =
            format!(r#"{{"references":[{{"_type":"TwinRef","type":"a.T","uid":"1"}},{raw}]}}"#);
        let single = serde_json::from_str::<ObjectReference>(&raw);
        let result = serde_json::from_str::<ResolveInput>(&batch);
        if let Some(expected) = case["canonical"].as_str() {
            let input = result.unwrap();
            input.validated().unwrap();
            let first = single.unwrap();
            assert!(first.same_binding(&input.references[1]));
            let encoded = serde_json::to_value(&first).unwrap();
            assert_eq!(
                encoded["context"]["index"].to_string(),
                expected,
                "{literal}"
            );
            assert!(serde_json::from_value::<ObjectReference>(encoded)
                .unwrap()
                .same_binding(&first));
        } else {
            assert!(single.is_err() && result.is_err(), "{literal}");
        }
    }
}
