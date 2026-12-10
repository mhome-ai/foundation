//! Core-owned unified local BLE transport contract for authenticated Native Plugins.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const SCAN_TARGET: &str = "/node/ble/v1/scan";
pub const OPEN_TARGET: &str = "/node/ble/v1/open";
pub const OP_TARGET: &str = "/node/ble/v1/op";
pub const CLOSE_TARGET: &str = "/node/ble/v1/close";
pub const EVENT_TARGET: &str = "/node/ble/v1/event";

pub const DEFAULT_SCAN_TIMEOUT_MS: u64 = 5_000;
pub const MIN_SCAN_TIMEOUT_MS: u64 = 1_000;
pub const MAX_SCAN_TIMEOUT_MS: u64 = 15_000;

pub const DEFAULT_OPEN_TIMEOUT_MS: u64 = 10_000;
pub const MIN_OPEN_TIMEOUT_MS: u64 = 1_000;
pub const MAX_OPEN_TIMEOUT_MS: u64 = 30_000;

pub const DEFAULT_OP_TIMEOUT_MS: u64 = 10_000;
pub const MIN_OP_TIMEOUT_MS: u64 = 1_000;
pub const MAX_OP_TIMEOUT_MS: u64 = 30_000;

pub const DEFAULT_CLOSE_TIMEOUT_MS: u64 = 5_000;
pub const MIN_CLOSE_TIMEOUT_MS: u64 = 500;
pub const MAX_CLOSE_TIMEOUT_MS: u64 = 15_000;

pub const MAX_FILTERS: usize = 8;
pub const MAX_CANDIDATES: usize = 128;
pub const MAX_VALUE_HEX_LEN: usize = 1024;
pub const MAX_ADVERTISEMENT_HEX_LEN: usize = 510;
pub const MAX_LISTENER_ID_LEN: usize = 128;

pub const ERROR_RELAY_NOT_CONFIGURED: &str = "BLE_RELAY_NOT_CONFIGURED";
pub const ERROR_RELAY_UNAVAILABLE: &str = "BLE_RELAY_UNAVAILABLE";
pub const ERROR_RELAY_BUSY: &str = "BLE_RELAY_BUSY";
pub const ERROR_BUSY: &str = "BLE_BUSY";
pub const ERROR_SCAN_LIMIT: &str = "BLE_SCAN_LIMIT";
pub const ERROR_CANDIDATE_EXPIRED: &str = "BLE_CANDIDATE_EXPIRED";
pub const ERROR_SESSION_NOT_FOUND: &str = "BLE_SESSION_NOT_FOUND";
pub const ERROR_LIMIT: &str = "BLE_LIMIT";
pub const ERROR_TIMEOUT: &str = "BLE_TIMEOUT";
pub const ERROR_LINK_LOST: &str = "BLE_LINK_LOST";
pub const ERROR_BUFFER_OVERFLOW: &str = "BLE_BUFFER_OVERFLOW";
pub const ERROR_UNSUPPORTED: &str = "BLE_UNSUPPORTED";
pub const ERROR_VALUE_TOO_LONG: &str = "BLE_VALUE_TOO_LONG";
pub const ERROR_OPERATION_FAILED: &str = "BLE_OPERATION_FAILED";
pub const ERROR_PROTOCOL_ERROR: &str = "BLE_PROTOCOL_ERROR";
pub const ERROR_INVALID_INPUT: &str = "INVALID_INPUT";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleDiscoveryFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer_id: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_data_uuid: Option<String>,
}

impl BleDiscoveryFilter {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.service.is_none()
            && self.manufacturer_id.is_none()
            && self.service_data_uuid.is_none()
        {
            return Err("BLE discovery filter must specify at least one predicate");
        }
        if let Some(uuid) = &self.service {
            require_uuid(uuid, "Invalid BLE service UUID")?;
        }
        if let Some(uuid) = &self.service_data_uuid {
            require_uuid(uuid, "Invalid BLE serviceDataUuid")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleScanRequest {
    pub filters: Vec<BleDiscoveryFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl BleScanRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.filters.is_empty() || self.filters.len() > MAX_FILTERS {
            return Err("BLE scan requires 1..=8 discovery filters");
        }
        for filter in &self.filters {
            filter.validate()?;
        }
        require_positive_timeout(self.timeout_ms)?;
        Ok(())
    }

    pub fn effective_timeout_ms(&self) -> u64 {
        self.timeout_ms
            .unwrap_or(DEFAULT_SCAN_TIMEOUT_MS)
            .clamp(MIN_SCAN_TIMEOUT_MS, MAX_SCAN_TIMEOUT_MS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleScanCandidate {
    pub candidate_ref: String,
    pub relay_node_id: String,
    pub rssi: i16,
    #[serde(default)]
    pub services: Vec<String>,
    #[serde(default)]
    pub service_data: BTreeMap<String, String>,
    #[serde(default)]
    pub manufacturer_data: BTreeMap<u16, String>,
}

impl BleScanCandidate {
    pub fn validate(&self) -> Result<(), &'static str> {
        require_uuid(&self.candidate_ref, "Invalid BLE candidateRef")?;
        if self.relay_node_id.trim().is_empty() || self.relay_node_id.len() > 256 {
            return Err("Invalid BLE relayNodeId");
        }
        if !(-127..=20).contains(&self.rssi) {
            return Err("Invalid BLE RSSI");
        }
        if self.services.len() > 16
            || self.service_data.len() > 8
            || self.manufacturer_data.len() > 8
        {
            return Err("BLE candidate advertisement exceeds capacity");
        }
        for service in &self.services {
            require_uuid(service, "Invalid BLE advertised service UUID")?;
        }
        for (uuid, value) in &self.service_data {
            require_uuid(uuid, "Invalid BLE serviceData UUID")?;
            require_hex(value, MAX_ADVERTISEMENT_HEX_LEN, "Invalid BLE serviceData hex")?;
        }
        for value in self.manufacturer_data.values() {
            require_hex(
                value,
                MAX_ADVERTISEMENT_HEX_LEN,
                "Invalid BLE manufacturerData hex",
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleRelayProblem {
    pub relay_id: String,
    pub code: String,
    pub message: String,
}

impl BleRelayProblem {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.code.trim().is_empty() || self.message.trim().is_empty() {
            return Err("BLE relay problem requires non-empty code and message");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleScanResponse {
    pub candidates: Vec<BleScanCandidate>,
    #[serde(default)]
    pub problems: Vec<BleRelayProblem>,
    pub expires_in_ms: u64,
}

impl BleScanResponse {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.candidates.len() > MAX_CANDIDATES {
            return Err("BLE scan response exceeds candidate capacity");
        }
        if self.expires_in_ms == 0 {
            return Err("BLE scan expiresInMs must be positive");
        }
        for candidate in &self.candidates {
            candidate.validate()?;
        }
        for problem in &self.problems {
            problem.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleOpenRequest {
    pub candidate_ref: String,
    pub listener_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl BleOpenRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        require_uuid(&self.candidate_ref, "Invalid BLE candidateRef")?;
        require_listener_id(&self.listener_id)?;
        require_positive_timeout(self.timeout_ms)?;
        Ok(())
    }

    pub fn effective_timeout_ms(&self) -> u64 {
        self.timeout_ms
            .unwrap_or(DEFAULT_OPEN_TIMEOUT_MS)
            .clamp(MIN_OPEN_TIMEOUT_MS, MAX_OPEN_TIMEOUT_MS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleOpenResponse {
    pub session_id: String,
    pub listener_id: String,
    pub max_write_bytes: usize,
}

impl BleOpenResponse {
    pub fn validate(&self) -> Result<(), &'static str> {
        require_uuid(&self.session_id, "Invalid BLE sessionId")?;
        require_listener_id(&self.listener_id)?;
        if !(20..=512).contains(&self.max_write_bytes) {
            return Err("BLE maxWriteBytes must be in 20..=512");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleAttribute {
    pub service: String,
    pub characteristic: String,
}

impl BleAttribute {
    pub fn validate(&self) -> Result<(), &'static str> {
        require_uuid(&self.service, "Invalid BLE attribute service UUID")?;
        require_uuid(
            &self.characteristic,
            "Invalid BLE attribute characteristic UUID",
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BleWriteMode {
    WithResponse,
    WithoutResponse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum BleOperation {
    Discover,
    Read {
        attribute: BleAttribute,
    },
    Write {
        attribute: BleAttribute,
        value: String,
        mode: BleWriteMode,
    },
    Subscribe {
        attribute: BleAttribute,
    },
    Unsubscribe {
        attribute: BleAttribute,
    },
}

impl BleOperation {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Discover => Ok(()),
            Self::Read { attribute }
            | Self::Subscribe { attribute }
            | Self::Unsubscribe { attribute } => attribute.validate(),
            Self::Write {
                attribute, value, ..
            } => {
                attribute.validate()?;
                require_hex(value, MAX_VALUE_HEX_LEN, "Invalid BLE write value hex")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleOpRequest {
    pub session_id: String,
    pub operation: BleOperation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl BleOpRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        require_uuid(&self.session_id, "Invalid BLE sessionId")?;
        require_positive_timeout(self.timeout_ms)?;
        self.operation.validate()
    }

    pub fn effective_timeout_ms(&self) -> u64 {
        self.timeout_ms
            .unwrap_or(DEFAULT_OP_TIMEOUT_MS)
            .clamp(MIN_OP_TIMEOUT_MS, MAX_OP_TIMEOUT_MS)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleOpResponse {
    pub result: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleCloseRequest {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl BleCloseRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        require_uuid(&self.session_id, "Invalid BLE sessionId")?;
        require_positive_timeout(self.timeout_ms)
    }

    pub fn effective_timeout_ms(&self) -> u64 {
        self.timeout_ms
            .unwrap_or(DEFAULT_CLOSE_TIMEOUT_MS)
            .clamp(MIN_CLOSE_TIMEOUT_MS, MAX_CLOSE_TIMEOUT_MS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BleCloseResponse {
    pub released: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BleEvent {
    #[serde(rename_all = "camelCase")]
    Value {
        session_id: String,
        listener_id: String,
        attribute: BleAttribute,
        value: String,
    },
    #[serde(rename_all = "camelCase")]
    Closed {
        session_id: String,
        listener_id: String,
        code: String,
        message: String,
    },
}

impl BleEvent {
    pub fn listener_id(&self) -> &str {
        match self {
            Self::Value { listener_id, .. } | Self::Closed { listener_id, .. } => listener_id,
        }
    }

    pub fn session_id(&self) -> &str {
        match self {
            Self::Value { session_id, .. } | Self::Closed { session_id, .. } => session_id,
        }
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Value {
                session_id,
                listener_id,
                attribute,
                value,
            } => {
                require_uuid(session_id, "Invalid BLE sessionId")?;
                require_listener_id(listener_id)?;
                attribute.validate()?;
                require_hex(value, MAX_VALUE_HEX_LEN, "Invalid BLE event value hex")
            }
            Self::Closed {
                session_id,
                listener_id,
                code,
                message,
            } => {
                require_uuid(session_id, "Invalid BLE sessionId")?;
                require_listener_id(listener_id)?;
                if code.trim().is_empty() || message.trim().is_empty() {
                    return Err("BLE closed event requires non-empty code and message");
                }
                Ok(())
            }
        }
    }
}

fn require_positive_timeout(value: Option<u64>) -> Result<(), &'static str> {
    if value == Some(0) {
        return Err("BLE timeoutMs must be >= 1 when provided");
    }
    Ok(())
}

fn require_listener_id(value: &str) -> Result<(), &'static str> {
    if value.is_empty()
        || value.len() > MAX_LISTENER_ID_LEN
        || !value.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err("BLE listenerId must be 1..=128 printable ASCII non-whitespace bytes");
    }
    Ok(())
}

fn require_uuid(value: &str, message: &'static str) -> Result<(), &'static str> {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return Err(message);
    }
    for (idx, b) in bytes.iter().enumerate() {
        let is_dash = matches!(idx, 8 | 13 | 18 | 23);
        if is_dash {
            if *b != b'-' {
                return Err(message);
            }
        } else if !matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F') {
            return Err(message);
        }
    }
    Ok(())
}

fn require_hex(value: &str, max_len: usize, message: &'static str) -> Result<(), &'static str> {
    if value.len() > max_len || value.len() % 2 != 0 {
        return Err(message);
    }
    if !value
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F'))
    {
        return Err(message);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{RuntimeRequest, RuntimeResponse, V1};
    use serde_json::Value;

    #[test]
    fn conformance_fixture_matches_schema_manifest_and_wire_types() {
        let manifest: Value =
            serde_json::from_str(include_str!("../../manifest/core.v1.json")).unwrap();
        let node_ble = &manifest["protocols"]["nodeBle"];
        assert_eq!(node_ble["scanTarget"], SCAN_TARGET);
        assert_eq!(node_ble["openTarget"], OPEN_TARGET);
        assert_eq!(node_ble["opTarget"], OP_TARGET);
        assert_eq!(node_ble["closeTarget"], CLOSE_TARGET);
        assert_eq!(node_ble["eventTarget"], EVENT_TARGET);

        let schema: Value =
            serde_json::from_str(include_str!("../../schema/node-ble.v1.schema.json")).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();

        let fixture: Value =
            serde_json::from_str(include_str!("../../fixtures/node-ble.conformance.json")).unwrap();
        assert!(
            validator.is_valid(&fixture),
            "fixture failed schema validation: {:?}",
            validator
                .iter_errors(&fixture)
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
        );

        let scan_req: RuntimeRequest<BleScanRequest> =
            serde_json::from_value(fixture["scanRequest"].clone()).unwrap();
        assert_eq!(scan_req.version, V1);
        scan_req.payload.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&scan_req).unwrap(),
            fixture["scanRequest"]
        );

        let scan_resp: RuntimeResponse =
            serde_json::from_value(fixture["scanResponse"].clone()).unwrap();
        assert_eq!(scan_resp.version, V1);
        if let crate::node::OperationResult::Success {
            data: Some(data), ..
        } = &scan_resp.result
        {
            let parsed: BleScanResponse = serde_json::from_value(data.clone()).unwrap();
            parsed.validate().unwrap();
            assert_eq!(serde_json::to_value(&parsed).unwrap(), *data);
        } else {
            panic!("expected success scanResponse");
        }

        let open_req: RuntimeRequest<BleOpenRequest> =
            serde_json::from_value(fixture["openRequest"].clone()).unwrap();
        open_req.payload.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&open_req).unwrap(),
            fixture["openRequest"]
        );

        let open_resp: BleOpenResponse =
            serde_json::from_value(fixture["openResponse"]["result"]["data"].clone()).unwrap();
        open_resp.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&open_resp).unwrap(),
            fixture["openResponse"]["result"]["data"]
        );

        for op_entry in fixture["opRequests"].as_array().unwrap() {
            let op_req: RuntimeRequest<BleOpRequest> =
                serde_json::from_value(op_entry.clone()).unwrap();
            op_req.payload.validate().unwrap();
            assert_eq!(serde_json::to_value(&op_req).unwrap(), *op_entry);
        }

        let op_resp: BleOpResponse =
            serde_json::from_value(fixture["opResponse"]["result"]["data"].clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&op_resp).unwrap(),
            fixture["opResponse"]["result"]["data"]
        );

        let close_req: RuntimeRequest<BleCloseRequest> =
            serde_json::from_value(fixture["closeRequest"].clone()).unwrap();
        close_req.payload.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&close_req).unwrap(),
            fixture["closeRequest"]
        );

        let close_resp: BleCloseResponse =
            serde_json::from_value(fixture["closeResponse"]["result"]["data"].clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&close_resp).unwrap(),
            fixture["closeResponse"]["result"]["data"]
        );

        for event_entry in fixture["events"].as_array().unwrap() {
            let event_req: RuntimeRequest<BleEvent> =
                serde_json::from_value(event_entry.clone()).unwrap();
            event_req.payload.validate().unwrap();
            assert_eq!(serde_json::to_value(&event_req).unwrap(), *event_entry);
        }
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        assert!(BleDiscoveryFilter {
            service: None,
            manufacturer_id: None,
            service_data_uuid: None,
        }
        .validate()
        .is_err());
        assert!(BleScanRequest {
            filters: vec![],
            timeout_ms: None,
        }
        .validate()
        .is_err());
        assert!(BleOpenResponse {
            session_id: "11111111-1111-4111-8111-111111111111".into(),
            listener_id: "l1".into(),
            max_write_bytes: 19,
        }
        .validate()
        .is_err());
        assert!(BleOperation::Write {
            attribute: BleAttribute {
                service: "0000fff6-0000-1000-8000-00805f9b34fb".into(),
                characteristic: "18ee2ef5-263d-4559-959f-4f9c429f9d11".into(),
            },
            value: "abc".into(),
            mode: BleWriteMode::WithResponse,
        }
        .validate()
        .is_err());
        assert!(BleScanRequest {
            filters: vec![BleDiscoveryFilter {
                service: None,
                manufacturer_id: None,
                service_data_uuid: Some("0000fff6-0000-1000-8000-00805f9b34fb".into()),
            }],
            timeout_ms: Some(0),
        }
        .validate()
        .is_err());
        assert!(BleOpenRequest {
            candidate_ref: "11111111-1111-4111-8111-111111111111".into(),
            listener_id: "l1".into(),
            timeout_ms: Some(0),
        }
        .validate()
        .is_err());
        assert!(BleOpRequest {
            session_id: "11111111-1111-4111-8111-111111111111".into(),
            operation: BleOperation::Discover,
            timeout_ms: Some(0),
        }
        .validate()
        .is_err());
        assert!(BleCloseRequest {
            session_id: "11111111-1111-4111-8111-111111111111".into(),
            timeout_ms: Some(0),
        }
        .validate()
        .is_err());
        let ev = BleEvent::Closed {
            session_id: "11111111-1111-4111-8111-111111111111".into(),
            listener_id: "l1".into(),
            code: ERROR_BUSY.into(),
            message: "busy".into(),
        };
        assert_eq!(ev.listener_id(), "l1");
        assert_eq!(ev.session_id(), "11111111-1111-4111-8111-111111111111");
        assert!(BleOpenRequest {
            candidate_ref: "11111111-1111-4111-8111-111111111111".into(),
            listener_id: " ".into(),
            timeout_ms: None,
        }
        .validate()
        .is_err());
        assert!(BleOpenRequest {
            candidate_ref: "11111111-1111-4111-8111-111111111111".into(),
            listener_id: "é".repeat(64),
            timeout_ms: None,
        }
        .validate()
        .is_err());
        assert!(BleOpenRequest {
            candidate_ref: "11111111-1111-4111-8111-111111111111".into(),
            listener_id: "a".repeat(128),
            timeout_ms: None,
        }
        .validate()
        .is_ok());
    }
}
