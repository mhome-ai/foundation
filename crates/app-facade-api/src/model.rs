//! Space model settings. Execution and billing belong to each selected provider.
//! Credentials and runtime transport configuration never belong to these DTOs.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListSourcesInput {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetSourceInput {
    pub source_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub provider_id: String,
    pub catalog_id: String,
    pub protocols: std::collections::BTreeMap<String, String>,
    pub source_id: String,
    pub display_name: String,
    pub runtime: String,
    pub model_source: String,
    pub auth_kind: String,
    pub use_cases: Vec<String>,
    pub channel: String,
    pub billing: String,
    pub provider_metadata: Option<Value>,
    /// Space-owned local configuration, absent for platform-managed cloud providers.
    pub configuration: Option<SourceConfiguration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<crate::FacadeProblem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceConfiguration {
    pub requires_credential: bool,
    /// Stored credentials exist; this is not a successful login/network check.
    pub has_credential: bool,
    pub ready: bool,
    pub status: String,
    pub status_label: String,
    pub reason: Option<String>,
    pub node_type: Option<String>,
    pub node_bound: Option<bool>,
    pub node_online: Option<bool>,
    pub account_id: Option<String>,
    pub expires_at_ms: Option<i64>,
    pub revision: i64,
    pub profile: Option<CredentialSettings>,
    pub supported_use_cases: Vec<String>,
    pub readiness_by_use_case: HashMap<String, UseCaseReadiness>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialSettings {
    pub region: Option<String>,
    pub credential_profile: Option<String>,
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UseCaseReadiness {
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_count: Option<usize>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub model_id: String,
    pub display_name: String,
    pub model_type: String,
    pub available: bool,
    pub deprecated: bool,
    /// Active, selectable Space purposes, independent of credential presence.
    pub selectable_use_cases: Vec<String>,
    pub supports_tools: bool,
    pub supports_vision: bool,
    /// Missing catalog information stays unknown, never manufactured as zero.
    pub context_window_tokens: Option<u32>,
    pub input_modalities: Vec<String>,
    pub output_modalities: Vec<String>,
    pub chat_config: Option<ModelDefaults>,
    pub generation_controls: llm_api::GenerationControls,
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelDefaults {
    pub temperature_default: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelGroup {
    pub source_id: String,
    pub models: Vec<Model>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_notice: Option<OverrideNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<crate::FacadeProblem>,
    pub use_case: String,
    pub operation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    pub revision: i64,
    pub status: SelectionStatus,
    #[serde(default, skip_serializing_if = "Preferences::is_empty")]
    pub preferences: Preferences,
    pub reason: Option<String>,
    pub channel: Option<String>,
    pub billing: Option<String>,
}

/// Only an authenticated source release can authorize a retirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetirementReason {
    ModelRetired,
    ServiceDiscontinued,
}

/// An instruction for one source. Keys are retired model IDs, including removed rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RetirementOverride {
    pub target_model_id: String,
    pub reason: RetirementReason,
}

/// Last replacement of a user's chosen model. This is output only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OverrideNotice {
    pub from_model_id: String,
    pub from_display_name: String,
    pub to_model_id: String,
    pub to_display_name: String,
    pub reason: RetirementReason,
    pub switched_at_ms: i64,
    pub catalog_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequirements {
    #[serde(default)]
    pub model_type: String,
    #[serde(default)]
    pub required_input_modalities: Vec<String>,
    #[serde(default)]
    pub optional_input_modalities: Vec<String>,
    #[serde(default)]
    pub required_output_modalities: Vec<String>,
    #[serde(default)]
    pub preferred_features: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UseCase {
    #[serde(default)]
    pub use_case: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub owner_type: Option<String>,
    #[serde(default)]
    pub owner_id: Option<String>,
    #[serde(default)]
    pub operation: String,
    #[serde(default = "default_true")]
    pub configurable: bool,
    #[serde(default = "default_true")]
    pub active: bool,
    #[serde(default)]
    pub requirements: ModelRequirements,
    #[serde(default)]
    pub updated_at_ms: Option<i64>,
    #[serde(default)]
    pub last_seen_at_ms: Option<i64>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_problem: Option<crate::FacadeProblem>,
    pub sources: Vec<Source>,
    pub source_models: Vec<ModelGroup>,
    pub selections: Vec<Selection>,
    pub use_cases: Vec<UseCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceList {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_problem: Option<crate::FacadeProblem>,
    pub sources: Vec<Source>,
    pub source_models: Vec<ModelGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDetail {
    pub source: Source,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<Model>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionList {
    pub selections: Vec<Selection>,
    pub use_cases: Vec<UseCase>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SelectionStatus {
    Unconfigured,
    Ready,
    Blocked,
    Unknown,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
}
impl Preferences {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveSelectionInput {
    pub use_case: String,
    pub source_id: String,
    pub model_id: String,
    pub expected_revision: i64,
    #[serde(default)]
    pub preferences: Preferences,
}

pub fn operation(use_case: &str) -> Option<&'static str> {
    match use_case {
        "chat" | "suggestion" => Some("complete"),
        "decision" => Some("decide"),
        "asr" => Some("transcribe"),
        "tts" => Some("synthesize"),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceDefinition {
    pub source_id: String,
    pub provider_id: String,
    pub catalog_id: String,
    pub channel: String,
    pub auth_kind: String,
    pub protocols: std::collections::BTreeMap<String, String>,
}

/// Reviewed adapter identities. Remote catalogs may restrict, never expand, their operations.
pub fn sources() -> &'static [SourceDefinition] {
    static SOURCES: std::sync::OnceLock<Vec<SourceDefinition>> = std::sync::OnceLock::new();
    SOURCES.get_or_init(|| {
        serde_json::from_str(include_str!("../manifest/model-sources.v1.json"))
            .expect("validated source identities")
    })
}
pub fn source(id: &str) -> Option<&'static SourceDefinition> {
    sources().iter().find(|s| s.source_id == id)
}
