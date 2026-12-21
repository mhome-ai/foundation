//! Core-owned unified local Thread network service contract for authenticated Native Plugins (`/node/thread/v1/*`).
//!
//! Control and credential mediation belong to MeowCore; runtime Thread data-plane traffic
//! travels directly over LAN IPv6 (OMR prefix / ND6 RA) and SRP/mDNS Advertising Proxy.
pub use crate::node::contracts::thread::{
    ThreadBackboneStatus, ThreadCapabilitiesResponse, ThreadDatasetApplyMode,
    ThreadDatasetApplyRequest, ThreadDatasetApplyResponse, ThreadDiagnosticsResponse,
    ThreadDiscoveryStatus, ThreadMeshStatus, ThreadNeighborDiagnostic, ThreadRadioBackend,
    ThreadRcpInfo, ThreadRouterRole, ThreadRouterStatus, ThreadSrpServerState,
    ThreadStateChangedEvent, CAPABILITIES_TARGET as ROUTER_CAPABILITIES_TARGET,
    CORE_PROTOCOL_VERSION as THREAD_ROUTER_PROTOCOL,
    DATASET_APPLY_TARGET as ROUTER_DATASET_APPLY_TARGET,
    DIAGNOSTICS_TARGET as ROUTER_DIAGNOSTICS_TARGET, NODE_TYPE as THREAD_ROUTER_NODE,
    STATE_CHANGED_TARGET as ROUTER_STATE_CHANGED_TARGET, STATUS_TARGET as ROUTER_STATUS_TARGET,
};
pub use crate::node::thread_tlv::{
    decode_dataset_hex, encode_lower_hex, format_mesh_local_prefix, is_lower_hex_len,
    parse_active_dataset_bytes, parse_active_dataset_hex, parse_border_router_active_dataset_hex,
    tlv_type, validate_mesh_local_prefix_cidr, validate_network_name, ActiveDatasetBuildInput,
    ParsedActiveDataset, ThreadActiveTimestamp, ThreadDatasetSummary, ACTIVE_TIMESTAMP_LEN,
    BROADCAST_PAN_ID, CHANNEL_PAGE_24GHZ, DEFAULT_24GHZ_CHANNEL_MASK, EXT_PAN_ID_LEN,
    MAX_24GHZ_CHANNEL, MAX_DATASET_BYTES, MAX_DATASET_HEX_LEN, MAX_NETWORK_NAME_BYTES,
    MAX_PSKC_LEN, MESH_LOCAL_PREFIX_LEN, MIN_24GHZ_CHANNEL, NETWORK_KEY_LEN,
};
use serde::{Deserialize, Serialize};
use std::fmt;

pub const STATUS_TARGET: &str = "/node/thread/v1/status";
pub const DATASET_TARGET: &str = "/node/thread/v1/dataset";

/// Authorized Core Plugin `nodeType` values allowed to retrieve the Space Active Operational Dataset
/// via `/node/thread/v1/dataset`.
pub const DATASET_AUTHORIZED_CORE_NODE_TYPES: &[&str] = &["matter"];

pub const ERROR_ROUTER_NOT_CONFIGURED: &str = "THREAD_ROUTER_NOT_CONFIGURED";
pub const ERROR_ROUTER_OFFLINE: &str = "THREAD_ROUTER_OFFLINE";
pub const ERROR_DATASET_NOT_READY: &str = "THREAD_DATASET_NOT_READY";
pub const ERROR_DATASET_MISMATCH: &str = "THREAD_DATASET_MISMATCH";
pub const ERROR_CUSTODY_MISSING: &str = "THREAD_CUSTODY_MISSING";
pub const ERROR_BACKBONE_NO_IPV6: &str = "THREAD_BACKBONE_NO_IPV6";
pub const ERROR_RCP_UNHEALTHY: &str = "THREAD_RCP_UNHEALTHY";
pub const ERROR_UNAUTHORIZED: &str = "THREAD_UNAUTHORIZED";
pub const ERROR_INVALID_INPUT: &str = "INVALID_INPUT";
pub const ERROR_STALE_EPOCH: &str = "THREAD_STALE_EPOCH";
pub const ERROR_PROTOCOL: &str = "THREAD_PROTOCOL_ERROR";
pub const ERROR_TIMEOUT: &str = "THREAD_TIMEOUT";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadNetworkSource {
    Managed,
    Imported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadConvergenceState {
    Aligned,
    Pending,
    Mismatch,
    Offline,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadProblem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_node_id: Option<String>,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadRouterSnapshot {
    pub node_id: String,
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    pub online: bool,
    pub attached: bool,
    pub role: ThreadRouterRole,
    pub convergence: ThreadConvergenceState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dataset_digest: Option<String>,
    #[serde(default)]
    pub omr_prefixes: Vec<String>,
    pub srp_service_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rcp_healthy: Option<bool>,
    pub router_advertising: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadStatusRequest {}

/// Sanitized Space-level Thread network status returned by `/node/thread/v1/status`
/// and `/app/thread/status`. Never carries Network Key, PSKc, or raw operational dataset TLV hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadStatusResponse {
    /// True when the Space has a valid dataset in custody and either:
    /// - at least one bound Thread BR is online, attached, aligned, and advertising IPv6/OMR, OR
    /// - the dataset is externally imported with zero bound MeowLink BRs (external TBR mode).
    pub ready_for_commissioning: bool,
    /// True when at least one bound MeowLink Thread BR is online and attached to the Space mesh.
    pub mesh_online: bool,
    pub has_dataset: bool,
    pub custody_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ThreadNetworkSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ownership_epoch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<ThreadDatasetSummary>,
    pub bound_router_count: u32,
    pub online_router_count: u32,
    pub attached_router_count: u32,
    #[serde(default)]
    pub omr_prefixes: Vec<String>,
    #[serde(default)]
    pub routers: Vec<ThreadRouterSnapshot>,
    #[serde(default)]
    pub problems: Vec<ThreadProblem>,
}

impl ThreadStatusResponse {
    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(network) = &self.network {
            network.validate()?;
        }
        if self.has_dataset && self.network.is_none() {
            return Err("hasDataset=true requires network summary");
        }
        if !self.has_dataset && self.network.is_some() {
            return Err("hasDataset=false must not include network summary");
        }
        if self.online_router_count > self.bound_router_count
            || self.attached_router_count > self.online_router_count
        {
            return Err("Router count invariants violated");
        }
        for router in &self.routers {
            if let Some(digest) = &router.dataset_digest {
                if !is_lower_hex_len(digest, 64) {
                    return Err("Router datasetDigest must be 64 lowercase hexadecimal characters");
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDatasetRequest {}

/// Active Operational Dataset payload returned to authorized Core Plugins (`/node/thread/v1/dataset`)
/// for in-memory commissioning only. Redacts `operational_dataset_hex` in `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDatasetResponse {
    pub operational_dataset_hex: String,
    pub summary: ThreadDatasetSummary,
    pub source: ThreadNetworkSource,
    pub ownership_epoch: u64,
    pub revision: u64,
    pub attached_router_count: u32,
}

impl fmt::Debug for ThreadDatasetResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadDatasetResponse")
            .field("operational_dataset_hex", &"[REDACTED]")
            .field("summary", &self.summary)
            .field("source", &self.source)
            .field("ownership_epoch", &self.ownership_epoch)
            .field("revision", &self.revision)
            .field("attached_router_count", &self.attached_router_count)
            .finish()
    }
}

impl ThreadDatasetResponse {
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
            return Err("ThreadDatasetResponse summary disagrees with operationalDatasetHex");
        }
        Ok(())
    }
}

/// Returns true iff an authenticated Native Plugin with the given verified Core metadata
/// is permitted to retrieve the Space Active Operational Dataset via `/node/thread/v1/dataset`.
pub fn is_authorized_dataset_consumer(kind: crate::PluginKind, node_type: &str) -> bool {
    kind == crate::PluginKind::Core && DATASET_AUTHORIZED_CORE_NODE_TYPES.contains(&node_type)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{OperationResult, RuntimeRequest, RuntimeResponse, V1};
    use serde_json::Value;

    #[test]
    fn conformance_fixture_roundtrips_and_validates_against_schema() {
        let manifest: Value =
            serde_json::from_str(include_str!("../../manifest/core.v1.json")).unwrap();
        let node_thread = &manifest["protocols"]["nodeThread"];
        assert_eq!(node_thread["statusTarget"], STATUS_TARGET);
        assert_eq!(node_thread["datasetTarget"], DATASET_TARGET);
        let thread_plugin = &manifest["protocols"]["threadPlugin"];
        assert_eq!(thread_plugin["nodeType"], THREAD_ROUTER_NODE);
        assert_eq!(thread_plugin["coreProtocol"], THREAD_ROUTER_PROTOCOL);
        assert_eq!(
            thread_plugin["capabilitiesTarget"],
            ROUTER_CAPABILITIES_TARGET
        );
        assert_eq!(thread_plugin["statusTarget"], ROUTER_STATUS_TARGET);
        assert_eq!(
            thread_plugin["datasetApplyTarget"],
            ROUTER_DATASET_APPLY_TARGET
        );
        assert_eq!(
            thread_plugin["diagnosticsTarget"],
            ROUTER_DIAGNOSTICS_TARGET
        );
        assert_eq!(
            thread_plugin["stateChangedTarget"],
            ROUTER_STATE_CHANGED_TARGET
        );

        let schema_val: Value =
            serde_json::from_str(include_str!("../../schema/node-thread.v1.schema.json")).unwrap();
        let fixture_val: Value =
            serde_json::from_str(include_str!("../../fixtures/node-thread.conformance.json"))
                .unwrap();

        let validator = jsonschema::validator_for(&schema_val).unwrap();
        if let Err(err) = validator.validate(&fixture_val) {
            panic!("node-thread conformance fixture failed schema validation: {err}");
        }

        let errors = &fixture_val["routerProblems"];
        assert_eq!(errors[0]["code"], ERROR_STALE_EPOCH);
        assert_eq!(errors[1]["code"], ERROR_PROTOCOL);
        for problem in errors.as_array().unwrap() {
            serde_json::from_value::<ThreadProblem>(problem.clone()).unwrap();
        }
        let status_req: RuntimeRequest<ThreadStatusRequest> =
            serde_json::from_value(fixture_val["statusRequest"].clone()).unwrap();
        assert_eq!(status_req.version, V1);

        let status_resp: RuntimeResponse =
            serde_json::from_value(fixture_val["statusResponse"].clone()).unwrap();
        assert_eq!(status_resp.version, V1);
        let OperationResult::Success {
            data: Some(status_data),
            ..
        } = status_resp.result
        else {
            panic!("expected status success");
        };
        let status: ThreadStatusResponse = serde_json::from_value(status_data).unwrap();
        status.validate().unwrap();
        assert!(status.ready_for_commissioning);
        assert!(status.mesh_online);

        let dataset_req: RuntimeRequest<ThreadDatasetRequest> =
            serde_json::from_value(fixture_val["datasetRequest"].clone()).unwrap();
        assert_eq!(dataset_req.version, V1);

        let dataset_resp: RuntimeResponse =
            serde_json::from_value(fixture_val["datasetResponse"].clone()).unwrap();
        let OperationResult::Success {
            data: Some(dataset_data),
            ..
        } = dataset_resp.result
        else {
            panic!("expected dataset success");
        };
        let dataset: ThreadDatasetResponse = serde_json::from_value(dataset_data).unwrap();
        dataset.validate().unwrap();
        assert!(!format!("{dataset:?}").contains(&dataset.operational_dataset_hex));

        let caps: ThreadCapabilitiesResponse =
            serde_json::from_value(fixture_val["routerCapabilities"].clone()).unwrap();
        assert_eq!(caps.radio_backend, ThreadRadioBackend::Esp32s3H2Rcp);

        let router_status: ThreadRouterStatus =
            serde_json::from_value(fixture_val["routerStatus"].clone()).unwrap();
        router_status.validate().unwrap();

        let apply_req: ThreadDatasetApplyRequest =
            serde_json::from_value(fixture_val["routerDatasetApplyRequest"].clone()).unwrap();
        apply_req.validate().unwrap();
        assert!(!format!("{apply_req:?}").contains(&apply_req.active_dataset_hex));

        let apply_resp: ThreadDatasetApplyResponse =
            serde_json::from_value(fixture_val["routerDatasetApplyResponse"].clone()).unwrap();
        apply_resp.active_dataset_summary.validate().unwrap();

        let state_event: ThreadStateChangedEvent =
            serde_json::from_value(fixture_val["routerStateChangedEvent"].clone()).unwrap();
        state_event.status.validate().unwrap();

        let diag: ThreadDiagnosticsResponse =
            serde_json::from_value(fixture_val["routerDiagnostics"].clone()).unwrap();
        assert!(!diag.srp_services.is_empty());
    }

    #[test]
    fn dataset_authorization_restricts_to_core_matter_only() {
        assert!(is_authorized_dataset_consumer(
            crate::PluginKind::Core,
            "matter"
        ));
        assert!(!is_authorized_dataset_consumer(
            crate::PluginKind::Extension,
            "matter"
        ));
        assert!(!is_authorized_dataset_consumer(
            crate::PluginKind::Core,
            "thread"
        ));
        assert!(!is_authorized_dataset_consumer(
            crate::PluginKind::Core,
            "ble-relay"
        ));
        assert!(!is_authorized_dataset_consumer(
            crate::PluginKind::Core,
            "camera"
        ));
    }
}
