use conversation_api::execution::{
    AgentCommand,
    wire::{Envelope, Payload},
};
use serde_json::Value;

#[test]
fn all_cloud_input_kinds_admit_without_sender_prepared_context() {
    let corpus: Value =
        serde_json::from_str(include_str!("../fixtures/owner-inputs/conformance.json")).unwrap();
    let schema: Value =
        serde_json::from_str(include_str!("../schema/execution/envelope.v2.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for (group, expected) in [("valid", true), ("invalid", false)] {
        for case in corpus[group].as_array().unwrap() {
            assert_eq!(
                validator.is_valid(&case["value"]),
                expected,
                "schema: {}",
                case["name"]
            );
            let decoded = Envelope::decode_json(&case["value"].to_string());
            if case["value"]["payload"]["payload"]
                .get("context_generation")
                .is_some()
            {
                assert!(
                    serde_json::from_value::<conversation_api::execution::wire::CommandRequest>(
                        case["value"]["payload"]["payload"].clone()
                    )
                    .is_err(),
                    "retired fields must not be silently ignored by typed adapters"
                );
            }
            assert_eq!(
                decoded.is_ok(),
                expected,
                "Rust: {}: {decoded:?}",
                case["name"]
            );
            if let Ok(envelope) = decoded {
                assert_eq!(serde_json::to_value(&envelope).unwrap(), case["value"]);
                let Payload::Command(request) = envelope.payload else {
                    panic!("command")
                };
                let context = request.command.context().clone();
                let input: AgentCommand = request.command.into();
                input.validate_context_inputs().unwrap();
                match input {
                    AgentCommand::Enqueue {
                        context: actual,
                        context_boundary,
                        ..
                    }
                    | AgentCommand::SubmitInteraction {
                        context: actual,
                        context_boundary,
                        ..
                    } => {
                        assert_eq!(actual, context);
                        assert!(
                            context_boundary.is_none(),
                            "the owner has not prepared facts yet"
                        );
                    }
                    AgentCommand::Steer {
                        context: actual,
                        inputs,
                    } => {
                        assert_eq!(actual, context);
                        assert!(inputs.iter().all(|input| input.context_boundary.is_none()));
                    }
                    AgentCommand::Cancel { context: actual } => assert_eq!(actual, context),
                }
            }
        }
    }
}

#[test]
fn a_steering_actor_cannot_claim_another_personal_thread() {
    let mut input: Value =
        serde_json::from_str(include_str!("../fixtures/execution/steer.v2.json")).unwrap();
    input["payload"]["payload"]["command"]["inputs"][0]["actor"]["principal"]["userId"] =
        "another-user".into();
    assert!(Envelope::decode_json(&input.to_string()).is_err());
}
