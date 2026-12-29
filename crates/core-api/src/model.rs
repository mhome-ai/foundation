//! Source identities are fixed by installed adapters. A publication may enable a subset.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceDefinition {
    pub source_id: String,
    pub provider_id: String,
    pub channel: String,
    pub auth_kind: String,
    pub billing: String,
    pub protocols: BTreeMap<String, String>,
    pub allowed_hosts: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registry {
    sources: Vec<SourceDefinition>,
    use_cases: BTreeMap<String, String>,
}
fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        serde_json::from_str(include_str!("../manifest/model-sources.v1.json"))
            .expect("checked model source registry")
    })
}
pub fn sources() -> &'static [SourceDefinition] {
    &registry().sources
}
pub fn source(id: &str) -> Option<&'static SourceDefinition> {
    sources().iter().find(|s| s.source_id == id)
}
pub fn operation(purpose: &str) -> Option<&'static str> {
    registry().use_cases.get(purpose).map(String::as_str)
}
pub fn use_cases() -> impl Iterator<Item = &'static str> {
    registry().use_cases.keys().map(String::as_str)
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

// Validate both fresh and cached directories at their shared decoding boundary.
fn decode_operations<'de, D>(deserializer: D) -> Result<BTreeMap<String, Profile>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let operations = BTreeMap::<String, Profile>::deserialize(deserializer)?;
    for (name, profile) in &operations {
        match (name.as_str(), profile.context_window_tokens) {
            ("complete" | "decide", None | Some(0)) => {
                return Err(serde::de::Error::custom(
                    "missing or zero model context window",
                ));
            }
            ("transcribe" | "synthesize", Some(_)) => {
                return Err(serde::de::Error::custom("unexpected speech context window"));
            }
            _ => {}
        }
    }
    Ok(operations)
}

// Storage keys never cross the bridge. Metadata is the only adapter-specific extension.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Catalog {
    pub source_id: String,
    pub catalog_revision: i64,
    pub issued_at: i64,
    pub valid_until: i64,
    pub revoked: bool,
    pub revoked_through: i64,
    pub model_revoked_through: BTreeMap<String, i64>,
    pub retirement_overrides: BTreeMap<String, RetirementOverride>,
    pub source: PublishedSource,
    pub models: Vec<CatalogModel>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub protocols: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogModel {
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub status: String,
    #[serde(deserialize_with = "decode_operations")]
    pub operations: BTreeMap<String, Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_config: Option<ChatDefaults>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChatDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_default: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_inputs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calling: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_output: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_kinds: Option<Vec<llm_api::operations::AnswerKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formats: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation_support: Option<llm_api::GenerationSupport>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Confirmation {
    pub source_id: String,
    pub catalog_revision: i64,
    pub not_modified: bool,
    pub valid_until: i64,
}
