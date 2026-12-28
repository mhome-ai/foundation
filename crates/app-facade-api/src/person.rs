//! Member-facing aliases of the transport-neutral Person domain contract.
pub use person_api::management::*;
pub const PREFIX: &str = "/app/person/";

pub const LIST: &str = "/app/person/list";
pub const BATCH_GET: &str = "/app/person/batch-get";
pub const ME: &str = "/app/person/me";
pub const CREATE: &str = "/app/person/create";
pub const RENAME: &str = "/app/person/rename";
pub const UPDATE: &str = "/app/person/update";
pub const DELETE: &str = "/app/person/delete";

pub const VOICE_GET: &str = "/app/person/voice/get";
pub const VOICE_SAVE: &str = "/app/person/voice/save";
pub const VOICE_CONSENT: &str = "/app/person/voice/consent";
pub const VOICE_DELETE: &str = "/app/person/voice/delete";

pub const VOICE_TRANSCRIBE: &str = "/app/person/voice/transcribe";
pub const VOICE_GATE_GET: &str = "/app/person/voice/gate/get";
pub const VOICE_GATE_SET: &str = "/app/person/voice/gate/set";

pub const VOICE_TARGETS: &[&str] = &[
    VOICE_GET,
    VOICE_SAVE,
    VOICE_CONSENT,
    VOICE_DELETE,
    VOICE_TRANSCRIBE,
    VOICE_GATE_GET,
    VOICE_GATE_SET,
];

/// Voice asset endpoints require an authenticated personal `ClientPrincipal::User`
/// (rejecting Space-bound client tokens, Agent/MCP delegation, and service ingress).
pub fn requires_personal_user(target: &str) -> bool {
    VOICE_TARGETS.contains(&target)
}

pub fn is_voice_target(target: &str) -> bool {
    VOICE_TARGETS.contains(&target)
}

/// Exact formal profile selection. The Facade checks IDs and normalizes duplicates.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileBatchGetInput {
    pub ids: Vec<String>,
}

/// Enumerated groups keep their position, including unavailable cards.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClusterPage {
    pub epoch: String,
    pub items: Vec<crate::resource_read::ResourceReadItem<FaceCluster>>,
    pub next_cursor: Option<String>,
}
