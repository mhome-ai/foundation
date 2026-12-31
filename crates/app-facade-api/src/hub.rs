use serde::{Deserialize, Serialize};

pub const GET_TARGET: &str = "/app/hub/get";
pub const REMOVE_TARGET: &str = "/app/hub/remove";

pub const LOCAL_GET_TARGET: &str = "/local/hub/get";
pub const LOCAL_CANDIDATES_TARGET: &str = "/local/hub/candidates";
/// Native account operation. Never forward to an existing Space.
/// Read-only preflight accepts an optional hostId. Pending creation receipts
/// take precedence over Host actions. Discovery errors do not hide receipts.
/// A Host action is a current observation, never authorization to mutate.
pub const LOCAL_CREATION_TARGET: &str = "/local/hub/creation";
pub const LOCAL_SETUP_START_TARGET: &str = "/local/hub/setup/start";
pub const LOCAL_SETUP_CONFIRM_TARGET: &str = "/local/hub/setup/confirm";
pub const LOCAL_SETUP_STATUS_TARGET: &str = "/local/hub/setup/status";
pub const LOCAL_SETUP_CANCEL_TARGET: &str = "/local/hub/setup/cancel";

pub const APP_TARGETS: &[&str] = &[GET_TARGET, REMOVE_TARGET];
pub const LOCAL_TARGETS: &[&str] = &[
    LOCAL_GET_TARGET,
    LOCAL_CANDIDATES_TARGET,
    LOCAL_CREATION_TARGET,
    LOCAL_SETUP_START_TARGET,
    LOCAL_SETUP_CONFIRM_TARGET,
    LOCAL_SETUP_STATUS_TARGET,
    LOCAL_SETUP_CANCEL_TARGET,
];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubGetRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_hub_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubState {
    pub space_id: String,
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<HubView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<HubOperation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revocation: Option<HubRevocation>,
}

impl HubState {
    pub fn validate(&self, known_hub_id: Option<&str>) -> Result<(), &'static str> {
        if let Some(operation) = &self.operation {
            operation.validate_replacement()?;
        }
        if self.configured != self.hub.is_some() {
            return Err("configured must exactly match whether a published Hub is present");
        }
        if let Some(revocation) = &self.revocation {
            if known_hub_id != Some(revocation.hub_id.as_str()) {
                return Err("revocation must exactly match knownHubId");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubView {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub hub_type: String,
    pub host_id: String,
    pub is_test: bool,
    pub status: String,
    pub cloud: HubCloudView,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubCloudView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware_version: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HubOperationKind {
    Setup,
    Remove,
    Replace,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HubOperationState {
    Running,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HubOperationPhase {
    /// The owner reserved the handover. This alone says nothing about source readiness.
    ReplacingHub,
    /// Both receipts are accepted. Ownership has not switched yet.
    ReadyToSwitch,
    WaitingForHub,
    PreparingData,
    SyncingData,
    BackingUpData,
    FencingCloud,
    ClearingLocalData,
    Finalizing,
    CleaningUp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubOperation {
    pub kind: HubOperationKind,
    pub state: HubOperationState,
    pub phase: HubOperationPhase,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal_strategy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<HubOperationFailure>,
}

impl HubOperation {
    fn validate_replacement(&self) -> Result<(), &'static str> {
        let replacement = self.kind == HubOperationKind::Replace;
        if replacement
            != matches!(
                self.phase,
                HubOperationPhase::ReplacingHub | HubOperationPhase::ReadyToSwitch
            )
        {
            return Err("Hub replacement phase does not match the operation kind");
        }
        if replacement
            && (self.removal_strategy.is_some()
                || self.hub_id.as_deref().is_none_or(|id| id.trim().is_empty()))
        {
            return Err("Hub replacement requires a source Hub and no removal strategy");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubOperationFailure {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubRevocation {
    pub hub_id: String,
    pub revocation_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubRemoveRequest {
    pub hub_id: String,
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubRemoveResponse {
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<HubOperation>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalHubState {
    pub space_id: String,
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<LocalHubView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<HubOperation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revocation: Option<HubRevocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing: Option<HubPairingOperation>,
    /// Read-only recovery of an unconfirmed native setup request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparation: Option<HubSetupPreparation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "state",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HubSetupPreparation {
    Starting {
        host_id: String,
        expires_at: i64,
    },
    PairingRequired {
        session_id: String,
        candidate: HubCandidate,
        pairing_code: String,
        expires_at: i64,
    },
}
impl HubSetupPreparation {
    pub fn host_id(&self) -> &str {
        match self {
            Self::Starting { host_id, .. } => host_id,
            Self::PairingRequired { candidate, .. } => &candidate.host_id,
        }
    }
}

impl LocalHubState {
    pub fn validate(&self, known_hub_id: Option<&str>) -> Result<(), &'static str> {
        if let Some(operation) = &self.operation {
            operation.validate_replacement()?;
        }
        if self.configured != self.hub.is_some() {
            return Err("configured must exactly match whether a published Hub is present");
        }
        if let Some(revocation) = &self.revocation {
            if known_hub_id != Some(revocation.hub_id.as_str()) {
                return Err("revocation must exactly match knownHubId");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalHubView {
    #[serde(flatten)]
    pub cloud: HubView,
    pub local: LocalHubRuntime,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalHubRuntime {
    pub discovered: bool,
    pub connected: bool,
    /// Exact authenticated LAN Hub has opened its business request gate.
    #[serde(default)]
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubPairingOperation {
    pub session_id: String,
    pub state: String,
    pub phase: String,
    pub started_at: i64,
    pub expires_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<HubOperationFailure>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubCandidatesResponse {
    pub space_id: String,
    #[serde(default)]
    pub candidates: Vec<HubCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubCandidate {
    pub host_id: String,
    pub host_name: String,
    #[serde(rename = "type")]
    pub hub_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubEndpoint {
    pub address: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubSetupStartRequest {
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<HubEndpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "outcome",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HubSetupStartResponse {
    PairingRequired {
        space_id: String,
        session_id: String,
        candidate: HubCandidate,
        pairing_code: String,
        expires_at: i64,
    },
    Running {
        space_id: String,
        hub_id: String,
    },
    Completed {
        space_id: String,
        hub_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubSetupSessionRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubSetupConfirmResponse {
    pub space_id: String,
    pub session_id: String,
    pub accepted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubSetupStatusResponse {
    pub space_id: String,
    pub session_id: String,
    pub complete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing: Option<HubPairingOperation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<HubOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubSetupCancelResponse {
    pub space_id: String,
    pub session_id: String,
    pub cancelled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_state_enforces_published_and_exact_revocation_invariants() {
        let state = HubState {
            space_id: "scope-1".into(),
            configured: false,
            revocation: Some(HubRevocation {
                hub_id: "hub-old".into(),
                revocation_id: "revoke-1".into(),
            }),
            ..HubState::default()
        };
        assert!(state.validate(Some("hub-old")).is_ok());
        assert!(state.validate(Some("hub-other")).is_err());

        let mut invalid = state;
        invalid.configured = true;
        assert!(invalid.validate(Some("hub-old")).is_err());
    }

    #[test]
    fn local_targets_are_disjoint_and_never_public_app_targets() {
        assert!(APP_TARGETS.iter().all(|target| target.starts_with("/app/")));
        assert!(LOCAL_TARGETS
            .iter()
            .all(|target| target.starts_with("/local/")));
        assert!(APP_TARGETS
            .iter()
            .all(|target| !LOCAL_TARGETS.contains(target)));
    }
}
