//! Shared user-program control and lightweight display-name contracts.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const START: &str = "/app/automation/start";
pub const STOP: &str = "/app/automation/stop";
pub const RENAME: &str = "/app/automation/rename";
pub const DESCRIPTION_UPDATE: &str = "/app/automation/description/update";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartInput {
    pub automation_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_symbol: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StopInput {
    pub automation_id: String,
}

/// Acknowledged control and its subsequent state observation. Accepted does not mean
/// a Task Flow's actions have completed. Unknown observation must never trigger a control retry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlOutput {
    pub automation_id: String,
    pub accepted: bool,
    pub state_status: ControlStateStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ControlStateStatus {
    Known,
    Unknown,
}

impl ControlOutput {
    pub fn known(automation_id: String, enabled: bool, running: bool) -> Self {
        Self {
            automation_id,
            accepted: true,
            state_status: ControlStateStatus::Known,
            enabled: Some(enabled),
            running: Some(running),
        }
    }
    pub fn unknown(automation_id: String) -> Self {
        Self {
            automation_id,
            accepted: true,
            state_status: ControlStateStatus::Unknown,
            enabled: None,
            running: None,
        }
    }
    pub fn is_valid(&self) -> bool {
        self.accepted
            && !self.automation_id.trim().is_empty()
            && match self.state_status {
                ControlStateStatus::Known => self.enabled.is_some() && self.running.is_some(),
                ControlStateStatus::Unknown => self.enabled.is_none() && self.running.is_none(),
            }
    }
    pub fn into_response(self) -> crate::FacadeResponse {
        if !self.is_valid() {
            return crate::FacadeResponse::error(
                "INVALID_RESPONSE",
                "Expected Automation control receipt",
            );
        }
        let unknown = self.state_status == ControlStateStatus::Unknown;
        let id = self.automation_id.clone();
        let response =
            crate::FacadeResponse::success(serde_json::to_value(self).expect("control receipt"));
        if unknown {
            response.with_warning(crate::FacadeProblem {
                code: "AUTOMATION_STATE_UNAVAILABLE".into(),
                message: "Control request accepted; current Automation state is unavailable".into(),
                details: Some(serde_json::json!({"automationId": id})),
            })
        } else {
            response
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenameInput {
    pub automation_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenameOutput {
    pub automation_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DescriptionInput {
    pub automation_id: String,
    pub expected_script_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub var_description: BTreeMap<String, String>,
}
