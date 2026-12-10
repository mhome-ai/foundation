//! Public Space Thread network facade (`/app/thread/*`).
//!
//! All Thread management and diagnostics are Hub-authoritative (`ExecutionSelector::Hub`).
//! Status and diagnostics never carry raw Thread credentials (`operationalDatasetHex`,
//! Network Key, or PSKc). Credential-bearing and mutating operations (`/app/thread/init`,
//! `/app/thread/import`, `/app/thread/reconcile`, `/app/thread/export`) require
//! `OperationPolicy::SpaceManage`, a personal user principal, and are hard-blocked for
//! Agent/MCP delegated calls and service ingress.
pub use core_api::node::thread::{
    parse_active_dataset_hex, validate_network_name, ThreadActiveTimestamp, ThreadConvergenceState,
    ThreadDatasetSummary, ThreadDiagnosticsResponse, ThreadNeighborDiagnostic, ThreadNetworkSource,
    ThreadProblem, ThreadRouterRole, ThreadRouterSnapshot, ThreadStatusResponse, MAX_24GHZ_CHANNEL,
    MIN_24GHZ_CHANNEL,
};
use serde::{Deserialize, Serialize};
use std::fmt;

pub const STATUS: &str = "/app/thread/status";
pub const DIAGNOSTICS: &str = "/app/thread/diagnostics";
pub const INIT: &str = "/app/thread/init";
pub const IMPORT: &str = "/app/thread/import";
pub const RECONCILE: &str = "/app/thread/reconcile";
pub const EXPORT: &str = "/app/thread/export";

pub const REQUEST_TARGETS: &[&str] = &[STATUS, DIAGNOSTICS, INIT, IMPORT, RECONCILE, EXPORT];

/// High-privilege Thread targets that MUST NEVER be invoked by Agent/MCP delegated callers.
pub const DELEGATED_RESTRICTED_TARGETS: &[&str] = &[INIT, IMPORT, RECONCILE, EXPORT];

/// High-privilege Thread targets that require an authenticated personal `ClientPrincipal::User`
/// (rejecting Space-bound client tokens and service ingress).
pub const PERSONAL_USER_ONLY_TARGETS: &[&str] = &[INIT, IMPORT, RECONCILE, EXPORT];

pub fn is_delegated_restricted(target: &str) -> bool {
    DELEGATED_RESTRICTED_TARGETS.contains(&target)
}

pub fn requires_personal_user(target: &str) -> bool {
    PERSONAL_USER_ONLY_TARGETS.contains(&target)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadStatusInput {}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDiagnosticsInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_node_id: Option<String>,
}

impl ThreadDiagnosticsInput {
    pub fn validate(&self) -> Result<(), &'static str> {
        validate_optional_router_node_id(self.router_node_id.as_deref())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadInitInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u8>,
}

impl ThreadInitInput {
    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(name) = &self.network_name {
            validate_network_name(name)?;
        }
        if let Some(channel) = self.channel {
            if !(MIN_24GHZ_CHANNEL..=MAX_24GHZ_CHANNEL).contains(&channel) {
                return Err("Thread channel must be in 11..=26");
            }
        }
        Ok(())
    }
}

/// Input for `/app/thread/import`. Redacts `operational_dataset_hex` in `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadImportInput {
    pub operational_dataset_hex: String,
    #[serde(default)]
    pub replace_existing: bool,
    #[serde(default)]
    pub apply_to_mismatched_routers: bool,
}

impl fmt::Debug for ThreadImportInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadImportInput")
            .field("operational_dataset_hex", &"[REDACTED]")
            .field("replace_existing", &self.replace_existing)
            .field(
                "apply_to_mismatched_routers",
                &self.apply_to_mismatched_routers,
            )
            .finish()
    }
}

impl ThreadImportInput {
    pub fn validate(&self) -> Result<(), &'static str> {
        parse_active_dataset_hex(&self.operational_dataset_hex)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadReconcileAction {
    /// Push the Space's authoritative Active Operational Dataset to the target router(s)
    /// using `ForceReplace`, resolving `mismatch` or `error` convergence states.
    ApplySpaceDataset,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadReconcileInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_node_id: Option<String>,
    pub action: ThreadReconcileAction,
}

impl ThreadReconcileInput {
    pub fn validate(&self) -> Result<(), &'static str> {
        validate_optional_router_node_id(self.router_node_id.as_deref())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadExportInput {}

/// Result of `/app/thread/export`. Redacts `operational_dataset_hex` in `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadExportResult {
    pub operational_dataset_hex: String,
    pub summary: ThreadDatasetSummary,
    pub source: ThreadNetworkSource,
    pub ownership_epoch: u64,
    pub revision: u64,
}

impl fmt::Debug for ThreadExportResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadExportResult")
            .field("operational_dataset_hex", &"[REDACTED]")
            .field("summary", &self.summary)
            .field("source", &self.source)
            .field("ownership_epoch", &self.ownership_epoch)
            .field("revision", &self.revision)
            .finish()
    }
}

impl ThreadExportResult {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.ownership_epoch == 0 {
            return Err("ownershipEpoch must be >= 1");
        }
        if self.revision == 0 {
            return Err("revision must be >= 1");
        }
        let parsed = parse_active_dataset_hex(&self.operational_dataset_hex)?;
        if parsed.canonical_hex() != self.operational_dataset_hex {
            return Err("operationalDatasetHex must be canonically encoded lowercase hex");
        }
        if parsed.summary != self.summary {
            return Err("ThreadExportResult summary disagrees with operationalDatasetHex");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadRouterDiagnosticEntry {
    pub node_id: String,
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<ThreadDiagnosticsResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadSpaceDiagnosticsResult {
    #[serde(default)]
    pub routers: Vec<ThreadRouterDiagnosticEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadMutationResult {
    pub status: ThreadStatusResponse,
    #[serde(default)]
    pub converged_router_ids: Vec<String>,
    #[serde(default)]
    pub failed_router_ids: Vec<String>,
}

impl ThreadMutationResult {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.status.validate()
    }
}

fn validate_optional_router_node_id(router_node_id: Option<&str>) -> Result<(), &'static str> {
    if let Some(id) = router_node_id {
        if id.trim().is_empty() || id.len() > 256 {
            return Err("routerNodeId must be 1..=256 non-blank characters");
        }
    }
    Ok(())
}
