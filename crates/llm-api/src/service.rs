use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const COMPLETE_TARGET: &str = "/llm/complete";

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
        assert!(req
            .audio
            .validate("tenant-1", "space-1", artifact_api::ArtifactKind::Audio)
            .is_ok());

        let node = serde_json::json!({
            "audio": {"uri": stored_uri}, "language": "zh", "model": "sensevoice:small-int8",
            "includeSpeakerEmbedding": true
        });
        assert!(serde_json::from_value::<NodeAsrRequest>(node).unwrap().include_speaker_embedding);
        assert!(serde_json::from_value::<AsrRequest>(serde_json::json!({
            "audio": {"uri": stored_uri}, "includeSpeakerEmbedding": true
        })).is_err());
        let probe = SpeakerEmbedding { model: SPEAKER_MODEL.into(), vector: vec![0.123456] };
        assert!(!format!("{probe:?}").contains("0.123456"));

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

/// Internal Hub to local Node only. Never forward vectors through a public ASR response.
pub const SPEAKER_EMBED_TARGET: &str = "/llm/speaker/embed";
pub const SPEAKER_MODEL: &str = "campplus:zh-en-advanced-53cab20b";
pub const SPEAKER_DIM: usize = 192;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpeakerEmbedRequest {
    pub audio: artifact_api::StoredMediaReference,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpeakerEmbedding {
    pub model: String,
    pub vector: Vec<f32>,
}
impl std::fmt::Debug for SpeakerEmbedding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpeakerEmbedding")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeAsrRequest {
    pub audio: artifact_api::StoredMediaReference,
    pub model: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_speaker_embedding: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeAsrResponse {
    pub ok: bool,
    pub model: String,
    pub text: Option<String>,
    pub duration_millis: Option<u64>,
    pub reason: Option<String>,
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_embedding: Option<SpeakerEmbedding>,
}
