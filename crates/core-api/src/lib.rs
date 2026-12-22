#![allow(clippy::derivable_impls, clippy::should_implement_trait)]

pub mod client_identity;
pub mod client_object_id;
mod delivery;
pub mod execution_budget;
pub mod extension_preview;
pub mod extension_sources;
mod external_rpc;
pub mod home_graph;
pub mod host;
pub mod ingress;
pub mod interaction_flow;
pub mod internal_event;
pub mod local_client;
pub mod messaging;
pub mod node;
mod node_commissioning;
mod node_metadata;
mod node_service;
pub mod onboard_transport;
pub mod plugin_contributions;
pub mod plugin_operations;
pub mod plugin_preview;
pub mod plugin_publication;
pub mod resource_transfer;
pub mod runtime_space;
pub mod space_access;
pub mod timeouts;
pub mod webhook;
pub use node_commissioning::*;
mod recipient;
mod storage;
mod storage_backend;

pub use delivery::*;
pub use external_rpc::*;
pub use node_metadata::*;
pub use node_service::*;
pub use recipient::*;
pub use storage::*;
pub use storage_backend::*;

pub use runtime_paths::RuntimeEnv;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// Shared MWS transport limits. Both websocket peers must apply these values so
/// an envelope accepted by one side is never rejected solely due to asymmetric
/// transport configuration.
pub const MWS_MAX_MESSAGE_SIZE: usize = 2 * 1024 * 1024;
pub const MWS_MAX_FRAME_SIZE: usize = 2 * 1024 * 1024;
pub const MWS_MAX_WRITE_BUFFER_SIZE: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExceptionCode {
    Unsupported,
    NullData,
    ErrorSubscribe,
    ErrorUnsubscribe,
    ErrorProcessDataReport,
    ErrorProcessDataPoll,
    ErrorLock,
    ErrorUnlock,
    FunctionNoImpl,
    Unreachable,
    Unauthenticated,
    Unauthorized,
    PreconditionFail,
    SessionExpired,
    Internal,
    Unknown,
    NotFound,
    AlreadyExists,
    BadRequest,
    InvalidWidgetDefinition,
    DeadlineExceeded,
    TemporaryUnavailable,
    ResourceLocked,
    WsConnectionLost,
    BillAutomationExceed,
    BillTokenExceed,
    MissingContext,
}

impl ExceptionCode {
    pub fn from_str(s: &str) -> Self {
        match s {
            "UNSUPPORTED" => Self::Unsupported,
            "NULL_DATA" => Self::NullData,
            "ERROR_SUBSCRIBE" => Self::ErrorSubscribe,
            "ERROR_UNSUBSCRIBE" => Self::ErrorUnsubscribe,
            "ERROR_PROCESS_DATA_REPORT" => Self::ErrorProcessDataReport,
            "ERROR_PROCESS_DATA_POLL" => Self::ErrorProcessDataPoll,
            "ERROR_LOCK" => Self::ErrorLock,
            "ERROR_UNLOCK" => Self::ErrorUnlock,
            "FUNCTION_NO_IMPL" => Self::FunctionNoImpl,
            "UNREACHABLE" => Self::Unreachable,
            "UNAUTHENTICATED" => Self::Unauthenticated,
            "UNAUTHORIZED" => Self::Unauthorized,
            "PRECONDITION_FAIL" => Self::PreconditionFail,
            "SESSION_EXPIRED" => Self::SessionExpired,
            "INTERNAL" => Self::Internal,
            "NOT_FOUND" => Self::NotFound,
            "ALREADY_EXISTS" => Self::AlreadyExists,
            "BAD_REQUEST" => Self::BadRequest,
            "INVALID_WIDGET_DEFINITION" => Self::InvalidWidgetDefinition,
            "DEADLINE_EXCEEDED" => Self::DeadlineExceeded,
            "TEMPORARY_UNAVAILABLE" => Self::TemporaryUnavailable,
            "RESOURCE_LOCKED" => Self::ResourceLocked,
            "WS_CONNECTION_LOST" => Self::WsConnectionLost,
            "BILL_AUTOMATION_EXCEED" => Self::BillAutomationExceed,
            "BILL_TOKEN_EXCEED" => Self::BillTokenExceed,
            "MISSING_CONTEXT" => Self::MissingContext,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unsupported => "UNSUPPORTED",
            Self::NullData => "NULL_DATA",
            Self::ErrorSubscribe => "ERROR_SUBSCRIBE",
            Self::ErrorUnsubscribe => "ERROR_UNSUBSCRIBE",
            Self::ErrorProcessDataReport => "ERROR_PROCESS_DATA_REPORT",
            Self::ErrorProcessDataPoll => "ERROR_PROCESS_DATA_POLL",
            Self::ErrorLock => "ERROR_LOCK",
            Self::ErrorUnlock => "ERROR_UNLOCK",
            Self::FunctionNoImpl => "FUNCTION_NO_IMPL",
            Self::Unreachable => "UNREACHABLE",
            Self::Unauthenticated => "UNAUTHENTICATED",
            Self::Unauthorized => "UNAUTHORIZED",
            Self::PreconditionFail => "PRECONDITION_FAIL",
            Self::SessionExpired => "SESSION_EXPIRED",
            Self::Internal => "INTERNAL",
            Self::Unknown => "UNKNOWN",
            Self::NotFound => "NOT_FOUND",
            Self::AlreadyExists => "ALREADY_EXISTS",
            Self::BadRequest => "BAD_REQUEST",
            Self::InvalidWidgetDefinition => "INVALID_WIDGET_DEFINITION",
            Self::DeadlineExceeded => "DEADLINE_EXCEEDED",
            Self::TemporaryUnavailable => "TEMPORARY_UNAVAILABLE",
            Self::ResourceLocked => "RESOURCE_LOCKED",
            Self::WsConnectionLost => "WS_CONNECTION_LOST",
            Self::BillAutomationExceed => "BILL_AUTOMATION_EXCEED",
            Self::BillTokenExceed => "BILL_TOKEN_EXCEED",
            Self::MissingContext => "MISSING_CONTEXT",
        }
    }
}

impl From<ExceptionCode> for String {
    fn from(value: ExceptionCode) -> Self {
        value.as_str().to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl ErrorResponse {
    pub fn new(error_code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            error: error_code.into(),
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

pub struct ClientIds;

impl ClientIds {
    pub fn from_cloud(peer_id: &str, ws_id: &str) -> String {
        format!("C:{}:{}", peer_id, ws_id)
    }

    pub fn from_local(ws_id: &str) -> String {
        format!("L:{}", ws_id)
    }

    pub fn from_telegram(bot_id: &str, chat_id: i64) -> String {
        format!("M:telegram:{}:{}", bot_id, chat_id)
    }

    pub fn is_cloud(client_id: &str) -> bool {
        client_id.starts_with("C:")
    }

    pub fn is_local(client_id: &str) -> bool {
        client_id.starts_with("L:")
    }

    pub fn is_telegram(client_id: &str) -> bool {
        client_id.starts_with("M:telegram:")
    }

    pub fn is_messaging(client_id: &str) -> bool {
        client_id.starts_with("M:")
    }

    pub fn to_telegram_bot_id(client_id: &str) -> Option<i64> {
        let parts: Vec<&str> = client_id.splitn(6, ':').collect();
        parts.get(2)?.parse::<i64>().ok()
    }

    pub fn to_telegram_chat_id(client_id: &str) -> Option<i64> {
        let parts: Vec<&str> = client_id.splitn(6, ':').collect();
        parts.get(3)?.parse::<i64>().ok()
    }

    pub fn to_peer_id(client_id: &str) -> Option<String> {
        let parts: Vec<&str> = client_id.splitn(3, ':').collect();
        parts.get(1).map(|s| s.to_string())
    }

    pub fn to_device_id(client_id: &str) -> Option<String> {
        let parts: Vec<&str> = client_id.splitn(3, ':').collect();
        parts.get(1).map(|s| s.to_string())
    }
}

pub struct MwsMessageType;

impl MwsMessageType {
    pub const HUB_REQ: &'static str = "hrq";
    pub const HUB_RESP: &'static str = "hrp";
    pub const HUB_DATA: &'static str = "hd";
    pub const NODE_REQ: &'static str = "nrq";
    pub const NODE_RESP: &'static str = "nrp";
    pub const NODE_DATA: &'static str = "nd";
    pub const AGENT_REQ: &'static str = "grq";
    pub const AGENT_RESP: &'static str = "grp";
    pub const AGENT_DATA: &'static str = "gd";
    pub const CLOUD_REQ: &'static str = "crq";
    pub const CLOUD_RESP: &'static str = "crp";
    pub const CLOUD_DATA: &'static str = "cd";
    pub const APP_REQ: &'static str = "arq";
    pub const APP_RESP: &'static str = "arp";
    pub const SERVER_REQ: &'static str = "srq";
    pub const SERVER_RESP: &'static str = "srp";
    pub const APP_DATA: &'static str = "ad";
    pub const SERVER_DATA: &'static str = "sd";
}

pub struct MwsSource;

impl MwsSource {
    pub const IOS: &'static str = "ios";
    pub const ANDROID: &'static str = "android";
    pub const WINDOWS: &'static str = "windows";
    pub const MAC: &'static str = "macos";
    pub const LINUX: &'static str = "linux";
    pub const WEB: &'static str = "web";
    pub const MESSAGING: &'static str = "messaging";

    /// Native sources permitted to register a durable application endpoint.
    pub fn native_device_type(source: &str) -> Option<&'static str> {
        match source {
            Self::IOS | Self::ANDROID => Some("phone"),
            Self::MAC | Self::WINDOWS | Self::LINUX => Some("desktop"),
            "pod" => Some("pod"),
            _ => None,
        }
    }

    pub fn is_desktop(source: &str) -> bool {
        matches!(source, Self::MAC | Self::WINDOWS | Self::LINUX)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MwsClientInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
}

impl MwsClientInfo {
    pub fn new(client_id: String, user_id: String) -> Self {
        Self {
            client_id: Some(client_id),
            user_id: Some(user_id),
        }
    }

    pub fn from_ws_id(ws_id: String) -> Self {
        Self {
            client_id: Some(ClientIds::from_local(&ws_id)),
            user_id: None,
        }
    }

    pub fn from_client_id(client_id: String) -> Self {
        Self {
            client_id: Some(client_id),
            user_id: None,
        }
    }

    pub fn to_client_id(&self) -> String {
        self.client_id
            .clone()
            .unwrap_or_else(|| ClientIds::from_local("unknown"))
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MwsMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sig: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
    /// Transport-owned lifecycle data.  It is deliberately separate from the
    /// application payload so schema request bodies never become a framework
    /// envelope.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_info: Option<MwsClientInfo>,
}

// Reject the retired Space selector without changing the transport's existing
// handling of unrelated extension metadata (for example an upstream budget).
impl<'de> Deserialize<'de> for MwsMessage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        if value.get("scopeId").is_some() {
            return Err(serde::de::Error::custom(
                "Use spaceId for the Space selector",
            ));
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Input {
            space_id: Option<String>,
            from: Option<String>,
            target: Option<String>,
            sig: Option<String>,
            r#type: Option<String>,
            payload: Option<String>,
            control: Option<String>,
            error: Option<ErrorResponse>,
            client_info: Option<MwsClientInfo>,
        }
        let v: Input = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
        Ok(Self {
            space_id: v.space_id,
            from: v.from,
            target: v.target,
            sig: v.sig,
            r#type: v.r#type,
            payload: v.payload,
            control: v.control,
            error: v.error,
            client_info: v.client_info,
        })
    }
}

impl MwsMessage {
    pub fn create(
        space_id: Option<String>,
        target: String,
        sig: String,
        payload: String,
        msg_type: String,
    ) -> Self {
        Self {
            space_id,
            target: Some(target),
            sig: Some(sig),
            payload: Some(payload),
            control: None,
            r#type: Some(msg_type),
            from: None,
            error: None,
            client_info: None,
        }
    }

    pub fn dummy() -> Self {
        Self {
            space_id: None,
            from: None,
            target: None,
            sig: None,
            r#type: None,
            payload: None,
            control: None,
            error: None,
            client_info: None,
        }
    }

    pub fn server_response(
        target: String,
        sig: String,
        payload: String,
        client_info: MwsClientInfo,
    ) -> Self {
        Self {
            space_id: None,
            from: None,
            target: Some(target),
            sig: Some(sig),
            r#type: Some(MwsMessageType::SERVER_RESP.to_string()),
            payload: Some(payload),
            control: None,
            error: None,
            client_info: Some(client_info),
        }
    }

    pub fn server_response_error(
        target: String,
        sig: String,
        error: ErrorResponse,
        client_info: MwsClientInfo,
    ) -> Self {
        Self {
            space_id: None,
            from: None,
            target: Some(target),
            sig: Some(sig),
            r#type: Some(MwsMessageType::SERVER_RESP.to_string()),
            payload: None,
            control: None,
            error: Some(error),
            client_info: Some(client_info),
        }
    }

    pub fn connection_server_data(
        target: String,
        payload: String,
        client_info: MwsClientInfo,
    ) -> Self {
        Self {
            space_id: None,
            from: None,
            target: Some(target),
            sig: None,
            r#type: Some(MwsMessageType::SERVER_DATA.to_string()),
            payload: Some(payload),
            control: None,
            error: None,
            client_info: Some(client_info),
        }
    }

    pub fn space_server_data(
        space_id: String,
        target: String,
        payload: String,
        client_info: Option<MwsClientInfo>,
    ) -> Self {
        Self {
            space_id: Some(space_id),
            from: None,
            target: Some(target),
            sig: None,
            r#type: Some(MwsMessageType::SERVER_DATA.to_string()),
            payload: Some(payload),
            control: None,
            error: None,
            client_info,
        }
    }

    pub fn hub_response(
        target: String,
        sig: String,
        payload: String,
        client_info: MwsClientInfo,
    ) -> Self {
        Self {
            space_id: None,
            from: None,
            target: Some(target),
            sig: Some(sig),
            r#type: Some(MwsMessageType::HUB_RESP.to_string()),
            payload: Some(payload),
            control: None,
            error: None,
            client_info: Some(client_info),
        }
    }

    pub fn hub_response_error(
        target: String,
        sig: String,
        error: ErrorResponse,
        client_info: MwsClientInfo,
    ) -> Self {
        Self {
            space_id: None,
            from: None,
            target: Some(target),
            sig: Some(sig),
            r#type: Some(MwsMessageType::HUB_RESP.to_string()),
            payload: None,
            control: None,
            error: Some(error),
            client_info: Some(client_info),
        }
    }

    pub fn hub_request(
        space_id: Option<String>,
        target: String,
        sig: String,
        payload: String,
    ) -> Self {
        Self::hub_request_with_control(space_id, target, sig, payload, None)
    }

    pub fn hub_request_with_control(
        space_id: Option<String>,
        target: String,
        sig: String,
        payload: String,
        control: Option<String>,
    ) -> Self {
        Self {
            space_id,
            from: None,
            target: Some(target),
            sig: Some(sig),
            r#type: Some(MwsMessageType::HUB_REQ.to_string()),
            payload: Some(payload),
            control,
            error: None,
            client_info: None,
        }
    }

    pub fn hub_data(
        space_id: Option<String>,
        target: String,
        sig: String,
        payload: String,
    ) -> Self {
        Self {
            space_id,
            from: None,
            target: Some(target),
            sig: Some(sig),
            r#type: Some(MwsMessageType::HUB_DATA.to_string()),
            payload: Some(payload),
            control: None,
            error: None,
            client_info: None,
        }
    }

    pub fn set_from(&mut self, from: String) {
        self.from = Some(from);
    }

    pub fn set_target(&mut self, target: String) {
        self.target = Some(target);
    }

    pub fn set_sig(&mut self, sig: String) {
        self.sig = Some(sig);
    }

    pub fn set_payload(&mut self, payload: String) {
        self.payload = Some(payload);
    }

    pub fn set_type(&mut self, msg_type: String) {
        self.r#type = Some(msg_type);
    }

    pub fn set_client_info(&mut self, client_info: MwsClientInfo) {
        self.client_info = Some(client_info);
    }
}

impl Default for MwsMessage {
    fn default() -> Self {
        Self::dummy()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeAuthRequest {
    pub protocol_version: node::connection::Version,
    pub role: node::connection::Role,
    pub server_nonce: String,
    pub tenant_id: String,
    pub plugin_public_key: String,
    pub plugin_proof: String,
    pub host_proof: String,
    /// Publisher-signed evidence for this running release, checked before auth succeeds.
    pub metadata: NodeMetadata,
    /// Revision of this Node type's Core-facing contract, independent of package versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_protocol_version: Option<u32>,
    pub hub_id: String,
    pub token: String,
    pub node_type: String,
    pub node_id: String,
    pub space_id: String,
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    pub fingerprint: String,
}

impl std::fmt::Debug for NodeAuthRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeAuthRequest")
            .field("node_type", &self.node_type)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeAuthResponse {
    pub protocol_version: node::connection::Version,
    pub role: node::connection::Role,
    pub server_nonce: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_operations_version: Option<u32>,
    /// Exact release admitted by this authentication. Required when `ok` is true.
    /// Transports carry this snapshot into connection registration unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding_metadata: Option<NodeBindingMetadata>,
    /// Echoed only after the actual Core accepts the Node contract revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_protocol_version: Option<u32>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
}

impl NodeAuthResponse {
    /// Check the Core's acknowledgement before opening business traffic or registering
    /// a connection. Publisher trust is verified by Core, not by this transport helper.
    pub fn admitted_metadata(
        &self,
        request: &NodeAuthRequest,
    ) -> Result<&NodeBindingMetadata, String> {
        let metadata = self
            .binding_metadata
            .as_ref()
            .ok_or("Core did not acknowledge the Node release")?;
        if !self.ok
            || !node::connection::valid_nonce(&self.server_nonce)
            || self.server_nonce != request.server_nonce
            || self
                .session_id
                .as_deref()
                .is_none_or(|id| id.trim().is_empty())
            || self.hub_id.as_ref() != Some(&request.hub_id)
            || self.tenant_id.as_ref() != Some(&request.tenant_id)
            || self.space_id.as_ref() != Some(&request.space_id)
            || self.node_id.as_ref() != Some(&request.node_id)
            || self.core_protocol_version != request.core_protocol_version
            || metadata.core_protocol != request.core_protocol_version
            || metadata.definition.node_type != request.node_type
            || metadata.definition.service_id != request.metadata.service_id
            || metadata.delivery != request.metadata.delivery
            || metadata.version != request.metadata.service_version
            || metadata.source != request.metadata.source.kind()
            || metadata.manifest_sha256 != request.metadata.source.manifest_sha256()
        {
            return Err("Core did not acknowledge this Node release and contract revision".into());
        }
        Ok(metadata)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeTokenIssueRequest {
    pub transaction_id: String,
    pub node_type: String,
    pub candidate_host_id: String,
    pub candidate_fingerprint: String,
    pub challenge: NodeChallengeEvidence,
    pub metadata: NodeMetadata,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NodeInstancePolicy {
    Multiple,
    Singleton,
    Shared,
}

impl NodeInstancePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Multiple => "multiple",
            Self::Singleton => "singleton",
            Self::Shared => "shared",
        }
    }
}

impl Default for NodeInstancePolicy {
    fn default() -> Self {
        Self::Multiple
    }
}

impl std::fmt::Display for NodeInstancePolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for NodeInstancePolicy {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "multiple" | "Multiple" => Ok(Self::Multiple),
            "singleton" | "Singleton" => Ok(Self::Singleton),
            "shared" | "Shared" => Ok(Self::Shared),
            other => Err(format!("unsupported node instance policy: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NodeBindingStatus {
    Pending,
    Active,
    Revoked,
    Expired,
    Failed,
}

impl NodeBindingStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
            Self::Failed => "failed",
        }
    }
}

impl Default for NodeBindingStatus {
    fn default() -> Self {
        Self::Active
    }
}

impl std::fmt::Display for NodeBindingStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for NodeBindingStatus {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "pending" | "Pending" => Ok(Self::Pending),
            "active" | "Active" => Ok(Self::Active),
            "revoked" | "Revoked" => Ok(Self::Revoked),
            "expired" | "Expired" => Ok(Self::Expired),
            "failed" | "Failed" => Ok(Self::Failed),
            other => Err(format!("unsupported node binding status: {other}")),
        }
    }
}

pub const NODE_ONBOARDING_CHALLENGE_PROTOCOL: &str = "meow.node.onboarding.challenge";
pub const NODE_ONBOARDING_CHALLENGE_AUDIENCE: &str = "meow-core:node-onboarding";
pub const NODE_ONBOARDING_CHALLENGE_ALGORITHM: &str = "ES256";
pub const NODE_ONBOARDING_TOKEN_ISSUER_PREFIX: &str = "meow-core:hub:";
pub const NODE_ONBOARDING_TOKEN_AUDIENCE: &str = "meow-node:onboarding";
pub const NODE_ONBOARDING_ES256_ALGORITHM: &str = "ES256";
pub const NODE_ONBOARDING_TRANSACTION_TTL_SECONDS: u64 = 5 * 60;
pub const NODE_ONBOARDING_START_TARGET: &str = "/identity/node/onboarding/start";
pub const NODE_TOKEN_ISSUE_TARGET: &str = "/identity/node/issue";
pub const NODE_TOKEN_REVOKE_TARGET: &str = "/identity/node/revoke";
pub const NODE_TOKEN_LIST_TARGET: &str = "/identity/node/list";
pub const HUB_CONNECTION_PROOF_TARGET: &str = "/identity/hub/prove";
pub const HUB_CONNECTION_PROOF_PROTOCOL: &str = "meow.hub.connection.proof.v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeOnboardingStartRequest {
    pub node_type: String,
    pub candidate_host_id: String,
    pub candidate_fingerprint: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeOnboardingStartResponse {
    pub transaction_id: String,
    pub nonce: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HubConnectionProofRequest {
    #[serde(default, skip_serializing_if = "RuntimeEnv::is_prod")]
    pub env: RuntimeEnv,
    pub protocol: String,
    pub hub_id: String,
    pub tenant_id: String,
    pub space_id: String,
    pub nonce: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HubConnectionProofResponse {
    #[serde(default, skip_serializing_if = "RuntimeEnv::is_prod")]
    pub env: RuntimeEnv,
    pub protocol: String,
    pub hub_id: String,
    pub tenant_id: String,
    pub space_id: String,
    pub nonce: String,
    pub key_id: String,
    pub signature: String,
}

/// Canonical, domain-separated bytes signed by the Hub for one physical WS connection.
/// Length prefixes keep the encoding unambiguous without relying on JSON object ordering.
pub fn hub_connection_proof_signing_payload(request: &HubConnectionProofRequest) -> Vec<u8> {
    let fields = [
        request.protocol.as_str(),
        request.hub_id.as_str(),
        request.tenant_id.as_str(),
        request.space_id.as_str(),
        request.nonce.as_str(),
    ];
    let mut payload = Vec::new();
    for field in fields {
        payload.extend_from_slice(&(field.len() as u64).to_be_bytes());
        payload.extend_from_slice(field.as_bytes());
    }
    if !request.env.is_prod() {
        let field = request.env.as_str();
        payload.extend_from_slice(&(field.len() as u64).to_be_bytes());
        payload.extend_from_slice(field.as_bytes());
    }
    payload
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeChallengeEvidence {
    pub protocol: String,
    pub algorithm: String,
    pub payload: String,
    pub signature: String,
    pub public_key: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeChallengePayload {
    pub runtime_space_policy: runtime_space::RuntimeSpacePolicy,
    #[serde(default, skip_serializing_if = "RuntimeEnv::is_prod")]
    pub env: RuntimeEnv,
    /// TLS key of the Host running this Node, covered by the Node signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_public_key: Option<host::auth::PublicKey>,
    pub protocol: String,
    pub aud: String,
    pub nonce: String,
    pub space_id: String,
    pub node_type: String,
    pub host_id: String,
    pub fingerprint: String,
    pub service_instance_id: String,
    /// Actual running version and exact publisher manifest, bound to this nonce.
    pub service_version: String,
    pub manifest_sha256: String,
    pub instance_policy: NodeInstancePolicy,
    pub instance_slot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NodeTokenIssueResponse {
    pub token: String,
    pub node_id: String,
    pub expires_in: i64,
    pub hub_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeTokenRevokeRequest {
    pub node_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeTokenRevokeResponse {
    pub success: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeTokenListItem {
    pub node_id: String,
    pub node_type: String,
    pub hub_id: String,
    pub host_id: String,
    pub fingerprint: String,
    pub service_instance_id: String,
    pub instance_policy: NodeInstancePolicy,
    pub instance_slot: String,
    pub status: NodeBindingStatus,
    pub issued_at: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeTokenListResponse {
    #[serde(default)]
    pub nodes: Vec<NodeTokenListItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeInstanceListItem {
    pub metadata: NodeBindingMetadata,
    pub node_id: String,
    pub node_type: String,
    pub hub_id: String,
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    pub fingerprint: String,
    pub service_instance_id: String,
    pub instance_policy: NodeInstancePolicy,
    pub instance_slot: String,
    pub binding_status: NodeBindingStatus,
    pub issued_at: i64,
    pub expires_at: i64,
    pub connected: bool,
    pub runtime_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeInstanceListResponse {
    #[serde(default)]
    pub instances: Vec<NodeInstanceListItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticatedSession {
    pub tenant_id: String,
    pub space_id: String,
    pub client: client_identity::AuthenticatedClient,
    pub is_test: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceAccessRequirement {
    Member,
    Owner,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpaceAuthorizationRequest {
    pub tenant_id: String,
    pub space_id: String,
    pub user_id: String,
    pub requirement: SpaceAccessRequirement,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpaceMembershipListRequest {
    pub tenant_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpaceMembership {
    pub tenant_id: String,
    pub space_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServiceCoreInput {
    MessagingCloudRequest {
        request: messaging::MessagingCloudRequest,
    },
    ClientAuth {
        message: MwsMessage,
        ws_id: String,
        space_id: String,
    },
    ClientRequest {
        target: String,
        payload: String,
        ws_id: String,
        tenant_id: String,
        space_id: String,
        client: client_identity::AuthenticatedClient,
        is_test: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        surface_id: Option<String>,
    },
    /// Invokes the canonical Conversation application boundary without a
    /// websocket/client transport identity.
    ConversationRequest {
        target: String,
        payload: String,
        tenant_id: String,
        space_id: String,
        actor_user_id: String,
        /// Required exactly for a Messaging surface. This is the authenticated
        /// relationship generation, never the return address or a provider ID.
        messaging_client_id: Option<String>,
        surface_id: String,
        is_test: bool,
    },
    /// Authorizes a trusted headless actor before a non-Conversation operation
    /// such as binding a shared messaging surface.
    SpaceAuthorization {
        request: SpaceAuthorizationRequest,
    },
    /// Lists authoritative scope memberships for a trusted headless principal.
    SpaceMembershipList {
        request: SpaceMembershipListRequest,
    },
    /// These connection keys come from the network adapter, never the wire payload.
    NodeHello {
        connection_key: String,
        request: node::connection::Hello,
    },
    NodeAuth {
        connection_key: String,
        request: NodeAuthRequest,
    },
    NodeHandshakeClosed {
        connection_key: String,
    },
    HubConnectionProof {
        request: HubConnectionProofRequest,
    },
    NodeRequest {
        target: String,
        payload: String,
        /// Transport-owned metadata for a Node-to-Core request. It is not part
        /// of the integration payload and is validated by the Core target.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        control: Option<String>,
        /// Authenticated source WebSocket connection key provided by ingress.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection_key: Option<String>,
        tenant_id: String,
        space_id: String,
        node_type: String,
        node_id: String,
    },
    /// Reports status from an already authenticated Node transport. Core uses
    /// `connection_key` to bind the untrusted payload to the authoritative
    /// Node session before accepting it into the Hub-owned status projection.
    NodeStatusObserved {
        connection_key: String,
        status: Box<node::status::StatusPayload>,
    },
    ClientResponse {
        session: AuthenticatedSession,
        message: MwsMessage,
    },
    NodeResponse {
        connection_key: String,
        message: MwsMessage,
    },
    /// Return only the credential of this authenticated local User session.
    /// The transport supplies the original session, never peer-selected fields.
    IssueLocalSessionToken {
        session: AuthenticatedSession,
    },
    SetLocalAppClientFocus {
        session: AuthenticatedSession,
        ws_id: String,
        focused: bool,
    },
    RefreshLocalAppClient {
        session: AuthenticatedSession,
        ws_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(
    clippy::large_enum_variant,
    reason = "Keep the public wire fields inline; boxing changes Rust callers for a bounded auth response"
)]
pub enum ServiceCoreResponse {
    MessagingCloudResponse {
        value: serde_json::Value,
    },
    ClientAuth {
        session: Option<AuthenticatedSession>,
        response: MwsMessage,
    },
    ClientRequest {
        response_payload: Option<String>,
        client_info: MwsClientInfo,
    },
    ConversationRequest {
        response_payload: Option<String>,
    },
    SpaceAuthorization {
        authorized: bool,
    },
    SpaceMembershipList {
        memberships: Vec<SpaceMembership>,
    },
    NodeHello(node::connection::HelloResponse),
    NodeAuth(NodeAuthResponse),
    HubConnectionProof(HubConnectionProofResponse),
    NodeRequest {
        response_payload: Option<String>,
    },
    LocalSessionToken(String),
    Ack {
        handled: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ServiceCoreOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<ServiceCoreResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

impl UserInfo {
    pub fn new(id: String) -> Self {
        Self {
            id: Some(id),
            name: None,
            email: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceMember {
    pub id: Option<String>,
    pub email: Option<String>,
    pub name: Option<String>,
    pub pending: bool,
    pub role: Option<String>,
}

impl Default for SpaceMember {
    fn default() -> Self {
        Self {
            id: None,
            email: None,
            name: None,
            pending: false,
            role: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceInfo {
    pub name: Option<String>,
    pub id: Option<String>,
    pub pending: bool,
    pub members: Option<Vec<SpaceMember>>,
    pub execution_env: Option<String>,
    pub mode: Option<String>,
    pub connection_mode: Option<String>,
    pub agent_mode: Option<String>,
    pub default_active: bool,
    #[serde(default)]
    pub is_test: bool,
}

impl Default for SpaceInfo {
    fn default() -> Self {
        Self {
            name: None,
            id: None,
            pending: false,
            members: None,
            execution_env: None,
            mode: None,
            connection_mode: None,
            agent_mode: None,
            default_active: false,
            is_test: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthConfig {
    pub tenant_id: String,
    pub command_timeout: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_info: Option<UserInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<client_identity::AuthenticatedClient>,
    pub space: SpaceInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jwt_token: Option<String>,
}

impl AuthConfig {
    pub fn new(
        tenant_id: String,
        command_timeout: i32,
        user_info: UserInfo,
        space: SpaceInfo,
    ) -> Self {
        Self {
            tenant_id,
            command_timeout,
            user_info: Some(user_info),
            client: None,
            space,
            hub_id: None,
            jwt_token: None,
        }
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            tenant_id: String::new(),
            command_timeout: 10,
            user_info: None,
            client: None,
            space: SpaceInfo::default(),
            hub_id: None,
            jwt_token: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthRequest {
    pub token: String,
    pub source: String,
    pub space_id: String,
    pub device_id: String,
    pub client_source: String,
    #[serde(default)]
    pub tenant_id: Option<String>,
    #[serde(default)]
    pub hub_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubMdnsInstanceRecord {
    pub tenant_id: String,
    pub space_id: String,
    pub hub_id: String,
    pub space_name: String,
}

/// Binds commissioning to the Host TLS identity, environment and immutable
/// runtime policy. The non-UTF8 domain cannot be requested as a plain nonce.
pub fn hub_commission_tls_payload(
    nonce: &str,
    host_id: &str,
    key: &host::auth::PublicKey,
    env: RuntimeEnv,
    policy: &runtime_space::RuntimeSpacePolicy,
) -> Vec<u8> {
    let mut out = b"\xffmeow-hub-tls-v2\0".to_vec();
    let (mode, tenant, scope) = match policy {
        runtime_space::RuntimeSpacePolicy::Multi {} => ("multi", "", ""),
        runtime_space::RuntimeSpacePolicy::Single { space } => {
            ("single", space.tenant_id.as_str(), space.space_id.as_str())
        }
    };
    for field in [
        nonce,
        host_id,
        key.x.as_str(),
        key.y.as_str(),
        env.as_str(),
        mode,
        tenant,
        scope,
    ] {
        out.extend_from_slice(&(field.len() as u64).to_be_bytes());
        out.extend_from_slice(field.as_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        hub_connection_proof_signing_payload, HubConnectionProofRequest, MwsMessage,
        MwsMessageType, NodeOnboardingStartRequest, HUB_CONNECTION_PROOF_PROTOCOL,
    };

    #[test]
    fn hub_connection_proof_payload_is_unambiguous_and_nonce_bound() {
        let request = HubConnectionProofRequest {
            env: Default::default(),
            protocol: HUB_CONNECTION_PROOF_PROTOCOL.to_string(),
            hub_id: "hub-1".to_string(),
            tenant_id: "tenant-1".to_string(),
            space_id: "scope-1".to_string(),
            nonce: "nonce-1".to_string(),
        };
        let payload = hub_connection_proof_signing_payload(&request);
        let mut changed = request.clone();
        changed.nonce = "nonce-2".to_string();

        assert_ne!(payload, hub_connection_proof_signing_payload(&changed));
        assert!(payload.starts_with(&(HUB_CONNECTION_PROOF_PROTOCOL.len() as u64).to_be_bytes()));
    }

    #[test]
    fn scoped_server_data_builds_scope_envelope() {
        let message = MwsMessage::space_server_data(
            "scope-1".to_string(),
            "/dialog".to_string(),
            "{}".to_string(),
            None,
        );

        assert_eq!(message.space_id.as_deref(), Some("scope-1"));
        assert_eq!(message.target.as_deref(), Some("/dialog"));
        assert_eq!(message.r#type.as_deref(), Some(MwsMessageType::SERVER_DATA));
        assert_eq!(message.payload.as_deref(), Some("{}"));
        assert!(message.client_info.is_none());
    }

    #[test]
    fn node_onboarding_start_contract_uses_camel_case_and_rejects_unknown_fields() {
        let request = NodeOnboardingStartRequest {
            node_type: "matter".to_string(),
            candidate_host_id: "host-1".to_string(),
            candidate_fingerprint: "sha256:abc".to_string(),
            idempotency_key: "attempt-1".to_string(),
        };

        let json = serde_json::to_value(&request).expect("serialize start request");
        assert_eq!(json["candidateHostId"], "host-1");
        assert_eq!(json["idempotencyKey"], "attempt-1");

        let invalid = serde_json::json!({
            "nodeType": "matter",
            "candidateHostId": "host-1",
            "candidateFingerprint": "sha256:abc",
            "idempotencyKey": "attempt-1",
            "nonce": "caller-must-not-supply-this"
        });
        assert!(serde_json::from_value::<NodeOnboardingStartRequest>(invalid).is_err());
    }
}
pub mod device_binding;

#[cfg(test)]
mod space_envelope_regression {
    use super::*;
    #[test]
    fn retired_selector_is_rejected_without_rejecting_transport_extensions() {
        let value = serde_json::json!({"spaceId":"home","type":"arq","executionBudget":{"deadlineUnixMs":1}});
        let message: MwsMessage = serde_json::from_value(value).unwrap();
        assert_eq!(message.space_id.as_deref(), Some("home"));
        let wire = serde_json::to_value(message).unwrap();
        assert_eq!(wire["spaceId"], "home");
        assert!(wire.get("scopeId").is_none());
        for value in [
            serde_json::json!({"scopeId":"other"}),
            serde_json::json!({"scopeId":"other","spaceId":"home"}),
        ] {
            assert!(serde_json::from_value::<MwsMessage>(value).is_err());
        }
    }
}

pub use host::services::{
    ServiceRuntimePhase, ServiceRuntimeState, WaitServiceRuntimeStateRequest,
};
