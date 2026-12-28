// Canonical source: foundation/crates/llm-api/src/service/speaker.rs.
// Mirror in Core and Node until the published llm-api includes this contract.
use serde::{Deserialize, Serialize};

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speaker_embeddings: Vec<SpeakerEmbedding>,
}
