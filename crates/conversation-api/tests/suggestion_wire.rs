use conversation_api::execution::wire::{Envelope, Payload, SuggestionPayload};
use serde_json::{Value, json};
fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/execution/suggestion.v2.json")).unwrap()
}
fn schema() -> jsonschema::Validator {
    jsonschema::validator_for(
        &serde_json::from_str::<Value>(include_str!("../schema/execution/envelope.v2.schema.json"))
            .unwrap(),
    )
    .unwrap()
}
#[test]
fn background_generation_uses_the_same_bound_transport_without_a_chat_identity() {
    let input = fixture();
    assert!(schema().is_valid(&input));
    let envelope = Envelope::decode_json(&input.to_string()).unwrap();
    assert_eq!(serde_json::to_value(&envelope).unwrap(), input);
    let Payload::Suggestion(message) = envelope.payload else {
        panic!()
    };
    assert!(matches!(
        message.payload,
        SuggestionPayload::Generate { .. }
    ));
    for field in ["actor", "thread_id", "surface_id", "payer"] {
        assert!(input["payload"]["payload"]["context"].get(field).is_none());
    }
}
#[test]
fn background_transport_rejects_forged_identity_and_unknown_fields() {
    for path in [
        "/payload/payload/context",
        "/payload/payload/payload",
        "/metadata",
    ] {
        let mut value = fixture();
        value.pointer_mut(path).unwrap()["unexpected"] = json!(true);
        assert!(Envelope::decode_json(&value.to_string()).is_err(), "{path}");
        assert!(!schema().is_valid(&value), "{path}");
    }
    for (path, value) in [
        (
            "/payload/payload/context/trigger",
            json!({"type":"SCHEDULED","userId":"forged"}),
        ),
        ("/payload/payload/payload/input", json!([])),
        ("/payload/payload/context/deadlineUnixMs", json!(0)),
    ] {
        let mut input = fixture();
        *input.pointer_mut(path).unwrap() = value;
        assert!(Envelope::decode_json(&input.to_string()).is_err(), "{path}");
        assert!(!schema().is_valid(&input), "{path}");
    }
}
#[test]
fn cancellation_and_failure_are_terminal_messages_not_chat_commands() {
    for payload in [
        json!({"type":"cancel"}),
        json!({"type":"failed","error":{"kind":"unavailable","message":"connection closed","retry_after_ms":null}}),
    ] {
        let mut input = fixture();
        input["payload"]["payload"]["payload"] = payload;
        assert!(schema().is_valid(&input));
        assert!(Envelope::decode_json(&input.to_string()).is_ok());
    }
}

#[test]
fn suggestion_generation_reuses_frozen_model_plan_validation() {
    for (field, value) in [
        ("backend", json!(" ")),
        ("profile", json!("")),
        ("model", json!("")),
        ("context_window_tokens", json!(20_000)),
        ("temperature", json!(-1)),
        ("provider_preferences", json!([""])),
    ] {
        let mut input = fixture();
        input["payload"]["payload"]["payload"]["llm_plan"]["route"][field] = value;
        assert!(
            Envelope::decode_json(&input.to_string()).is_err(),
            "{field}"
        );
    }
}

#[test]
fn nested_route_and_error_fields_remain_closed() {
    for (payload, field) in [
        (
            json!({"type":"failed","error":{"kind":"unavailable","message":"offline","retry_after_ms":null,"unexpected":true}}),
            "error",
        ),
        (
            json!({"type":"generate","input":{},"facts":{},"llm_plan":{}}),
            "generate",
        ),
    ] {
        let mut input = fixture();
        if field == "generate" {
            input["payload"]["payload"]["payload"]["llm_plan"]["route"]["unexpected"] = json!(true);
        } else {
            input["payload"]["payload"]["payload"] = payload;
        }
        assert!(!schema().is_valid(&input));
        assert!(Envelope::decode_json(&input.to_string()).is_err());
    }
}

#[test]
fn generation_preserves_decimal_model_parameters_on_both_decode_paths() {
    // Exercise both a raw wire message and the Value round trip used by the
    // cloud transport. Run this suite with serde_json/arbitrary_precision too.
    for temperature in ["null", "0", "0.5", "1.0", "1e-1"] {
        for maximum in ["null", "2.0", "1.5"] {
            let raw = include_str!("../fixtures/execution/suggestion.v2.json")
                .replace(
                    "\"temperature\": 0.5",
                    &format!("\"temperature\": {temperature}"),
                )
                .replace(
                    "\"temperatureMax\": null",
                    &format!("\"temperatureMax\": {maximum}"),
                );
            let input: Value = serde_json::from_str(&raw).unwrap();
            for encoded in [raw, input.to_string()] {
                let envelope = Envelope::decode_json(&encoded).unwrap_or_else(|error| {
                    panic!("temperature={temperature}, maximum={maximum}: {error}")
                });
                assert_eq!(
                    serde_json::from_value::<Envelope>(input.clone()).unwrap(),
                    envelope
                );
                let Payload::Suggestion(message) = envelope.payload else {
                    panic!()
                };
                let SuggestionPayload::Generate { llm_plan, .. } = message.payload else {
                    panic!()
                };
                assert_eq!(
                    llm_plan.route.temperature,
                    serde_json::from_str::<Option<f64>>(temperature).unwrap()
                );
                assert_eq!(
                    llm_plan
                        .route
                        .model_snapshot
                        .generation_support
                        .temperature_max,
                    serde_json::from_str::<Option<f64>>(maximum).unwrap()
                );
            }
        }
    }
}

#[test]
fn generation_rejects_non_numeric_model_parameters() {
    for path in [
        "/payload/payload/payload/llm_plan/route/temperature",
        "/payload/payload/payload/llm_plan/route/model_snapshot/generation_support/temperatureMax",
    ] {
        for invalid in [json!("0.5"), json!(true), json!([]), json!({"value": 0.5})] {
            let mut input = fixture();
            *input.pointer_mut(path).unwrap() = invalid;
            assert!(
                Envelope::decode_json(&input.to_string()).is_err(),
                "{path}: {input}"
            );
        }
    }
}

#[test]
fn optional_temperature_can_be_omitted() {
    let mut input = fixture();
    input["payload"]["payload"]["payload"]["llm_plan"]["route"]
        .as_object_mut()
        .unwrap()
        .remove("temperature");
    let envelope = Envelope::decode_json(&input.to_string()).unwrap();
    let Payload::Suggestion(message) = envelope.payload else {
        panic!()
    };
    let SuggestionPayload::Generate { llm_plan, .. } = message.payload else {
        panic!()
    };
    assert_eq!(llm_plan.route.temperature, None);
}

#[test]
fn opaque_input_keeps_json_number_precision() {
    let expected: Value = serde_json::from_str(
        r#"{"large":9007199254740993,"decimal":0.12345678901234567890123456789}"#,
    )
    .unwrap();
    let mut input = fixture();
    input["payload"]["payload"]["payload"]["input"] = expected.clone();
    let envelope = Envelope::decode_json(&input.to_string()).unwrap();
    let Payload::Suggestion(message) = envelope.payload else {
        panic!()
    };
    let SuggestionPayload::Generate { input, .. } = message.payload else {
        panic!()
    };
    assert_eq!(input, expected);
    assert_eq!(input.to_string(), expected.to_string());
}

#[test]
fn all_closed_payload_fields_still_reject_unknown_fields() {
    let error = json!({"kind":"unavailable","message":"offline","retry_after_ms":null});
    let mut completed = fixture();
    completed["payload"]["payload"]["payload"] = json!({
        "type":"completed", "result":{},
        "failures":[{"candidate_index":0,"error":error}],
        "usage":conversation_api::execution::UsageSummary::default(),
    });
    let mut failed = fixture();
    failed["payload"]["payload"]["payload"] = json!({"type":"failed","error":error});
    for (baseline, path) in [
        (fixture(), "/payload/payload/payload/facts"),
        (fixture(), "/payload/payload/payload/llm_plan"),
        (fixture(), "/payload/payload/payload/llm_plan/route"),
        (
            fixture(),
            "/payload/payload/payload/llm_plan/route/model_snapshot/generation_support",
        ),
        (completed.clone(), "/payload/payload/payload/usage"),
        (completed, "/payload/payload/payload/failures/0/error"),
        (failed, "/payload/payload/payload/error"),
    ] {
        Envelope::decode_json(&baseline.to_string()).expect("valid baseline must decode");
        for extra in [json!(true), Value::Null] {
            let mut input = baseline.clone();
            input.pointer_mut(path).unwrap()["unexpected"] = extra;
            let error = Envelope::decode_json(&input.to_string())
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("unknown") && error.contains("unexpected"),
                "{path}: {error}"
            );
        }
    }
}

#[test]
fn integer_usage_fields_still_reject_decimal_and_string_values() {
    for invalid in [json!(0.5), json!("1"), json!({"value":1})] {
        let mut input = fixture();
        input["payload"]["payload"]["payload"] = json!({
            "type":"completed", "result":{}, "failures":[],
            "usage":conversation_api::execution::UsageSummary::default(),
        });
        input["payload"]["payload"]["payload"]["usage"]["input_tokens"] = invalid;
        assert!(Envelope::decode_json(&input.to_string()).is_err());
    }
}

#[test]
fn adoption_has_its_own_authenticated_principal_and_strict_payload() {
    let mut input = fixture();
    input["payload"]["payload"]["payload"]["type"] = json!("adopt");
    assert!(Envelope::decode_json(&input.to_string()).is_err());
    input["payload"]["payload"]["context"]["trigger"] =
        json!({"type":"ADOPTION","principal":{"kind":"user","userId":"adopter"}});
    assert!(schema().is_valid(&input));
    assert!(Envelope::decode_json(&input.to_string()).is_ok());
    let mut wrong = input.clone();
    wrong["payload"]["payload"]["payload"]["type"] = json!("generate");
    assert!(Envelope::decode_json(&wrong.to_string()).is_err());
    input["payload"]["payload"]["context"]["trigger"]["principal"]["payer"] = json!("forged");
    assert!(!schema().is_valid(&input));
    assert!(Envelope::decode_json(&input.to_string()).is_err());
}
