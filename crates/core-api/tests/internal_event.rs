use core_api::internal_event::{InternalEvent, MAX_INTERNAL_EVENT_BYTES};
use serde_json::Value;

fn corpus() -> Value {
    serde_json::from_str(include_str!("../fixtures/internal-event.conformance.json")).unwrap()
}

#[test]
fn shared_corpus_matches_schema_and_strict_rust_decoder() {
    let schema = jsonschema::validator_for(
        &serde_json::from_str::<Value>(include_str!("../schema/internal-event.v1.schema.json"))
            .unwrap(),
    )
    .unwrap();
    for (group, shape, semantic) in [
        ("valid", true, true),
        ("invalid", false, false),
        ("binding_invalid", true, false),
    ] {
        for case in corpus()[group].as_array().unwrap() {
            let value = &case["value"];
            assert_eq!(schema.is_valid(value), shape, "schema: {}", case["name"]);
            let parsed = InternalEvent::decode_json(&value.to_string());
            assert_eq!(
                parsed.is_ok(),
                semantic,
                "Rust: {}: {parsed:?}",
                case["name"]
            );
            if let Ok(event) = parsed {
                assert_eq!(serde_json::to_value(event).unwrap(), *value);
            }
        }
    }
}

#[test]
fn schema_catalog_has_a_rust_roundtrip_fixture_for_every_event() {
    let schema: Value =
        serde_json::from_str(include_str!("../schema/internal-event.v1.schema.json")).unwrap();
    let corpus = corpus();
    for kind in schema["$defs"]["event"]["properties"]["event_type"]["enum"]
        .as_array()
        .unwrap()
    {
        let fixture = corpus["valid"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["value"]["event_type"] == *kind)
            .unwrap();
        InternalEvent::decode_json(&fixture["value"].to_string()).unwrap();
    }
}

#[test]
fn wire_budget_duplicate_keys_and_multiple_documents_are_rejected() {
    let source = corpus()["valid"][0]["value"].to_string();
    assert!(InternalEvent::decode_json(&format!("{source} {{}}")).is_err());
    assert!(InternalEvent::decode_json(&source.replacen(
        "\"schema_version\":1",
        "\"schema_version\":1,\"schema_version\":1",
        1
    ))
    .is_err());
    assert!(InternalEvent::decode_json(&format!(
        "{}{}",
        " ".repeat(MAX_INTERNAL_EVENT_BYTES),
        source
    ))
    .is_err());
    // A compact valid document remains below the wire cap even with maximal identifiers/fields.
    let mut event = InternalEvent::decode_json(&source).unwrap();
    event.changed_fields = (0..32).map(|n| format!("{n:064}")).collect();
    event.event_id = "x".repeat(128);
    event.resource_revision = Some("v".repeat(128));
    let encoded = serde_json::to_string(&event).unwrap();
    assert!(encoded.len() < MAX_INTERNAL_EVENT_BYTES);
    InternalEvent::decode_json(&encoded).unwrap();
}

#[test]
fn receiving_transport_must_bind_origin_independently() {
    let event = InternalEvent::decode_json(&corpus()["valid"][0]["value"].to_string()).unwrap();
    let mut trusted = event.origin.clone();
    assert!(event.validate_origin(&trusted).is_ok());
    trusted.deployment = "aliyun-production".into();
    assert!(event.validate_origin(&trusted).is_err());
    trusted = event.origin.clone();
    trusted.process_id = "replacement-process".into();
    assert!(event.validate_origin(&trusted).is_err());
}
