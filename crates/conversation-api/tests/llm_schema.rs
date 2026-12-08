#[test]
fn execution_embeds_canonical_llm_schema_without_drift() {
    let llm: serde_json::Value = serde_json::from_str(llm_api::MESSAGE_SCHEMA).unwrap();
    let execution: serde_json::Value =
        serde_json::from_str(include_str!("../schema/execution/envelope.v1.schema.json")).unwrap();
    for (name, definition) in llm["$defs"].as_object().unwrap() {
        assert_eq!(definition, &execution["$defs"][name], "{name}");
    }
}

#[test]
fn shared_continuation_corpus_matches_both_schema_entrypoints() {
    let corpus: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/llm-continuation/conformance.json"
    ))
    .unwrap();
    let canonical: serde_json::Value = serde_json::from_str(llm_api::MESSAGE_SCHEMA).unwrap();
    let mut embedded: serde_json::Value =
        serde_json::from_str(include_str!("../schema/execution/envelope.v1.schema.json")).unwrap();
    embedded["$ref"] = "#/$defs/message".into();
    for schema in [canonical, embedded] {
        let validator = jsonschema::validator_for(&schema).unwrap();
        for (group, expected) in [("valid", true), ("invalid", false)] {
            for case in corpus[group].as_array().unwrap() {
                assert_eq!(
                    validator.is_valid(&case["value"]),
                    case["schemaValid"].as_bool().unwrap_or(expected),
                    "{}: {}",
                    schema["$id"],
                    case["name"],
                );
            }
        }
    }
}

#[test]
fn shared_continuation_corpus_preserves_rust_accept_and_canonical_emit() {
    let corpus: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/llm-continuation/conformance.json"
    ))
    .unwrap();
    let schema: serde_json::Value = serde_json::from_str(llm_api::MESSAGE_SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for case in corpus[group].as_array().unwrap() {
            let message = &case["value"];
            let prefix = usize::from(message["role"] == "system");
            let decoded: Result<llm_api::service::LlmCompleteRequest, _> =
                serde_json::from_value(serde_json::json!({
                    "messages": [message],
                    "staticPrefixMessages": prefix,
                }));
            let valid = decoded
                .as_ref()
                .is_ok_and(|request| request.validate_prompt_layout().is_ok());
            assert_eq!(valid, expected, "{}", case["name"]);
            if valid {
                let decoded = decoded.unwrap();
                let canonical = serde_json::to_value(&decoded.messages[0]).unwrap();
                assert!(validator.is_valid(&canonical), "{}", case["name"]);
                if message["continuation"].is_null() {
                    assert!(decoded.messages[0].continuation.is_none());
                    assert!(canonical.get("continuation").is_none());
                }
            }
        }
    }
}
