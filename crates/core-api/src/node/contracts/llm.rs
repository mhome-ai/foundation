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
pub const TTS_VOICE_PREPARE_TARGET: &str = "/llm/tts/voice/prepare";
pub const TTS_VOICE_PURGE_TARGET: &str = "/llm/tts/voice/purge";

const MAX_VOICE_ID_BYTES: usize = 128;
const MAX_ENROLLMENT_TRANSCRIPT_BYTES: usize = 2048;

/// Validate a logical voice identifier before crossing a Node cache boundary.
///
/// Voice IDs must be single path-safe ASCII tokens (`1..=128` bytes of
/// `[A-Za-z0-9._-]`, not starting with `.` or `-`) so cache paths can never
/// traverse directories.
pub fn validate_voice_id(voice_id: &str) -> Result<&str, &'static str> {
    let bytes = voice_id.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_VOICE_ID_BYTES {
        return Err("voiceId must be 1..=128 ASCII bytes");
    }
    if matches!(bytes[0], b'.' | b'-') {
        return Err("voiceId must not start with '.' or '-'");
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'.' | b'_' | b'-'))
    {
        return Err("voiceId may only contain ASCII letters, digits, '.', '_', or '-'");
    }
    Ok(voice_id)
}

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

/// Core-owned reference audio source supplied transiently to prepare or lazily
/// regenerate a stateless LLM Node's `.safetensors` voice feature cache.
///
/// MeowCore remains the sole owner of Person/voice identity, consent, Space
/// scope, model voice mappings, and the local-only raw reference recording Artifact;
/// the LLM Node extracts regenerable acoustic tensors and never persists raw reference audio.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoiceEnrollmentSource {
    pub audio_uri: String,
    pub transcript: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_sha256: Option<String>,
}

impl TtsVoiceEnrollmentSource {
    pub fn validate(&self) -> Result<(), &'static str> {
        let reference = artifact_api::StoredArtifactReference::parse(&self.audio_uri)
            .map_err(|_| "enrollment audioUri must be a canonical stored artifact URI")?;
        if reference.metadata().kind() != artifact_api::ArtifactKind::Audio {
            return Err("enrollment audioUri must refer to audio");
        }
        let transcript = self.transcript.trim();
        if transcript.is_empty() {
            return Err("enrollment transcript must not be empty");
        }
        if self.transcript.len() > MAX_ENROLLMENT_TRANSCRIPT_BYTES {
            return Err("enrollment transcript exceeds 2048 UTF-8 bytes");
        }
        if let Some(digest) = self.source_sha256.as_deref() {
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("enrollment sourceSha256 must be 64 hexadecimal characters");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoicePrepareRequest {
    pub voice_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub source: TtsVoiceEnrollmentSource,
}

impl TtsVoicePrepareRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        validate_voice_id(&self.voice_id)?;
        if let Some(model) = self.model.as_deref() {
            if model.trim().is_empty() {
                return Err("model must not be blank when provided");
            }
        }
        self.source.validate()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoicePrepareResponse {
    pub ok: bool,
    pub voice_id: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trimmed_duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoicePurgeRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retain_voice_ids: Option<Vec<String>>,
}

impl TtsVoicePurgeRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.voice_id.is_none() && self.retain_voice_ids.is_none() {
            return Err("voice purge requires voiceId or retainVoiceIds");
        }
        if let Some(voice_id) = self.voice_id.as_deref() {
            validate_voice_id(voice_id)?;
        }
        if let Some(retain) = self.retain_voice_ids.as_ref() {
            for voice_id in retain {
                validate_voice_id(voice_id)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TtsVoicePurgeResponse {
    pub ok: bool,
    #[serde(default)]
    pub purged_voice_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Provider-neutral speech synthesis request sent directly to an LLM Node.
///
/// `instructions`, `voice`, `format`, and `clone_source` are optional
/// preferences. A backend may ignore a preference it cannot implement; `text`
/// is the only semantic input every TTS backend must support. `mode`
/// deliberately does not cross this boundary because it is a MeowCore routing
/// concern.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TtsSynthesizeRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clone_source: Option<TtsVoiceEnrollmentSource>,
}

impl TtsSynthesizeRequest {
    pub fn validate_clone_source(&self) -> Result<(), &'static str> {
        if let Some(source) = self.clone_source.as_ref() {
            let voice = self
                .voice
                .as_deref()
                .ok_or("cloneSource requires an explicit voice identifier")?;
            validate_voice_id(voice)?;
            source.validate()?;
        }
        Ok(())
    }
}

/// Speech synthesis response returned directly by an LLM Node.
///
/// Audio is committed to the owning Core and returned as an artifact URI. The effective model,
/// voice, format, and MIME type are returned so callers need not infer which
/// optional request preferences a backend applied.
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
    fn tts_contract_keeps_routing_mode_out_and_instructions_optional() {
        let request = TtsSynthesizeRequest {
            text: "Hello".to_string(),
            model: Some("kokoro:v1.0-en".to_string()),
            instructions: Some("Speak warmly".to_string()),
            voice: None,
            format: Some("wav".to_string()),
            clone_source: None,
        };
        let value = serde_json::to_value(&request).expect("serialize TTS request");
        assert_eq!(value["instructions"], "Speak warmly");
        assert!(value.get("mode").is_none());
        assert!(value.get("cloneSource").is_none());

        let minimal: TtsSynthesizeRequest =
            serde_json::from_value(serde_json::json!({"text": "Hello"}))
                .expect("deserialize minimal TTS request");
        assert_eq!(minimal.text, "Hello");
        assert!(minimal.instructions.is_none());
        assert!(minimal.clone_source.is_none());
        assert!(minimal.validate_clone_source().is_ok());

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

    #[test]
    fn voice_cache_contracts_enforce_path_safe_ids_and_artifact_sources() {
        for valid in ["voice_01", "family.mom-v2", &"a".repeat(128)] {
            assert_eq!(validate_voice_id(valid), Ok(valid));
        }
        for invalid in [
            "",
            ".hidden",
            "-flag",
            "../escape",
            "dir/voice",
            "dir\\voice",
            "voice with space",
            &"a".repeat(129),
        ] {
            assert!(validate_voice_id(invalid).is_err(), "accepted {invalid:?}");
        }

        let source = TtsVoiceEnrollmentSource {
            audio_uri: artifact_api::StoredArtifactReference::new(
                "tenant",
                "space",
                "a1".repeat(32),
                artifact_api::ArtifactMetadata::audio("audio/wav", 32044, Some(1000)).unwrap(),
            )
            .unwrap()
            .uri()
            .unwrap(),
            transcript: "当前客厅温度二十三点五摄氏度。".to_string(),
            source_sha256: Some("a1".repeat(32)),
        };
        let prepare = TtsVoicePrepareRequest {
            voice_id: "family.mom".to_string(),
            model: Some("qwen3-tts:0.6b-base-8bit".to_string()),
            source: source.clone(),
        };
        prepare.validate().expect("valid prepare request");
        let wire = serde_json::to_value(&prepare).unwrap();
        assert_eq!(wire["voiceId"], "family.mom");
        assert_eq!(
            serde_json::from_value::<TtsVoicePrepareRequest>(wire.clone()).unwrap(),
            prepare
        );
        let mut forged = wire;
        forged["spaceId"] = serde_json::json!("other-space");
        assert!(serde_json::from_value::<TtsVoicePrepareRequest>(forged).is_err());

        for bad_uri in [
            "",
            "/tmp/ref.wav",
            "https://example.com/ref.wav",
            "meow-artifact://bad uri",
        ] {
            let mut bad = source.clone();
            bad.audio_uri = bad_uri.to_string();
            assert!(bad.validate().is_err(), "accepted uri {bad_uri:?}");
        }

        let mut synth = TtsSynthesizeRequest {
            text: "好的，已关闭。".to_string(),
            model: Some("qwen3-tts:0.6b-base-8bit".to_string()),
            voice: None,
            clone_source: Some(source),
            ..Default::default()
        };
        assert!(synth.validate_clone_source().is_err());
        synth.voice = Some("family.mom".to_string());
        synth
            .validate_clone_source()
            .expect("valid lazy clone source");

        assert!(TtsVoicePurgeRequest::default().validate().is_err());
        TtsVoicePurgeRequest {
            voice_id: Some("family.mom".to_string()),
            retain_voice_ids: None,
        }
        .validate()
        .expect("single voice purge");
        TtsVoicePurgeRequest {
            voice_id: None,
            retain_voice_ids: Some(vec!["family.mom".to_string(), "family.dad".to_string()]),
        }
        .validate()
        .expect("reconcile retain set");
    }

    #[test]
    fn voice_wire_fixtures_match_strict_prepare_purge_and_clone_source_schemas() {
        // Enrollment source must use flat `audioUri`, not nested `audio.uri`.
        let nested_audio = serde_json::json!({
            "audio": { "uri": artifact_api::StoredArtifactReference::new("tenant", "space", "a1".repeat(32), artifact_api::ArtifactMetadata::audio("audio/wav", 32044, Some(1000)).unwrap()).unwrap().uri().unwrap() },
            "transcript": "你好"
        });
        assert!(serde_json::from_value::<TtsVoiceEnrollmentSource>(nested_audio).is_err());

        let flat_source = serde_json::json!({
            "audioUri": artifact_api::StoredArtifactReference::new("tenant", "space", "a1".repeat(32), artifact_api::ArtifactMetadata::audio("audio/wav", 32044, Some(1000)).unwrap()).unwrap().uri().unwrap(),
            "transcript": "你好",
            "sourceSha256": "a1".repeat(32)
        });
        let parsed_source: TtsVoiceEnrollmentSource =
            serde_json::from_value(flat_source.clone()).expect("flat audioUri source");
        assert_eq!(serde_json::to_value(&parsed_source).unwrap(), flat_source);

        // Prepare response wire fixture: strict field names prevent Core/Node drift.
        let prepare_resp_wire = serde_json::json!({
            "ok": true,
            "voiceId": "family.mom",
            "model": "qwen3-tts:0.6b-base-8bit",
            "cacheKey": "sha256:abc",
            "cacheBytes": 4096,
            "trimmedDurationMs": 7200
        });
        let prepare_resp: TtsVoicePrepareResponse =
            serde_json::from_value(prepare_resp_wire.clone()).expect("prepare response fixture");
        assert_eq!(
            serde_json::to_value(&prepare_resp).unwrap(),
            prepare_resp_wire
        );
        let drifted_prepare = serde_json::json!({
            "ok": true,
            "voiceId": "family.mom",
            "model": "qwen3-tts:0.6b-base-8bit",
            "sanitizedDurationMs": 7200,
            "cacheHit": true
        });
        assert!(serde_json::from_value::<TtsVoicePrepareResponse>(drifted_prepare).is_err());

        // Purge response wire fixture: strict `purgedVoiceIds` list.
        let purge_resp_wire = serde_json::json!({
            "ok": true,
            "purgedVoiceIds": ["family.mom"]
        });
        let purge_resp: TtsVoicePurgeResponse =
            serde_json::from_value(purge_resp_wire.clone()).expect("purge response fixture");
        assert_eq!(serde_json::to_value(&purge_resp).unwrap(), purge_resp_wire);
        let drifted_purge = serde_json::json!({
            "ok": true,
            "purgedVoices": 1,
            "purgedFiles": 2
        });
        assert!(serde_json::from_value::<TtsVoicePurgeResponse>(drifted_purge).is_err());
    }
}
