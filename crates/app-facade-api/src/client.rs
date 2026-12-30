//! Live Space connections. Each Web tab is an independent session.
use serde::{Deserialize, Serialize};

pub const CLIENTS_TARGET: &str = "/app/client/sessions/list";
pub const CLIENTS_CONTRACT: &str = "mhome.client.sessions.v1";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientSession {
    /// Absent for Web sessions. Required for every registered endpoint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_client_id: Option<String>,
    pub session_id: String,
    pub source: String,
    pub device_type: String,
    pub is_current: bool,
    pub route_kind: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clients {
    pub contract: String,
    pub space_id: String,
    pub observed_at_ms: i64,
    pub sessions: Vec<ClientSession>,
}
