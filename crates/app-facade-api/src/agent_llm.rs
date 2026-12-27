//! Public LLM settings. Execution and billing belong to each selected provider.
//! Credentials and runtime transport configuration never belong to these DTOs.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListProvidersInput {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetProviderInput {
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub provider: String,
    pub display_name: String,
    pub runtime: String,
    pub model_source: String,
    pub auth_kind: String,
    pub use_cases: Vec<String>,
    pub channel: String,
    pub billing: String,
    pub provider_metadata: Option<Value>,
    /// Space-owned local configuration, absent for platform-managed cloud providers.
    pub configuration: Option<ProviderConfiguration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<crate::FacadeProblem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderConfiguration {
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
    pub metadata: Option<CredentialSettings>,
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
    pub id: String,
    pub display_name: String,
    pub model_type: String,
    pub available: bool,
    pub deprecated: bool,
    pub successor: Option<String>,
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
    pub provider: String,
    pub models: Vec<Model>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mapping {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<crate::FacadeProblem>,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub thinking: Option<bool>,
    #[serde(default)]
    pub fast_mode: Option<bool>,
    pub use_case: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    #[serde(default)]
    pub source: String,
    pub revision: i64,
    pub ready: bool,
    pub reason: Option<String>,
    pub channel: Option<String>,
    pub billing: Option<String>,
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
    pub execution_use_case: Option<String>,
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
    pub providers: Vec<Provider>,
    pub provider_models: Vec<ModelGroup>,
    pub effective_mappings: Vec<Mapping>,
    pub llm_use_cases: Vec<UseCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderList {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_problem: Option<crate::FacadeProblem>,
    pub providers: Vec<Provider>,
    pub provider_models: Vec<ModelGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDetail {
    pub provider: Provider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<Model>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingList {
    pub effective_mappings: Vec<Mapping>,
    pub llm_use_cases: Vec<UseCase>,
}
