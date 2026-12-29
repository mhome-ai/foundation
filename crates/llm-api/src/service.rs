use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const COMPLETE_TARGET: &str = "/model/complete";
pub const CAPABILITIES_TARGET: &str = "/model/capabilities";
pub const DECIDE_TARGET: &str = "/model/decide";

/// The authenticated Node may request work only on the current chat selection.
/// Keep routing fields out of the wire, including null and legacy values.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeCompleteRequest {
    #[serde(default)]
    pub constraints: crate::ModelConstraints,
    pub messages: Vec<crate::Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_prefix_messages: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<crate::ToolDefinition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_format: Option<Value>,
    #[serde(default)]
    pub options: LlmGenerationOptions,
}

/// Nodes receive model output. The Hub retains metering and routing authority.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeCompleteResponse {
    pub message: crate::Message,
    pub finish_reason: crate::FinishReason,
}

impl From<LlmCompleteResponse> for NodeCompleteResponse {
    fn from(response: LlmCompleteResponse) -> Self {
        Self {
            message: response.message,
            finish_reason: response.finish_reason,
        }
    }
}

impl From<NodeCompleteRequest> for LlmCompleteRequest {
    fn from(node: NodeCompleteRequest) -> Self {
        Self {
            use_case: Some("chat".into()),
            constraints: node.constraints,
            messages: node.messages,
            tools: node.tools,
            static_prefix_messages: node.static_prefix_messages,
            provider: None,
            response_format: node.response_format,
            options: node.options,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LlmGenerationOptions {
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LlmCompleteRequest {
    #[serde(default)]
    pub constraints: crate::ModelConstraints,
    #[serde(default)]
    pub use_case: Option<String>,
    pub messages: Vec<crate::Message>,
    /// Preserved through the Core/Node boundary; never inferred from the last system role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_prefix_messages: Option<usize>,
    #[serde(default)]
    pub tools: Option<Vec<crate::ToolDefinition>>,
    #[serde(default)]
    pub provider: Option<Value>,
    #[serde(default)]
    pub response_format: Option<Value>,
    #[serde(default)]
    pub options: LlmGenerationOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LlmRouteInfo {
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LlmCompleteResponse {
    pub message: crate::Message,
    pub finish_reason: crate::FinishReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<crate::TokenUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<LlmRouteInfo>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_result_excludes_internal_receipts_and_routing() {
        let full = LlmCompleteResponse {
            usage: Some(crate::TokenUsage {
                credits: Some(2),
                ..Default::default()
            }),
            route: Some(LlmRouteInfo {
                provider: "example".into(),
                model: "private".into(),
            }),
            ..Default::default()
        };
        let wire = serde_json::to_value(NodeCompleteResponse::from(full.clone())).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({"message":full.message,"finishReason":"stop"})
        );
        assert!(serde_json::from_value::<NodeCompleteResponse>(
            serde_json::to_value(full).unwrap()
        )
        .is_err());
    }

    #[test]
    fn completion_selects_a_use_case_without_accepting_a_model_tier() {
        let body = serde_json::json!({"messages": [], "useCase": "chat"});
        let request: LlmCompleteRequest = serde_json::from_value(body.clone()).unwrap();
        let wire = serde_json::to_value(request).unwrap();
        assert_eq!(wire["useCase"], "chat");
        assert!(wire.get("mode").is_none());
        for removed in ["mode", "modelMode", "agentModelMode"] {
            let mut old = body.clone();
            old[removed] = "auto".into();
            assert!(serde_json::from_value::<LlmCompleteRequest>(old).is_err());
        }
    }

    #[test]
    fn node_chat_never_accepts_a_route_or_another_use_case() {
        let body = serde_json::json!({"messages": [], "options": {"maxTokens": 15}});
        let request: NodeCompleteRequest = serde_json::from_value(body.clone()).unwrap();
        let wire = serde_json::to_value(&request).unwrap();
        let internal: LlmCompleteRequest = request.into();
        assert_eq!(internal.use_case.as_deref(), Some("chat"));
        assert_eq!(internal.options.max_tokens, Some(15));
        for field in [
            "mode", "useCase", "model", "modelId", "provider", "sourceId",
        ] {
            assert!(wire.get(field).is_none());
            for value in [Value::Null, Value::from("suggestion")] {
                let mut invalid = body.clone();
                invalid[field] = value;
                assert!(serde_json::from_value::<NodeCompleteRequest>(invalid).is_err());
            }
        }
    }

    #[test]
    fn request_rejects_removed_top_level_generation_options() {
        assert!(
            serde_json::from_value::<LlmCompleteRequest>(serde_json::json!({
                "messages": [],
                "options": {},
                "temperature": 0.2
            }))
            .is_err()
        );
    }

    #[test]
    fn asr_request_rejects_proxy_and_legacy_audio_references() {
        use artifact_api::{
            encode_proxy_token, ArtifactMetadata, ArtifactProxyPolicy, ProxyArtifactMetadata,
            ProxyArtifactReference, StoredArtifactReference,
        };
        let stored_uri = StoredArtifactReference::new(
            "tenant-1",
            "space-1",
            "a".repeat(64),
            ArtifactMetadata::audio("audio/wav", 100, Some(1_000)).unwrap(),
        )
        .unwrap()
        .uri()
        .unwrap();
        let req: AsrRequest = serde_json::from_value(serde_json::json!({
            "audio": { "uri": stored_uri }
        }))
        .unwrap();
        assert!(!req.local_only);
        for key in ["mode", "provider", "model"] {
            assert!(serde_json::from_value::<AsrRequest>(serde_json::json!({
                "audio": {"uri":stored_uri}, (key): "x"
            }))
            .is_err());
        }
        assert!(req
            .audio
            .validate("tenant-1", "space-1", artifact_api::ArtifactKind::Audio)
            .is_ok());

        let proxy_uri = ProxyArtifactReference::new(
            "tenant-1",
            "space-1",
            ArtifactProxyPolicy::Direct,
            encode_proxy_token([0x11; 16]),
            encode_proxy_token([0x22; 16]),
            ProxyArtifactMetadata::audio("audio/flac", Some(1024), Some(1_000)).unwrap(),
        )
        .unwrap()
        .uri()
        .unwrap();
        assert!(serde_json::from_value::<AsrRequest>(serde_json::json!({
            "audio": { "uri": proxy_uri }
        }))
        .is_err());
        assert!(serde_json::from_value::<AsrRequest>(serde_json::json!({
            "audio": { "uri": stored_uri.replace("/artifact/v5/", "/artifact/v3/") }
        }))
        .is_err());
    }

    #[test]
    fn response_includes_normalized_usage() {
        let response = LlmCompleteResponse {
            usage: Some(crate::TokenUsage {
                input_tokens: 2,
                output_tokens: 3,
                ..crate::TokenUsage::default()
            }),
            ..LlmCompleteResponse::default()
        };
        assert_eq!(response.usage.unwrap().total_tokens(), 5);
    }
}

/// Finite audio is uploaded to the artifact service before transcription.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AsrRequest {
    /// Require temporary audio and the configured local node. Never choose another route.
    #[serde(default)]
    pub local_only: bool,
    pub audio: artifact_api::StoredMediaReference,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

impl LlmCompleteRequest {
    /// Validate the same canonical boundary used by direct Agent model requests.
    pub fn validate_prompt_layout(&self) -> Result<(), crate::PromptLayoutError> {
        crate::prompt::validate_prompt_layout(&self.messages, self.static_prefix_messages)
    }
}
