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
pub const TTS_VOICE_CONFIRM_TARGET: &str = "/llm/tts/voice/confirm";
pub const TTS_VOICE_STATUS_TARGET: &str = "/llm/tts/voice/status";
pub const TTS_VOICE_PURGE_TARGET: &str = "/llm/tts/voice/purge";

/// Engine calls evolve independently of the Node management envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineVersion {
    #[default]
    V2,
}

pub type TtsVersion = EngineVersion;

/// Required on both sides of model listing, chat and transcription.
/// Speech uses the same strict version on its receipt-bearing request and response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineEnvelope<T> {
    pub version: EngineVersion,
    pub payload: T,
}

impl<T> EngineEnvelope<T> {
    pub fn new(payload: T) -> Self {
        Self {
            version: EngineVersion::V2,
            payload,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TtsRetention {
    Temporary,
    #[default]
    Standard,
}

impl TtsRetention {
    #[must_use]
    pub fn policy(self) -> artifact_api::ArtifactPolicy {
        match self {
            Self::Temporary => artifact_api::ArtifactPolicy::AUTO_TMP,
            Self::Standard => artifact_api::ArtifactPolicy::AUTO_STD,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TtsVoiceState {
    Prepared,
    Ready,
    Absent,
    Unsupported,
}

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
    pub version: TtsVersion,
    pub enrollment_id: String,
    pub selection_revision: i64,
    pub binding_revision: String,
    pub cache_revision: String,
    pub expires_at_ms: i64,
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
pub struct TtsVoiceControlRequest {
    pub version: TtsVersion,
    pub enrollment_id: String,
    pub selection_revision: i64,
    pub binding_revision: String,
    pub cache_revision: String,
    pub model: String,
    pub voice_ref: TtsVoiceRef,
}

pub type TtsVoiceConfirmRequest = TtsVoiceControlRequest;
pub type TtsVoiceStatusRequest = TtsVoiceControlRequest;
pub type TtsVoicePurgeRequest = TtsVoiceControlRequest;

/// Preparation, confirmation, status and purge must acknowledge the exact target.
/// Only a confirmed Ready receipt may authorize a personal synthesis.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoiceReceipt {
    pub version: TtsVersion,
    pub enrollment_id: String,
    pub selection_revision: i64,
    pub binding_revision: String,
    pub cache_revision: String,
    pub state: TtsVoiceState,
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
    pub version: TtsVersion,
    pub retention: TtsRetention,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrollment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_revision: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_revision: Option<String>,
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

impl TtsSynthesizeRequest {
    #[must_use]
    pub fn valid_target(&self) -> bool {
        fn present(value: Option<&str>) -> bool {
            value.is_some_and(|v| !v.is_empty() && v.trim() == v)
        }
        if !present(self.model.as_deref()) {
            return false;
        }
        if let Some(reference) = &self.voice_ref {
            self.retention == TtsRetention::Temporary
                && self.voice.is_none()
                && present(Some(&reference.person_id))
                && present(Some(&reference.voice_revision))
                && reference.asset_sha256.len() == 64
                && reference
                    .asset_sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit())
                && present(self.enrollment_id.as_deref())
                && self
                    .selection_revision
                    .is_some_and(|v| (1..=9_007_199_254_740_991).contains(&v))
                && present(self.binding_revision.as_deref())
                && present(self.cache_revision.as_deref())
        } else {
            self.enrollment_id.is_none()
                && self.selection_revision.is_none()
                && self.binding_revision.is_none()
                && self.cache_revision.is_none()
        }
    }
}

/// Speech synthesis response returned directly by an LLM Node.
///
/// Audio is committed to the owning Core and returned as an artifact URI. The effective model,
/// voice, format, and MIME type are returned so callers need not infer which
/// optional request preferences a backend applied.
/// A missing personal cache entry returns ok=false, reason=TTS_VOICE_NOT_ENROLLED,
/// and the exact model and voiceRef. A transport error never implies eviction.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsSynthesizeResponse {
    pub version: TtsVersion,
    pub retention: TtsRetention,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrollment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_revision: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_revision: Option<String>,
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
    fn model_inference_cannot_silently_use_an_earlier_engine_contract() {
        type ListRequest = EngineEnvelope<EmptyRequest>;
        let request = serde_json::to_value(ListRequest::new(EmptyRequest {})).unwrap();
        assert_eq!(request, serde_json::json!({"version":"v2","payload":{}}));
        assert!(serde_json::from_value::<ListRequest>(request).is_ok());
        for bad in [
            serde_json::json!({}),
            serde_json::json!({"version":"v1","payload":{}}),
            serde_json::json!({"version":"v2","payload":{"provider":"legacy"}}),
            serde_json::json!({"version":"v2","payload":{},"modelId":"x"}),
        ] {
            assert!(serde_json::from_value::<ListRequest>(bad).is_err());
        }
    }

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
        let mut raw = serde_json::json!({"version":"v2", "enrollmentId":"e", "selectionRevision":2,
            "bindingRevision":"b", "cacheRevision":"c", "state":"ready",
            "ok":true,"model":"speech","voiceRef":{
            "personId":"p","voiceRevision":"5","assetSha256":"a".repeat(64)
        }});
        let ack: TtsVoiceReceipt = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(ack.voice_ref.voice_revision, "5");
        for field in [
            "version",
            "enrollmentId",
            "selectionRevision",
            "cacheRevision",
            "bindingRevision",
            "state",
        ] {
            let mut missing = raw.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<TtsVoiceReceipt>(missing).is_err());
        }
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
            version: TtsVersion::V2,
            retention: TtsRetention::Temporary,
            enrollment_id: None,
            selection_revision: None,
            binding_revision: None,
            cache_revision: None,
            model: Some("kokoro:v1.0-en".to_string()),
            instructions: Some("Speak warmly".to_string()),
            voice: None,
            voice_ref: None,
            format: Some("wav".to_string()),
        };
        let value = serde_json::to_value(&request).expect("serialize TTS request");
        assert_eq!(value["instructions"], "Speak warmly");
        assert!(value.get("mode").is_none());

        assert_eq!(value["version"], "v2");
        assert_eq!(value["retention"], "temporary");
        assert!(request.valid_target());
        for field in ["version", "retention"] {
            let mut missing = value.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<TtsSynthesizeRequest>(missing).is_err());
        }
        for (field, invalid) in [("version", "v1"), ("retention", "manual")] {
            let mut bad = value.clone();
            bad[field] = invalid.into();
            assert!(serde_json::from_value::<TtsSynthesizeRequest>(bad).is_err());
        }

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
            "ok": true, "version":"v2", "retention":"standard",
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
                    "ok": true, "version":"v2", "retention":"standard",
                    "model": "kokoro:v1.0-en",
                    "uri": rejected,
                    "mimeType": "audio/wav"
                }))
                .is_err()
            );
        }
    }
}
