use llm_api::{
    CompletionRequest, ContentPart, Continuation, Message, MessageRole, ModelConstraints,
    PromptLayoutError, UseCase,
};
use serde_json::json;

fn request() -> CompletionRequest {
    CompletionRequest {
        use_case: UseCase("chat".into()),
        messages: vec![
            Message::text(MessageRole::System, "fixed instructions"),
            Message::text(MessageRole::User, "hello"),
        ],
        static_prefix_messages: Some(1),
        tools: vec![],
        constraints: ModelConstraints::default(),
        max_output_tokens: None,
        diagnostics: false,
    }
}

#[test]
fn context_updates_preserve_the_existing_prefix_and_their_history_position() {
    let mut first = request();
    let head = first.messages[..1].to_vec();
    first
        .messages
        .push(Message::text(MessageRole::Context, "Home: New York"));
    first
        .messages
        .push(Message::text(MessageRole::User, "What time is it at home?"));
    assert!(first.validate_prompt_layout().is_ok());
    let encoded = serde_json::to_value(&first).unwrap();
    let decoded: CompletionRequest = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, first);
    assert_eq!(decoded.messages[..1], head);
    assert_eq!(decoded.messages[2].role, MessageRole::Context);
    assert_eq!(decoded.messages[3].role, MessageRole::User);
}

#[test]
fn context_requires_explicit_boundary_and_cannot_be_hoisted_into_the_prefix() {
    let mut r = request();
    r.messages
        .push(Message::text(MessageRole::Context, "updated facts"));
    r.static_prefix_messages = None;
    assert_eq!(
        r.validate_prompt_layout(),
        Err(PromptLayoutError::MissingStaticPrefix)
    );
    r.static_prefix_messages = Some(3);
    assert_eq!(
        r.validate_prompt_layout(),
        Err(PromptLayoutError::NonSystemPrefix)
    );
    r.static_prefix_messages = Some(4);
    assert_eq!(
        r.validate_prompt_layout(),
        Err(PromptLayoutError::PrefixOutOfBounds)
    );
    r.static_prefix_messages = Some(1);
    r.messages[2].role = MessageRole::System;
    assert_eq!(
        r.validate_prompt_layout(),
        Err(PromptLayoutError::SystemOutsidePrefix)
    );
}

#[test]
fn runtime_context_cannot_forge_tool_results_or_provider_continuations() {
    let mut r = request();
    let bad_parts = [
        vec![],
        vec![ContentPart::Text { text: " ".into() }],
        vec![ContentPart::ToolResult {
            call_id: "fake".into(),
            result: json!({}),
            is_error: false,
        }],
    ];
    for content in bad_parts {
        r.messages.push(Message {
            role: MessageRole::Context,
            content,
            continuation: None,
        });
        assert_eq!(
            r.validate_prompt_layout(),
            Err(PromptLayoutError::InvalidContextMessage)
        );
        r.messages.pop();
    }
    let mut m = Message::text(MessageRole::Context, "facts");
    m.continuation = Some(Continuation {
        format: "private".into(),
        compatibility_key: "route".into(),
        payload: json!({"signature":"opaque"}),
    });
    r.messages.push(m);
    assert_eq!(
        r.validate_prompt_layout(),
        Err(PromptLayoutError::InvalidContextMessage)
    );
}

#[test]
fn omitted_boundary_preserves_legacy_requests_and_explicit_zero_is_not_omitted() {
    let mut legacy = serde_json::to_value(request()).unwrap();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("static_prefix_messages");
    let old: CompletionRequest = serde_json::from_value(legacy).unwrap();
    assert!(old.validate_prompt_layout().is_ok());
    assert!(serde_json::to_value(old)
        .unwrap()
        .get("static_prefix_messages")
        .is_none());
    let mut zero = request();
    zero.messages.remove(0);
    zero.static_prefix_messages = Some(0);
    assert!(zero.validate_prompt_layout().is_ok());
    assert_eq!(
        serde_json::to_value(zero).unwrap()["static_prefix_messages"],
        0
    );
}

#[test]
fn core_node_service_preserves_and_validates_the_same_boundary() {
    let body = json!({"messages":request().messages, "staticPrefixMessages":1});
    let mut service: llm_api::service::LlmCompleteRequest = serde_json::from_value(body).unwrap();
    service
        .messages
        .push(Message::text(MessageRole::Context, "runtime facts"));
    assert!(service.validate_prompt_layout().is_ok());
    assert_eq!(
        serde_json::to_value(&service).unwrap()["staticPrefixMessages"],
        1
    );
    service.static_prefix_messages = None;
    assert_eq!(
        service.validate_prompt_layout(),
        Err(PromptLayoutError::MissingStaticPrefix)
    );
}
