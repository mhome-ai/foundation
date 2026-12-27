use serde::{Deserialize, Serialize};

pub const VERSION: &str = crate::node::V1;
pub const NODE_TYPE: &str = "llm";
pub const RUNTIME_TARGET_PREFIX: &str = "/llm/app/";
pub const STATUS: &str = "status";
pub const MODEL_LIST: &str = "model/list";
pub const MODEL_INSTALL: &str = "model/install";
pub const MODEL_INSTALL_STATUS: &str = "model/install/status";
pub const MODEL_INSTALL_CANCEL: &str = "model/install/cancel";
pub const MODEL_IMPORT_START: &str = "model/import/start";
pub const MODEL_IMPORT_STATUS: &str = "model/import/status";
pub const MODEL_IMPORT_FINALIZE: &str = "model/import/finalize";
pub const MODEL_IMPORT_CANCEL: &str = "model/import/cancel";
pub const MODEL_IMPORT_UPLOAD_PATH_PREFIX: &str = "/llm/model/import/upload";
pub const MODEL_IMPORT_OFFSET_HEADER: &str = "x-upload-offset";
pub const MODEL_IMPORT_CHUNK_SHA256_HEADER: &str = "x-chunk-sha256";
pub const MODEL_DELETE: &str = "model/delete";
pub const TTS_SYNTHESIZE_TARGET: &str = "/llm/tts";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmptyRequest {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelInstallRequest {
    pub model_id: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelRequest {
    pub model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelImportStartRequest {
    pub display_name: String,
    pub file_name: String,
    pub artifact_sha256: String,
    pub size_bytes: u64,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelImportOperationRequest {
    pub operation_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ModelImportState {
    Uploading,
    Importing,
    Verifying,
    Available,
    Cancelling,
    Cancelled,
    Error,
}

impl ModelImportState {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Available | Self::Cancelled | Self::Error)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImportError {
    pub code: String,
    pub detail: String,
    pub retryable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImportSnapshot {
    pub operation_id: String,
    pub model_id: String,
    pub display_name: String,
    pub artifact_sha256: String,
    pub size_bytes: u64,
    pub received_bytes: u64,
    pub state: ModelImportState,
    pub status: String,
    pub started_at_epoch_ms: i64,
    pub updated_at_epoch_ms: i64,
    pub cancellable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ModelImportError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImportUploadGrant {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_identity: Option<artifact_api::HostTlsIdentity>,
    pub bearer_token: String,
    pub chunk_size_bytes: u64,
    pub expires_at_epoch_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImportStartResponse {
    pub ok: bool,
    pub started: bool,
    pub operation: ModelImportSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload: Option<ModelImportUploadGrant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImportStatusResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<ModelImportSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImportChunkResponse {
    pub ok: bool,
    pub operation_id: String,
    pub received_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

pub const TTS_VOICE_PREPARE_TARGET: &str = "/llm/tts/voice/prepare";
pub const TTS_VOICE_SAMPLE_READ_TARGET: &str = "/llm/tts/voice/sample/read";
pub const TTS_VOICE_PURGE_TARGET: &str = "/llm/tts/voice/purge";

/// Non-transferable identity within the authenticated Space, selected Node and model.
/// A new recording or consent decision invalidates every older revision.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoiceRef {
    pub person_id: String,
    pub voice_revision: String,
    pub asset_sha256: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoicePrepareRequest {
    pub model: String,
    pub voice_ref: TtsVoiceRef,
    pub request_id: String,
    /// A read grant restricted to this enrollment, never a reusable Person URI.
    pub audio: TtsVoiceAudioGrant,
    pub transcript: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoiceAudioGrant {
    pub uri: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoiceSampleReadRequest {
    pub uri: String,
    pub offset: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoiceSampleReadResponse {
    pub data_base64: String,
    pub offset: u64,
    pub total_bytes: u64,
    pub eof: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoicePurgeRequest {
    pub model: String,
    pub voice_ref: TtsVoiceRef,
}

/// Successful preparation and purge must acknowledge the exact target.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoiceReceipt {
    pub ok: bool,
    pub model: String,
    pub voice_ref: TtsVoiceRef,
    pub reason: Option<String>,
}

/// A Node must reject a missing model or unsupported voice reference.
/// It must never replace a requested personal voice with a stock voice.
/// A successful personal synthesis must return the voice reference actually used
/// and an AUTO_TMP audio artifact. This also applies to previews.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsSynthesizeRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_ref: Option<TtsVoiceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

/// Speech synthesis response returned directly by an LLM Node.
///
/// Audio is committed to the owning Core and returned as an artifact URI. The effective model,
/// voice, format, and MIME type are returned so callers need not infer which
/// optional request preferences a backend applied.
/// A missing personal cache entry returns ok=false, reason=TTS_VOICE_NOT_ENROLLED,
/// and the exact model and voiceRef. A transport error never implies eviction.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TtsSynthesizeResponse {
    pub ok: bool,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<artifact_api::StoredArtifactUri>,
    pub mime_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_ref: Option<TtsVoiceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_requires_an_idempotency_key_and_rejects_execution_overrides() {
        let value = serde_json::json!({"modelId":"qwen3:4b","idempotencyKey":"op-1"});
        let request: ModelInstallRequest = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(request.model_id, "qwen3:4b");
        assert_eq!(serde_json::to_value(request).unwrap(), value);
        assert!(serde_json::from_value::<ModelInstallRequest>(
            serde_json::json!({"modelId":"qwen3:4b"})
        )
        .is_err());
        let mut invalid = value;
        invalid["mode"] = serde_json::json!("direct");
        assert!(serde_json::from_value::<ModelInstallRequest>(invalid).is_err());
    }

    #[test]
    fn import_start_request_is_strict_and_uses_public_names() {
        let value = serde_json::to_value(ModelImportStartRequest {
            display_name: "Local model".to_string(),
            file_name: "model.gguf".to_string(),
            artifact_sha256: "a".repeat(64),
            size_bytes: 1024,
            idempotency_key: "import-1".to_string(),
        })
        .expect("serialize import request");
        assert_eq!(value["artifactSha256"], "a".repeat(64));
        assert!(value.get("sourcePath").is_none());
        assert!(value.get("spaceId").is_none());

        let mut invalid = value;
        invalid["sourcePath"] = serde_json::json!("/private/model.gguf");
        assert!(serde_json::from_value::<ModelImportStartRequest>(invalid).is_err());
    }

    #[test]
    fn import_terminal_states_are_explicit() {
        assert!(ModelImportState::Available.is_terminal());
        assert!(ModelImportState::Cancelled.is_terminal());
        assert!(ModelImportState::Error.is_terminal());
        assert!(!ModelImportState::Uploading.is_terminal());
    }

    #[test]
    fn sample_read_requires_an_explicit_offset_and_no_caller_supplied_identity() {
        let mut payload = serde_json::json!({"uri":"opaque"});
        assert!(serde_json::from_value::<TtsVoiceSampleReadRequest>(payload.clone()).is_err());
        payload["offset"] = 0.into();
        assert!(serde_json::from_value::<TtsVoiceSampleReadRequest>(payload.clone()).is_ok());
        payload["personId"] = "another".into();
        assert!(serde_json::from_value::<TtsVoiceSampleReadRequest>(payload).is_err());
    }

    #[test]
    fn voice_identity_is_versioned_and_required_for_personal_receipts() {
        let mut raw = serde_json::json!({"ok":true,"model":"speech","voiceRef":{
            "personId":"p","voiceRevision":"5","assetSha256":"a".repeat(64)
        }});
        let ack: TtsVoiceReceipt = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(ack.voice_ref.voice_revision, "5");
        raw["voiceRef"]
            .as_object_mut()
            .unwrap()
            .remove("voiceRevision");
        assert!(serde_json::from_value::<TtsVoiceReceipt>(raw).is_err());
        assert!(serde_json::from_value::<TtsSynthesizeRequest>(
            serde_json::json!({"text":"x","mode":"auto"})
        )
        .is_err());
    }

    #[test]
    fn tts_contract_keeps_routing_mode_out_and_instructions_optional() {
        let request = TtsSynthesizeRequest {
            text: "Hello".to_string(),
            model: Some("kokoro:v1.0-en".to_string()),
            instructions: Some("Speak warmly".to_string()),
            voice: None,
            voice_ref: None,
            format: Some("wav".to_string()),
        };
        let value = serde_json::to_value(&request).expect("serialize TTS request");
        assert_eq!(value["instructions"], "Speak warmly");
        assert!(value.get("mode").is_none());

        let minimal: TtsSynthesizeRequest =
            serde_json::from_value(serde_json::json!({"text": "Hello"}))
                .expect("deserialize minimal TTS request");
        assert_eq!(minimal.text, "Hello");
        assert!(minimal.instructions.is_none());

        let stored_uri: artifact_api::StoredArtifactUri =
            artifact_api::StoredArtifactReference::new(
                "tenant",
                "space",
                "b".repeat(64),
                artifact_api::ArtifactMetadata::audio("audio/wav", 32_044, Some(1_000)).unwrap(),
            )
            .unwrap()
            .uri()
            .unwrap()
            .parse()
            .unwrap();
        let response: TtsSynthesizeResponse = serde_json::from_value(serde_json::json!({
            "ok": true,
            "model": "kokoro:v1.0-en",
            "uri": stored_uri.as_str(),
            "mimeType": "audio/wav"
        }))
        .expect("deserialize canonical stored TTS response");
        assert_eq!(response.uri.as_ref(), Some(&stored_uri));

        let proxy_uri = artifact_api::ProxyArtifactReference::new(
            "tenant",
            "space",
            artifact_api::ArtifactProxyPolicy::Direct,
            artifact_api::encode_proxy_token([0x11; 16]),
            artifact_api::encode_proxy_token([0x22; 16]),
            artifact_api::ProxyArtifactMetadata::audio("audio/wav", Some(32_044), Some(1_000))
                .unwrap(),
        )
        .unwrap()
        .uri()
        .unwrap();
        let v3_uri = stored_uri
            .as_str()
            .replace("/artifact/v5/", "/artifact/v3/");
        for rejected in [proxy_uri, v3_uri] {
            assert!(
                serde_json::from_value::<TtsSynthesizeResponse>(serde_json::json!({
                    "ok": true,
                    "model": "kokoro:v1.0-en",
                    "uri": rejected,
                    "mimeType": "audio/wav"
                }))
                .is_err()
            );
        }
    }
}
