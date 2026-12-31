//! Client operations. Home layouts belong to the current Space member;
//! live sessions belong to a Space and each Web tab is an independent session.
use serde::{Deserialize, Serialize};

pub const NAVIGATION_CATALOG: &str = "/app/client/navigation/catalog";
pub const NAVIGATION_GET: &str = "/app/client/navigation/get";
pub const NAVIGATION_UPDATE: &str = "/app/client/navigation/update";
pub const NAVIGATION_CHANGED: &str = "/client/navigation/changed";
pub const NAVIGATION_CARDS: &str = include_str!("../manifest/navigation-cards.v1.json");
pub const NAVIGATION_CONTRACT: &str = "mhome.client.navigation.v1";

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
