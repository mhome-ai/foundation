//! Member-facing aliases of the transport-neutral Person domain contract.
pub use person_api::management::*;
pub const PREFIX: &str = "/app/person/";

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
