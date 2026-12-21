//! Read-only display metadata for App UI consumers.
use crate::integration::CapabilityDescriptor;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DisplayOption {
    pub value: String,
    pub title: String,
}

pub const GET_TARGET: &str = "/app/presentation/integration/get";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetIntegrationPresentationInput {
    pub integration_id: String,
}
impl GetIntegrationPresentationInput {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.integration_id.trim().is_empty() {
            return Err("integrationId is required");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntegrationPresentation {
    pub integration_id: String,
    pub integration_names: BTreeMap<String, String>,
    pub integration_icon_urls: BTreeMap<String, String>,
    pub field_labels: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub option_label_refs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub value_options: BTreeMap<String, Vec<DisplayOption>>,
    pub type_names: BTreeMap<String, String>,
    pub twin_names: BTreeMap<String, String>,
    pub type_kinds: BTreeMap<String, String>,
    pub group_supported: BTreeMap<String, bool>,
    pub capabilities: Vec<CapabilityDescriptor>,
}
