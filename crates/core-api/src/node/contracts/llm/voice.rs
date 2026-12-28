// Canonical source: foundation/crates/core-api/src/node/contracts/llm/voice.rs.
// Consumers mirror this module until the published core-api includes it.
use serde::{Deserialize, Serialize};

/// Separate target so older Nodes reject temporary synthesis before writing standard audio.
pub const TTS_TEMPORARY_TARGET: &str = "/llm/tts/temporary";
pub const TTS_VOICE_PREPARE_TARGET: &str = "/llm/tts/voice/prepare";
pub const TTS_VOICE_PURGE_TARGET: &str = "/llm/tts/voice/purge";

pub const VOICE_CACHE_MISS: &str = "VOICE_CACHE_MISS";
pub const TTS_DEFAULT_VOICE_NOT_CONFIGURED: &str = "TTS_DEFAULT_VOICE_NOT_CONFIGURED";

const MAX_VOICE_ID_BYTES: usize = 128;
pub const MAX_ENROLLMENT_TRANSCRIPT_BYTES: usize = 2048;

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

#[cfg(test)]
mod golden {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn voice_wire_contract() {
        let fixture: Value = serde_json::from_str(include_str!("voice.json")).unwrap();
        macro_rules! check {
            ($key:literal, $ty:ty) => {{
                let value: $ty = serde_json::from_value(fixture[$key].clone()).unwrap();
                assert_eq!(serde_json::to_value(&value).unwrap(), fixture[$key]);
                value
            }};
        }
        assert_eq!(fixture["temporaryTarget"], TTS_TEMPORARY_TARGET);
        assert_eq!(fixture["prepareTarget"], TTS_VOICE_PREPARE_TARGET);
        assert_eq!(fixture["purgeTarget"], TTS_VOICE_PURGE_TARGET);
        assert_eq!(fixture["cacheMiss"], VOICE_CACHE_MISS);
        assert_eq!(fixture["missingDefault"], TTS_DEFAULT_VOICE_NOT_CONFIGURED);
        let mut prepare = check!("prepare", TtsVoicePrepareRequest);
        prepare.validate().unwrap();
        check!("prepared", TtsVoicePrepareResponse);
        check!("purge", TtsVoicePurgeRequest).validate().unwrap();
        check!("purged", TtsVoicePurgeResponse);
        check!("retry", TtsSynthesizeRequest)
            .validate_clone_source()
            .unwrap();
        check!("ordinary", TtsSynthesizeRequest)
            .validate_clone_source()
            .unwrap();
        for text in [
            "a".repeat(2048),
            "汉".repeat(682) + "ab",
            "😺".repeat(512),
            "汉😺a".repeat(256),
        ] {
            prepare.source.transcript = text;
            prepare.validate().unwrap();
            prepare.source.transcript.push('x');
            assert_eq!(
                prepare.validate(),
                Err("enrollment transcript exceeds 2048 UTF-8 bytes")
            );
        }
        let mut forged = fixture["prepare"].clone();
        forged["source"]["personId"] = json!("private");
        assert!(serde_json::from_value::<TtsVoicePrepareRequest>(forged).is_err());
    }
}
