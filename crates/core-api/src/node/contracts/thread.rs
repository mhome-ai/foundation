//! Private Core-to-Thread Border Router Node contract (`coreProtocol = 1`).
//!
//! Generic App and Plugin callers cannot invoke `/thread/v1/*`; MeowCore mediates all
//! dataset synchronization, multi-BR convergence, and status collection.
use crate::node::thread_tlv::{parse_border_router_active_dataset_hex, ThreadDatasetSummary};
use serde::{Deserialize, Serialize};
use std::fmt;

pub const NODE_TYPE: &str = "thread";
pub const CORE_PROTOCOL_VERSION: u32 = 1;

pub const CAPABILITIES_TARGET: &str = "/thread/v1/capabilities";
pub const STATUS_TARGET: &str = "/thread/v1/status";
pub const DATASET_APPLY_TARGET: &str = "/thread/v1/dataset/apply";
pub const DIAGNOSTICS_TARGET: &str = "/thread/v1/diagnostics";
pub const STATE_CHANGED_TARGET: &str = "/thread/v1/state-changed";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadRadioBackend {
    Esp32s3H2Rcp,
    Esp32c5Native,
    HostOtbr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadRouterRole {
    Disabled,
    Detached,
    Child,
    Router,
    Leader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadSrpServerState {
    Disabled,
    Running,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadRcpInfo {
    pub transport: String,
    pub version: String,
    pub healthy: bool,
    pub reset_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadCapabilitiesResponse {
    pub radio_backend: ThreadRadioBackend,
    pub thread_version: String,
    pub supports_nat64: bool,
    pub supports_srp_proxy: bool,
    pub supports_pending_dataset: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rcp: Option<ThreadRcpInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadBackboneStatus {
    pub interface_up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv6_link_local: Option<String>,
    #[serde(default)]
    pub ipv6_addresses: Vec<String>,
    #[serde(default)]
    pub omr_prefixes: Vec<String>,
    #[serde(default)]
    pub on_link_prefixes: Vec<String>,
    pub router_advertising: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDiscoveryStatus {
    pub srp_server_state: ThreadSrpServerState,
    pub registered_service_count: u32,
    pub mdns_proxy_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadMeshStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rloc16: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partition_id: Option<u32>,
    pub router_count: u16,
    pub child_count: u16,
    pub neighbor_count: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadRouterStatus {
    pub attached: bool,
    pub role: ThreadRouterRole,
    pub has_active_dataset: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_dataset_summary: Option<ThreadDatasetSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ownership_epoch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_revision: Option<u64>,
    pub backbone: ThreadBackboneStatus,
    pub discovery: ThreadDiscoveryStatus,
    pub mesh: ThreadMeshStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rcp: Option<ThreadRcpInfo>,
}

impl ThreadRouterStatus {
    pub fn validate(&self) -> Result<(), &'static str> {
        match (self.has_active_dataset, &self.active_dataset_summary) {
            (true, Some(summary)) => summary.validate()?,
            (false, None) => {}
            (true, None) => {
                return Err("hasActiveDataset=true requires activeDatasetSummary");
            }
            (false, Some(_)) => {
                return Err("hasActiveDataset=false must not include activeDatasetSummary");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadDatasetApplyMode {
    /// Only populate an unconfigured router or confirm an identical canonical dataset.
    /// Rejects non-empty routers holding a different dataset so Core never silently overwrites
    /// an externally rotated network.
    JoinOrForm,
    /// Explicitly overwrite an existing dataset after operator confirmation.
    ForceReplace,
}

/// Core-to-BR request to apply the Space's authoritative Active Operational Dataset.
/// Redacts `active_dataset_hex` in `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDatasetApplyRequest {
    pub ownership_epoch: u64,
    pub revision: u64,
    pub mode: ThreadDatasetApplyMode,
    pub active_dataset_hex: String,
}

impl fmt::Debug for ThreadDatasetApplyRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadDatasetApplyRequest")
            .field("ownership_epoch", &self.ownership_epoch)
            .field("revision", &self.revision)
            .field("mode", &self.mode)
            .field("active_dataset_hex", &"[REDACTED]")
            .finish()
    }
}

impl ThreadDatasetApplyRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.ownership_epoch == 0 {
            return Err("ownershipEpoch must be >= 1");
        }
        if self.revision == 0 {
            return Err("revision must be >= 1");
        }
        parse_border_router_active_dataset_hex(&self.active_dataset_hex)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDatasetApplyResponse {
    pub applied: bool,
    pub ownership_epoch: u64,
    pub revision: u64,
    pub active_dataset_summary: ThreadDatasetSummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadStateChangedEvent {
    pub reason: String,
    pub status: ThreadRouterStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadNeighborDiagnostic {
    pub rloc16: u16,
    pub is_child: bool,
    pub link_quality_in: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average_rssi: Option<i8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_rssi: Option<i8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDiagnosticsResponse {
    #[serde(default)]
    pub omr_prefixes: Vec<String>,
    #[serde(default)]
    pub on_link_prefixes: Vec<String>,
    #[serde(default)]
    pub srp_services: Vec<String>,
    #[serde(default)]
    pub neighbors: Vec<ThreadNeighborDiagnostic>,
}
