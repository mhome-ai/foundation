//! User-requested Host proxying.
//! Core forwards a short cloud access token; it never claims or impersonates a User.
use core_api::host::management::{HostRuntimeAction, HostRuntimeRequest};
use core_api::host::HostInfo;
use core_api::host::{access::HostStatus, auth::PublicKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// Keep Rust source compatibility for consumers pinned across the domain move.
pub use crate::client::{ClientSession, Clients, CLIENTS_CONTRACT, CLIENTS_TARGET};
pub use crate::host::{
    Instance, Instances, InstancesRequest, Observation, ObservationStatus, INSTANCES_CONTRACT,
    INSTANCES_TARGET,
};

pub const HOST_AUTHORIZATION_TARGET: &str = "/app/host/authorization";
pub const HOST_ACCESS_TARGET: &str = "/app/host/access/issue";
pub const HOSTS_TARGET: &str = "/app/system/hosts/get";
pub const HOSTS_PERMISSIONS_TARGET: &str = "/app/system/hosts/permissions";
pub const HOSTS_RUNTIME_TARGET: &str = "/app/system/hosts/runtime";
pub const HOSTS_CONTRACT: &str = "mhome.system.hosts.v1";
pub const HOSTS_RUNTIME_CONTRACT: &str = "mhome.system.hosts.runtime.v1";
/// Cloud-issued credentials for the verified User; forwarded by Client/Core, never minted by Core.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostAuthorization {
    pub access_token: String,
    pub host_public_key: PublicKey,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostsRequest {
    #[serde(default)]
    pub authorizations: BTreeMap<String, HostAuthorization>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostsRuntimeRequest {
    pub host_id: String,
    pub authorization: HostAuthorization,
    #[serde(flatten)]
    pub action: HostRuntimeAction<String>,
}
impl HostsRuntimeRequest {
    pub fn into_host_request(self) -> (HostAuthorization, HostRuntimeRequest<String>) {
        (
            self.authorization,
            HostRuntimeRequest {
                host_id: self.host_id,
                action: self.action,
            },
        )
    }
}
/// Hub-vantage machine observation. `source` is `local` for the Hub host or `mdns`
/// for other LAN records. Only status/challenge are public; `/info` needs a User token.
/// First claim remains native Client-to-Host even when inventory comes through Core.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Host {
    pub host_id: String,
    /// Discovery environment for directory identity; never proof of authorization.
    pub env: core_api::RuntimeEnv,
    pub host_name: String,
    pub host_type: String,
    pub source: String,
    pub reachable: bool,
    #[serde(default)]
    pub claimable: bool,
    pub authorization: Option<HostStatus>,
    pub challenge: Option<String>,
    pub info: Observation<HostInfo>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hosts {
    pub contract: String,
    pub space_id: String,
    pub observed_at_ms: i64,
    pub hosts: Vec<Host>,
}
/// Hub-vantage Host management. `result` is the native Host runtime payload
/// (`HostRuntimeResponse.data` or metrics).
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostsRuntime {
    pub contract: String,
    pub space_id: String,
    pub host_id: String,
    pub result: serde_json::Value,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostAccessRequest {
    pub challenge: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostAccessResponse {
    pub access_token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostsPermissionsRequest {
    pub host_id: String,
    pub authorization: HostAuthorization,
}
