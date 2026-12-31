//! A fake platform and a fake pod/Host built on the protocomm device side.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_facade_api::pod::{
    AdapterState, AdapterStatus, AuthorizationSpace, BleAdvertisement, DeviceKind,
    BLE_FLAG_COMMISSIONABLE, BLE_FLAG_WIFI_CONFIGURED, BLE_KIND_HOST, BLE_KIND_POD,
};
use async_trait::async_trait;
use ble_commission::{
    Account, Advertisement, Central, Cloud, CloudEndpoints, CloudError, CloudResponse,
    Commissioning, EventSink, LanAdvertisement, LanDiscovery, Link, LinkError, Platform, Radio,
};
use core_api::ErrorResponse;
use prost::Message;
use protocomm::proto::{self, Status};
use protocomm::{SessionError, SessionResponder};
use serde_json::{json, Value};

pub fn pod_identity() -> app_facade_api::pod::PodIdentity {
    use sha2::{Digest, Sha256};
    static IDENTITY: std::sync::OnceLock<app_facade_api::pod::PodIdentity> =
        std::sync::OnceLock::new();
    IDENTITY
        .get_or_init(|| {
            let key = host_protocol::signatures::new_key();
            let public = host_protocol::signatures::public_key(key.verifying_key());
            let fingerprint = hex::encode(Sha256::digest(
                key.verifying_key().to_sec1_point(false).as_bytes(),
            ));
            app_facade_api::pod::PodIdentity {
                key_id: host_protocol::signatures::key_id(key.verifying_key()),
                alg: "ES256".into(),
                x: public.x,
                y: public.y,
                fingerprint,
            }
        })
        .clone()
}

pub const CODE: &str = "042137";
pub const CLAIM_TOKEN: &str = "q3hX0v2c1mJb9yQe7tL4nK8sP5wR6uA0zD1fG2hI3jM";

pub type Journal = Arc<Mutex<Vec<String>>>;

fn note(journal: &Journal, entry: impl Into<String>) {
    journal.lock().unwrap().push(entry.into());
}

/// Same arithmetic as the core's clock, so both agree under paused time.
pub struct Clock {
    base_ms: i64,
    start: tokio::time::Instant,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            base_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64,
            start: tokio::time::Instant::now(),
        }
    }

    pub fn now_ms(&self) -> i64 {
        self.base_ms + self.start.elapsed().as_millis() as i64
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Join {
    Connected(&'static str),
    Failed(proto::WifiConnectFailedReason),
    HubUnverified,
    Never,
}

#[derive(Clone, Debug)]
pub enum Activation {
    Commissioned { after_polls: u32 },
    Failed(&'static str),
    Never,
}

pub struct Script {
    pub kind: DeviceKind,
    pub code: &'static str,
    pub wifi_configured: bool,
    pub onboarding_required: bool,
    pub host_mode: core_api::host::access::HostMode,
    pub network_online: bool,
    pub kept_wifi: Join,
    pub kept_wifi_connecting_polls: u32,
    pub join: Join,
    pub join_connecting_polls: u32,
    pub reject_wifi_apply: bool,
    pub wifi_save_pending_polls: u32,
    pub activation: Activation,
    pub deliver_ok: bool,
    /// Drops the link right after handling this op (`deliver`, `status`...).
    pub drop_after_op: Option<&'static str>,
    pub drop_once: bool,
    pub lock_after_rejections: Option<u32>,
    pub claim_token: Option<&'static str>,
    pub refuse_host_finish: bool,
    /// Host-style paging: at most this many scan results per page.
    pub scan_page_cap: Option<usize>,
    /// Inside a Wi-Fi change window, with the pod code saving the new network
    /// reports (`None` saves it).
    pub reprovision: Option<Option<&'static str>>,
    pub device_id: &'static str,
    pub env: &'static str,
    pub initial_state: &'static str,
    pub initial_client_mode: Option<&'static str>,
    pub installed_mode: Option<&'static str>,
    pub product_key: Option<String>,
    pub wrong_product_binding: bool,
    pub own_product_hub: bool,
    pub replacement_hub: bool,
    pub first_hub_recovery: bool,
}

impl Script {
    pub fn pod() -> Self {
        Self {
            kind: DeviceKind::Pod,
            code: CODE,
            wifi_configured: false,
            onboarding_required: false,
            host_mode: core_api::host::access::HostMode::Admin,
            network_online: false,
            kept_wifi: Join::Connected("192.168.0.50"),
            kept_wifi_connecting_polls: 0,
            join: Join::Connected("192.168.0.50"),
            join_connecting_polls: 2,
            reject_wifi_apply: false,
            wifi_save_pending_polls: 0,
            activation: Activation::Commissioned { after_polls: 2 },
            deliver_ok: true,
            drop_after_op: None,
            drop_once: false,
            lock_after_rejections: None,
            claim_token: None,
            refuse_host_finish: false,
            scan_page_cap: None,
            reprovision: None,
            device_id: "a0b1c2d3e4f5",
            env: "prod",
            initial_state: "advertising",
            initial_client_mode: Some("user"),
            installed_mode: None,
            product_key: None,
            wrong_product_binding: false,
            own_product_hub: false,
            replacement_hub: false,
            first_hub_recovery: false,
        }
    }

    pub fn product() -> Self {
        Self {
            product_key: Some(
                host_protocol::signatures::encode_key(&host_protocol::signatures::new_key())
                    .unwrap(),
            ),
            ..Self::pod()
        }
    }
    fn product_binding(&self) -> Value {
        let Some(encoded) = &self.product_key else {
            return Value::Null;
        };
        let key = host_protocol::signatures::decode_key(encoded).unwrap();
        json!({"version":1,"env":self.env,"generation":"product-generation",
            "client":{"id":self.device_id,"keyId":pod_identity().key_id},
            "host":{"id":"product-host","keyId":host_protocol::signatures::key_id(key.verifying_key())},"space":null})
    }
    pub fn host() -> Self {
        Self {
            kind: DeviceKind::Host,
            claim_token: Some(CLAIM_TOKEN),
            onboarding_required: true,
            lock_after_rejections: Some(5),
            scan_page_cap: Some(2),
            ..Self::pod()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Sta {
    Idle,
    Kept { polls: u32 },
    Joining { polls: u32 },
    Done(Join),
}

struct DeviceState {
    responder: SessionResponder,
    sta: Sta,
    configured: Option<(String, String)>,
    pod_state: &'static str,
    client_mode: Option<String>,
    activation_polls: u32,
    wifi_save_polls: u32,
    rejections: u32,
}

pub struct FakeDevice {
    /// Simulate a device processing a request before its reply reaches the Client.
    pub response_delay: Mutex<Duration>,
    lan: AtomicBool,
    pub script: Mutex<Script>,
    pub deliveries: Mutex<Vec<Value>>,
    pub network_requests: Mutex<Vec<Value>>,
    state: Mutex<DeviceState>,
    pub connected: AtomicBool,
    pub locked: AtomicBool,
    pub connects: AtomicU32,
    pub scans: AtomicU32,
    journal: Journal,
}

impl FakeDevice {
    pub fn new(script: Script, journal: Journal) -> Arc<Self> {
        let (salt, verifier) = protocomm::srp::generate_salt_verifier("meow", script.code).unwrap();
        let sta = if script.wifi_configured {
            Sta::Kept { polls: 0 }
        } else {
            Sta::Idle
        };
        Arc::new(Self {
            response_delay: Mutex::new(Duration::ZERO),
            lan: AtomicBool::new(false),
            state: Mutex::new(DeviceState {
                responder: SessionResponder::new("meow", salt, verifier),
                sta,
                configured: None,
                pod_state: script.initial_state,
                client_mode: script.initial_client_mode.map(str::to_owned),
                activation_polls: 0,
                wifi_save_polls: 0,
                rejections: 0,
            }),
            script: Mutex::new(script),
            deliveries: Mutex::new(Vec::new()),
            network_requests: Mutex::new(Vec::new()),
            connected: AtomicBool::new(false),
            locked: AtomicBool::new(false),
            connects: AtomicU32::new(0),
            scans: AtomicU32::new(0),
            journal,
        })
    }

    pub fn drop_link(&self) {
        self.connected.store(false, Ordering::SeqCst);
    }

    fn version(&self) -> Value {
        let script = self.script.lock().unwrap();
        let cap = match script.kind {
            DeviceKind::Pod => "pod",
            DeviceKind::Host => "host",
        };
        let mut app = json!({ "ver": "1", "cap": [cap] });
        if self.locked.load(Ordering::SeqCst) {
            match script.kind {
                DeviceKind::Pod => app["locked"] = json!(true),
                DeviceKind::Host => app["lockedForMs"] = json!(30_000),
            }
        }
        json!({
            "prov": { "ver": "v1.1", "sec_ver": 2, "sec_patch_ver": 1, "cap": ["wifi_scan"] },
            "meow": app,
        })
    }

    fn session(&self, request: &[u8]) -> Result<Vec<u8>, LinkError> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(LinkError::Rejected("locked".into()));
        }
        let mut state = self.state.lock().unwrap();
        match state.responder.handle(request) {
            Ok(response) => Ok(response),
            Err(SessionError::ProofRejected) => {
                state.rejections += 1;
                note(&self.journal, "device:rejected");
                let limit = self.script.lock().unwrap().lock_after_rejections;
                if limit.is_some_and(|limit| state.rejections >= limit) {
                    self.locked.store(true, Ordering::SeqCst);
                }
                Err(LinkError::Rejected("proof".into()))
            }
            Err(error) => Err(LinkError::Rejected(error.to_string())),
        }
    }

    fn scan(&self, request: &[u8]) -> Vec<u8> {
        use proto::wifi_scan_payload::Payload;
        let cap = self.script.lock().unwrap().scan_page_cap;
        let request = proto::WiFiScanPayload::decode(request).unwrap();
        let entry = |ssid: &str, rssi: i32, auth: proto::WifiAuthMode| proto::WiFiScanResult {
            ssid: ssid.as_bytes().to_vec(),
            channel: 6,
            rssi,
            bssid: vec![0; 6],
            auth: auth as i32,
        };
        let mut entries = vec![
            entry("home", -50, proto::WifiAuthMode::Wpa2Psk),
            entry("cafe", -70, proto::WifiAuthMode::Open),
        ];
        entries.extend((0..5).map(|index| {
            entry(
                &format!("far-{index}"),
                -80 - index,
                proto::WifiAuthMode::Wpa2Psk,
            )
        }));
        let mut status = Status::Success;
        let payload = match request.payload {
            Some(Payload::CmdScanStart(_)) => {
                self.scans.fetch_add(1, Ordering::SeqCst);
                note(&self.journal, "device:scan");
                Payload::RespScanStart(proto::RespScanStart {})
            }
            Some(Payload::CmdScanStatus(_)) => Payload::RespScanStatus(proto::RespScanStatus {
                scan_finished: true,
                result_count: entries.len() as u32,
            }),
            Some(Payload::CmdScanResult(page)) => {
                let (start, count) = (page.start_index as usize, page.count as usize);
                let entries = match cap {
                    Some(cap) => entries
                        .into_iter()
                        .skip(start)
                        .take(count.min(cap))
                        .collect(),
                    None if start + count <= entries.len() => {
                        entries.into_iter().skip(start).take(count).collect()
                    }
                    None => {
                        status = Status::InvalidArgument;
                        Vec::new()
                    }
                };
                Payload::RespScanResult(proto::RespScanResult { entries })
            }
            _ => unreachable!(),
        };
        proto::WiFiScanPayload {
            msg: 0,
            status: status as i32,
            payload: Some(payload),
        }
        .encode_to_vec()
    }

    fn sta_status(state: &mut DeviceState, script: &Script) -> proto::RespGetStatus {
        use proto::resp_get_status::State;
        let outcome = match &mut state.sta {
            Sta::Idle => None,
            Sta::Kept { polls } => {
                *polls += 1;
                (*polls > script.kept_wifi_connecting_polls).then(|| script.kept_wifi.clone())
            }
            Sta::Joining { polls } => {
                *polls += 1;
                (*polls > script.join_connecting_polls).then(|| script.join.clone())
            }
            Sta::Done(join) => Some(join.clone()),
        };
        if let Some(join) = outcome.clone() {
            state.sta = Sta::Done(join);
        }
        let (sta_state, detail) = match outcome {
            None | Some(Join::Never) => (proto::WifiStationState::Connecting, None),
            Some(Join::Connected(ip)) => (
                proto::WifiStationState::Connected,
                Some(State::Connected(proto::WifiConnectedState {
                    ip4_addr: ip.into(),
                    ..Default::default()
                })),
            ),
            Some(Join::Failed(reason)) => (
                proto::WifiStationState::ConnectionFailed,
                Some(State::FailReason(reason as i32)),
            ),
            Some(Join::HubUnverified) => {
                state.pod_state = "wifi_failed";
                (proto::WifiStationState::ConnectionFailed, None)
            }
        };
        if sta_state == proto::WifiStationState::Connected {
            state.pod_state = match script.reprovision {
                None => "wifi_connected",
                Some(None) => "commissioned",
                Some(Some(_)) => "failed",
            };
        }
        proto::RespGetStatus {
            status: Status::Success as i32,
            sta_state: sta_state as i32,
            state: detail,
        }
    }

    fn config(&self, state: &mut DeviceState, request: &[u8]) -> Vec<u8> {
        use proto::wifi_config_payload::Payload;
        let request = proto::WiFiConfigPayload::decode(request).unwrap();
        let script = self.script.lock().unwrap();
        let payload = match request.payload {
            Some(Payload::CmdGetStatus(_)) => {
                Payload::RespGetStatus(Self::sta_status(state, &script))
            }
            Some(Payload::CmdSetConfig(config)) => {
                let busy = matches!(state.sta, Sta::Done(Join::Failed(_)));
                note(&self.journal, "device:set_config");
                state.configured = Some((
                    String::from_utf8(config.ssid).unwrap(),
                    String::from_utf8(config.passphrase).unwrap(),
                ));
                Payload::RespSetConfig(proto::RespSetConfig {
                    status: if busy {
                        Status::InternalError as i32
                    } else {
                        Status::Success as i32
                    },
                })
            }
            _ => {
                note(&self.journal, "device:apply");
                if !script.reject_wifi_apply {
                    state.sta = Sta::Joining { polls: 0 };
                }
                Payload::RespApplyConfig(proto::RespApplyConfig {
                    status: if script.reject_wifi_apply {
                        Status::InternalError as i32
                    } else {
                        Status::Success as i32
                    },
                })
            }
        };
        proto::WiFiConfigPayload {
            msg: 0,
            payload: Some(payload),
        }
        .encode_to_vec()
    }

    fn json_endpoint(
        &self,
        state: &mut DeviceState,
        endpoint: &str,
        request: &[u8],
    ) -> (Vec<u8>, String) {
        let request: Value = serde_json::from_slice(request).unwrap_or(Value::Null);
        let op = request
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("info")
            .to_string();
        let script = self.script.lock().unwrap();
        note(&self.journal, format!("device:{endpoint}:{op}"));
        let info_state = if endpoint == "pod-info" && state.pod_state == "wifi_connected" {
            state.wifi_save_polls += 1;
            if state.wifi_save_polls <= script.wifi_save_pending_polls {
                "wifi_joining"
            } else {
                note(&self.journal, "device:wifi:saved");
                state.pod_state
            }
        } else {
            state.pod_state
        };
        let response = match (endpoint, op.as_str()) {
            ("pod-info", "networkTarget") => {
                if script.own_product_hub {
                    json!({"mode":"ownHub"})
                } else if script.first_hub_recovery {
                    json!({"mode":"firstHub","spaceId":"scope-a","tenantId":"tenant","intentId":CLAIM_TOKEN})
                } else if script.reprovision.is_none() {
                    json!({"mode":"unclaimed"})
                } else {
                    json!({"mode":"space","spaceId":"scope-a","tenantId":"tenant"})
                }
            }
            ("pod-info", "hostIdentity") => {
                let key =
                    host_protocol::signatures::decode_key(script.product_key.as_ref().unwrap())
                        .unwrap();
                let key = host_protocol::signatures::public_key(key.verifying_key());
                json!({"hostId":"product-host","publicKey":[key.x,key.y]})
            }
            ("pod-info" | "host-info", "prepareWifi") => {
                self.network_requests.lock().unwrap().push(request.clone());
                json!({"ok":true})
            }
            ("host-info", "networkTarget") => {
                if script.replacement_hub {
                    json!({"mode":"registeredHub","hubId":"hub","spaceId":"scope-a","tenantId":"tenant"})
                } else if script.own_product_hub {
                    json!({"mode":"hubRecovery","hubId":"hub","intentId":CLAIM_TOKEN,"spaceId":"scope-a","tenantId":"tenant"})
                } else if script.host_mode == core_api::host::access::HostMode::Admin {
                    json!({"mode":"user"})
                } else if script.first_hub_recovery {
                    json!({"mode":"firstHub","spaceId":"scope-a","tenantId":"tenant","intentId":CLAIM_TOKEN})
                } else if script.onboarding_required {
                    json!({"mode":"unclaimed"})
                } else {
                    json!({"mode":"space","spaceId":"scope-a","tenantId":"tenant"})
                }
            }
            ("pod-info", _) if !self.lan.load(Ordering::SeqCst) => {
                let key = pod_identity();
                serde_json::to_value(app_facade_api::pod::PodNetworkInfo {
                    protocol: 1,
                    env: script.env.into(),
                    device_id: script.device_id.into(),
                    model: "S1".into(),
                    firmware_version: "0.3.0".into(),
                    public_key: [key.x, key.y],
                    wifi_configured: script.wifi_configured && script.reprovision.is_none(),
                    state: info_state.into(),
                    dependent_host: script.product_key.is_some(),
                    client_mode: script
                        .installed_mode
                        .map(|mode| serde_json::from_value(json!(mode)).unwrap()),
                    mode: script.reprovision.map(|_| "reprovision".into()),
                    error: matches!(state.sta, Sta::Done(Join::HubUnverified)).then(|| {
                        app_facade_api::pod::PodNetworkError {
                            code: "wifi_hub_unverified".into(),
                        }
                    }),
                })
                .unwrap()
            }
            ("pod-info", _) => json!({
                "protocol": 1,
                "deviceBinding":script.product_binding(),
                "env": script.env,
                "deviceId": script.device_id,
                "podId": if matches!(state.pod_state, "activating" | "commissioned") { Some("pod-1") } else { None },
                "clientMode": if matches!(state.pod_state, "activating" | "commissioned") { state.client_mode.clone() } else { script.installed_mode.map(str::to_owned) },
                "model": "S1",
                "platform": "esp32c5",
                "firmwareVersion": "0.3.0",
                "identity": pod_identity(),
                "wifiConfigured": script.wifi_configured && script.reprovision.is_none(),
                "state": info_state,
                "error": if matches!(state.sta, Sta::Done(Join::HubUnverified)) { json!({"code":"wifi_hub_unverified"}) } else { Value::Null },
                "mode": script.reprovision.map(|_| "reprovision"),
            }),
            ("pod-credential", "prepareBinding") => {
                use host_protocol::signatures::*;
                let key = decode_key(script.product_key.as_ref().unwrap()).unwrap();
                let mut binding = script.product_binding();
                if script.wrong_product_binding {
                    binding["client"]["id"] = json!("another-client");
                }
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
                let proof = json!({"deviceBinding":binding,"status":{"hostId":"product-host","hostKeyId":key_id(key.verifying_key()),
                    "env":script.env,"mode":"spaceDep","generation":"product-generation","claim":null},
                    "hostName":"Product","hostPublicKey":public_key(key.verifying_key()),"probeId":request["request"]["probeId"],
                    "exchangeKeyHash":request["request"]["exchangeKeyHash"],"iat":now,"exp":now+300});
                json!({"proof":sign_jws(&key,core_api::host::access::CHALLENGE_TYPE,&proof).unwrap()})
            }
            ("pod-credential", "bind") => {
                use host_protocol::signatures::*;
                let key = decode_key(script.product_key.as_ref().unwrap()).unwrap();
                let proof = request["request"]["proof"].as_str().unwrap();
                let grant: Value = serde_json::from_str(proof).unwrap();
                let challenge = jws_payload_json(grant["challenge"].as_str().unwrap()).unwrap();
                let mut status = challenge["status"].clone();
                status["claim"] = json!({"kind":"space","space":{"tenantId":"tenant","spaceId":grant["spaceId"]}});
                json!({"proof":sign_jws(&key,core_api::host::access::RECEIPT_TYPE,&json!({"proof":proof,"status":status,"userId":"user-1"})).unwrap()})
            }
            ("pod-credential", "deliver") => {
                self.deliveries.lock().unwrap().push(request.clone());
                if script.deliver_ok && script.reprovision.is_none() {
                    state.pod_state = "activating";
                    state.client_mode = request["clientMode"].as_str().map(str::to_owned);
                    json!({ "ok": true, "state": "activating" })
                } else {
                    json!({ "ok": false, "state": state.pod_state, "reason": "wrong_state" })
                }
            }
            ("pod-credential", "status") => {
                if state.pod_state == "activating" {
                    state.activation_polls += 1;
                    match script.activation {
                        Activation::Commissioned { after_polls }
                            if state.activation_polls > after_polls =>
                        {
                            state.pod_state = "commissioned";
                        }
                        Activation::Failed(code) => {
                            return (
                                serde_json::to_vec(&json!({
                                    "state": "failed",
                                    "error": { "code": code, "message": "x" },
                                }))
                                .unwrap(),
                                op,
                            )
                        }
                        _ => {}
                    }
                }
                match script.reprovision {
                    Some(Some(code)) if state.pod_state == "failed" => json!({
                        "state": "failed",
                        "error": { "code": code, "message": "x" },
                    }),
                    _ => json!({ "state": state.pod_state }),
                }
            }
            ("host-info", "info") => json!({
                "protocol": 1,
                "hostId": "host-1",
                "name": "Kitchen Host",
                "firmwareVersion": "1.0.7",
                "fingerprint": "ab:cd",
                "wifiConfigured": script.wifi_configured,
                "onboardingRequired": script.onboarding_required,
                "authorizationMode": script.host_mode,
                "networkOnline": script.network_online,
                "canHostHub": true,
            }),
            ("host-info", "identity") => {
                let key = hub_identity("hub", &json!("scope-a"))["hostPublicKey"].clone();
                json!({"hostId":"host-1","publicKey":[key["x"],key["y"]]})
            }
            ("host-info", "finish") if script.refuse_host_finish => json!({"ok":false}),
            ("host-info", "finish") => match script.claim_token {
                Some(token) => json!({ "ok": true, "claimToken": token }),
                None => json!({ "ok": true }),
            },
            _ => json!({ "ok": true }),
        };
        (serde_json::to_vec(&response).unwrap(), op)
    }

    fn encrypted(&self, endpoint: &str, request: &[u8]) -> Result<Vec<u8>, LinkError> {
        let mut guard = self.state.lock().unwrap();
        let state = &mut *guard;
        let plain = state
            .responder
            .decrypt(request)
            .map_err(|error| LinkError::Rejected(error.to_string()))?;
        let mut op = String::new();
        let response = match endpoint {
            "prov-scan" => self.scan(&plain),
            "prov-config" => self.config(state, &plain),
            "prov-ctrl" => {
                note(&self.journal, "device:reset");
                state.sta = Sta::Idle;
                proto::WiFiCtrlPayload {
                    msg: proto::WiFiCtrlMsgType::TypeRespCtrlReset as i32,
                    status: Status::Success as i32,
                    payload: Some(proto::wifi_ctrl_payload::Payload::RespCtrlReset(
                        proto::RespCtrlReset {},
                    )),
                }
                .encode_to_vec()
            }
            _ => {
                let (response, handled) = self.json_endpoint(state, endpoint, &plain);
                op = handled;
                response
            }
        };
        let record = state
            .responder
            .encrypt(&response)
            .map_err(|error| LinkError::Rejected(error.to_string()))?;
        if !self.lan.load(Ordering::SeqCst) {
            assert!(
                record.len() <= 512,
                "BLE response exceeds one ATT value: {} bytes",
                record.len()
            );
        }
        drop(guard);
        let mut script = self.script.lock().unwrap();
        if script.drop_after_op == Some(op.as_str()) && !op.is_empty() {
            if script.drop_once {
                script.drop_after_op = None;
            }
            self.drop_link();
            return Err(LinkError::Disconnected("response lost".into()));
        }
        Ok(record)
    }
}

#[async_trait]
impl Link for FakeDevice {
    async fn exchange(&self, endpoint: &str, request: &[u8]) -> Result<Vec<u8>, LinkError> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        if !self.connected.load(Ordering::SeqCst) {
            return Err(LinkError::Disconnected("not connected".into()));
        }
        let response = match endpoint {
            "proto-ver" => Ok(self.version().to_string().into_bytes()),
            "prov-session" => self.session(request),
            _ => self.encrypted(endpoint, request),
        };
        let delay = *self.response_delay.lock().unwrap();
        tokio::time::sleep(delay).await;
        response
    }

    async fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    async fn disconnect(&self) {
        if self.connected.swap(false, Ordering::SeqCst) {
            note(&self.journal, "device:disconnected");
        }
    }
}

struct DeviceLink(Arc<FakeDevice>);

#[async_trait]
impl Link for DeviceLink {
    async fn exchange(&self, endpoint: &str, request: &[u8]) -> Result<Vec<u8>, LinkError> {
        self.0.exchange(endpoint, request).await
    }
    async fn is_connected(&self) -> bool {
        self.0.is_connected().await
    }
    async fn disconnect(&self) {
        self.0.disconnect().await
    }
}

#[derive(Default)]
pub struct FakeCentral {
    pub devices: Mutex<HashMap<String, Arc<FakeDevice>>>,
}

#[async_trait]
impl Central for FakeCentral {
    async fn connect(
        &self,
        peripheral_id: &str,
        _kind: DeviceKind,
    ) -> Result<Arc<dyn Link>, LinkError> {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let device = self
            .devices
            .lock()
            .unwrap()
            .get(peripheral_id)
            .cloned()
            .ok_or_else(|| LinkError::NotFound(peripheral_id.into()))?;
        device.lan.store(false, Ordering::SeqCst);
        device.state.lock().unwrap().responder.reset();
        device.connected.store(true, Ordering::SeqCst);
        device.connects.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(DeviceLink(device)))
    }
}

pub struct FakeLan {
    pub central: Arc<FakeCentral>,
    pub core: Mutex<Option<std::sync::Weak<Commissioning>>>,
    pub enabled: AtomicBool,
}
impl FakeLan {
    pub fn advertise(&self) {
        if !self.enabled.load(Ordering::SeqCst) {
            return;
        }
        if let Some(core) = self.core.lock().unwrap().as_ref().and_then(|c| c.upgrade()) {
            for (id, device) in self.central.devices.lock().unwrap().iter() {
                if device.script.lock().unwrap().kind == DeviceKind::Pod {
                    core.on_lan_advertisement(lan_advertisement(id));
                }
            }
        }
    }
}
pub fn lan_advertisement(id: &str) -> LanAdvertisement {
    LanAdvertisement {
        service_id: id.into(),
        device_id: "a0b1c2d3e4f5".into(),
        name: "Meow Pod".into(),
        model: "S1".into(),
        env: core_api::RuntimeEnv::current().as_str().into(),
        protocol: 1,
        addresses: vec!["192.168.0.50:8080".parse().unwrap()],
    }
}
#[async_trait]
impl LanDiscovery for FakeLan {
    async fn set_browsing(&self, browsing: bool) -> Result<(), String> {
        if browsing {
            self.advertise();
        }
        Ok(())
    }
    async fn connect(&self, _: std::net::SocketAddr) -> Result<Arc<dyn Link>, LinkError> {
        let id = self
            .central
            .devices
            .lock()
            .unwrap()
            .iter()
            .find(|(_, d)| d.script.lock().unwrap().kind == DeviceKind::Pod)
            .map(|(id, _)| id.clone())
            .ok_or(LinkError::NotFound("no pod".into()))?;
        let link = self.central.connect(&id, DeviceKind::Pod).await?;
        self.central
            .devices
            .lock()
            .unwrap()
            .get(&id)
            .unwrap()
            .lan
            .store(true, Ordering::SeqCst);
        Ok(link)
    }
}

#[derive(Default)]
pub struct FakeRadio {
    pub calls: Mutex<Vec<bool>>,
    pub refuse: AtomicBool,
}

#[async_trait]
impl Radio for FakeRadio {
    async fn set_scanning(&self, scanning: bool) -> Result<(), AdapterStatus> {
        self.calls.lock().unwrap().push(scanning);
        if scanning && self.refuse.load(Ordering::SeqCst) {
            return Err(AdapterStatus {
                state: AdapterState::Denied,
                message: Some("denied".into()),
            });
        }
        Ok(())
    }

    async fn open_bluetooth_settings(&self) -> bool {
        true
    }
}

#[derive(Debug, Clone)]
pub struct CloudCall {
    pub context: String,
    pub path: String,
    pub space_id: Option<String>,
    pub body: Value,
}

pub struct FakeCloud {
    pub account: Mutex<Option<Account>>,
    pub endpoints: Mutex<CloudEndpoints>,
    pub calls: Mutex<Vec<CloudCall>>,
    pub issue_delay: Mutex<Duration>,
    pub fail_issue: AtomicBool,
    pub bootstrap: AtomicBool,
    pub fail_first_hub_network: AtomicBool,
    pub switch_on_permit: AtomicBool,
    pub product_hub_key: Mutex<Option<Value>>,
    pub product_hub_host: Mutex<String>,
    pub fail_host_claim: AtomicBool,
    pub fail_hub_setup: AtomicBool,
    pub host_claim_delay: Mutex<Duration>,
    pub product_pending: AtomicBool,
    pub replaced_hub: AtomicBool,
    pub invalid_hub_key: AtomicBool,
    pub commissioning_lan: Mutex<Option<String>>,
    pub reject_selected_hub: AtomicBool,
    pub lan_selections: Mutex<Vec<Option<String>>>,
    pub space_credential_window: Mutex<Option<(String, Option<i64>)>>,
    clock: Clock,
    journal: Journal,
}

impl FakeCloud {
    pub fn new(journal: Journal) -> Self {
        Self {
            account: Mutex::new(Some(account("ctx-1"))),
            endpoints: Mutex::new(CloudEndpoints {
                api: "https://cloud.example/api/v1".into(),
                ws: "wss://cloud.example/ws".into(),
            }),
            calls: Mutex::new(Vec::new()),
            issue_delay: Mutex::new(Duration::from_millis(100)),
            fail_issue: AtomicBool::new(false),
            bootstrap: AtomicBool::new(false),
            fail_first_hub_network: AtomicBool::new(false),
            switch_on_permit: AtomicBool::new(false),
            product_hub_key: Mutex::new(None),
            product_hub_host: Mutex::new("product-host".into()),
            fail_host_claim: AtomicBool::new(false),
            fail_hub_setup: AtomicBool::new(false),
            host_claim_delay: Mutex::new(Duration::ZERO),
            product_pending: AtomicBool::new(false),
            replaced_hub: AtomicBool::new(false),
            invalid_hub_key: AtomicBool::new(false),
            commissioning_lan: Mutex::new(Some("lan-1".into())),
            reject_selected_hub: AtomicBool::new(false),
            lan_selections: Mutex::new(Vec::new()),
            space_credential_window: Mutex::new(None),
            clock: Clock::new(),
            journal,
        }
    }

    fn identity(&self, hub_id: &str, space: &Value) -> Value {
        let mut identity = hub_identity(hub_id, space);
        if let Some(key) = self.product_hub_key.lock().unwrap().as_ref() {
            identity["hostId"] = json!(*self.product_hub_host.lock().unwrap());
            identity["hostPublicKey"] = key.clone();
        }
        identity
    }

    pub fn paths(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .map(|call| call.path.clone())
            .collect()
    }

    pub fn revokes(&self) -> Vec<CloudCall> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.path == "pod/credential/revoke")
            .cloned()
            .collect()
    }
}

pub fn account(context: &str) -> Account {
    Account {
        user_id: "user-1".into(),
        user_name: "Ada".into(),
        spaces: vec![
            AuthorizationSpace {
                space_id: "scope-a".into(),
                name: "Home".into(),
                local: true,
                owner: true,
            },
            AuthorizationSpace {
                space_id: "scope-b".into(),
                name: "Cabin".into(),
                local: false,
                owner: false,
            },
        ],
        active_space_id: Some("scope-b".into()),
        context: context.into(),
    }
}

fn hub_identity(hub_id: &str, space_id: &Value) -> Value {
    use sha2::{Digest, Sha256};
    use std::sync::OnceLock;
    static IDENTITY: OnceLock<Value> = OnceLock::new();
    let mut identity = IDENTITY
        .get_or_init(|| {
            let key = host_protocol::signatures::new_key();
            let public = host_protocol::signatures::public_key(key.verifying_key());
            let fingerprint = hex::encode(Sha256::digest(
                key.verifying_key().to_sec1_point(false).as_bytes(),
            ));
            json!({"tenantId":"tenant","keyId":host_protocol::signatures::key_id(key.verifying_key()),"algorithm":"ES256",
            "publicKeyX":public.x,"publicKeyY":public.y,"fingerprint":fingerprint,
            "hostId":"host","hostPublicKey":public})
        })
        .clone();
    identity["hubId"] = json!(hub_id);
    identity["spaceId"] = space_id.clone();
    identity
}

#[async_trait]
impl Cloud for FakeCloud {
    async fn selected_hub(&self, _: &str, _: &str) -> Result<Option<(String, String)>, CloudError> {
        if self.reject_selected_hub.load(Ordering::SeqCst) {
            return Err(CloudError::Unreachable(
                "Selected Hub is pending or unavailable".into(),
            ));
        }
        Ok((!self.bootstrap.load(Ordering::SeqCst)).then(|| ("tenant".into(), "hub".into())))
    }
    async fn product_hub_selection(
        &self,
        context: &str,
        space: &str,
        host: &str,
    ) -> Result<Option<(String, String)>, CloudError> {
        if !self.bootstrap.load(Ordering::SeqCst)
            && (host != *self.product_hub_host.lock().unwrap()
                || self.product_hub_key.lock().unwrap().is_none())
        {
            return Err(CloudError::Unreachable("Another Host owns this Hub".into()));
        }
        if self.product_pending.load(Ordering::SeqCst) {
            return Ok(None);
        }
        self.selected_hub(context, space).await
    }
    async fn commissioning_lan(
        &self,
        _: &str,
        selected: Option<&str>,
        _: Option<(&str, &str)>,
        _: Option<std::net::SocketAddr>,
    ) -> Result<String, CloudError> {
        self.lan_selections
            .lock()
            .unwrap()
            .push(selected.map(str::to_owned));
        self.commissioning_lan
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| CloudError::Unreachable("Hub is unreachable".into()))
    }
    async fn account(&self) -> Option<Account> {
        self.account.lock().unwrap().clone()
    }

    async fn post_json(
        &self,
        account_context: &str,
        path: &str,
        space_id: Option<&str>,
        body: &str,
    ) -> Result<CloudResponse, CloudError> {
        self.calls.lock().unwrap().push(CloudCall {
            context: account_context.into(),
            path: path.into(),
            space_id: space_id.map(str::to_string),
            body: serde_json::from_str(body).unwrap(),
        });
        note(&self.journal, format!("cloud:{path}"));
        let body = match path {
            "hub/identity/get" => {
                let request: Value = serde_json::from_str(body).unwrap();
                let mut identity = self.identity("hub", &request["spaceId"]);
                if self.invalid_hub_key.load(Ordering::SeqCst) {
                    identity["fingerprint"] = json!("invalid");
                }
                identity
            }
            "/host/first-hub/begin" | "/host/first-hub/recovery/prepare" => {
                let request: Value = serde_json::from_str(body).unwrap();
                if self.fail_first_hub_network.load(Ordering::SeqCst) {
                    return Ok(CloudResponse {
                        status: 409,
                        body: json!({"error":"INTENT_ENDED"}).to_string(),
                    });
                }
                let mut reply = json!({"intentId":CLAIM_TOKEN,"space":{"tenantId":"tenant","spaceId":request["spaceId"]}});
                if path.ends_with("/prepare") {
                    if self.switch_on_permit.load(Ordering::SeqCst) {
                        *self.account.lock().unwrap() = Some(account("ctx-2"));
                    }
                    reply["authorizationId"] = json!(CLAIM_TOKEN);
                    if let Some(id) = request.get("hubId") {
                        reply["hubId"] = id.clone();
                    }
                    if let Some(host) = request.get("host") {
                        assert_eq!(host["hostId"], "host-1");
                        assert!(request.get("intentId").is_none());
                        reply.as_object_mut().unwrap().remove("intentId");
                        for key in ["hostKeyId", "hubId", "remoteHubKeyId"] {
                            reply[key] = host[key].clone();
                        }
                    }
                }
                reply
            }
            "/host/authorizations/claim" => json!({"claimId":"product-claim","proof":body}),
            "/host/authorizations/commit-claim" => json!({"ok":true}),
            "pod/space/credential/issue" => json!({
                "credentialState": self.space_credential_window.lock().unwrap().as_ref().map(|w| w.0.clone()).unwrap_or("pending".into()), "credentialId":"space-credential", "appClientId":"a:space-device", "jwtToken":"space-jwt",
                "activateBefore": self.space_credential_window.lock().unwrap().as_ref().map(|w| w.1).unwrap_or(Some(self.clock.now_ms()+600_000)),
                "hubIdentity":self.identity(if self.replaced_hub.load(Ordering::SeqCst) { "other-hub" } else { "hub" }, &json!(space_id.unwrap()))
            }),
            "pod/login/approve" => {
                let delay = *self.issue_delay.lock().unwrap();
                tokio::time::sleep(delay).await;
                if self.fail_issue.load(Ordering::SeqCst) {
                    json!({ "error": "NOT_FOUND", "message": "no such Space" })
                } else {
                    json!({
                        "podId": "pod-1",
                        "loginGrant": "login-approval-1",
                        "activateBefore": self.clock.now_ms() + 600_000,
                    })
                }
            }
            _ => json!({}),
        };
        Ok(CloudResponse {
            status: 200,
            body: body.to_string(),
        })
    }

    async fn claim_paired_host(
        &self,
        context: &str,
        host: &str,
        key: &str,
        token: &str,
        space: Option<&str>,
    ) -> Result<(), CloudError> {
        assert_eq!(context, "ctx-1");
        assert_eq!(host, "host-1");
        assert_eq!(
            serde_json::from_str::<Value>(key).unwrap(),
            hub_identity("hub", &json!("scope-a"))["hostPublicKey"]
        );
        assert_eq!(token, CLAIM_TOKEN);
        assert!(space.is_none() || space == Some("scope-a"));
        note(&self.journal, "host:claim");
        // The desktop claim admission refuses an in-flight Hub operation.
        if self.product_pending.load(Ordering::SeqCst) {
            return Err(CloudError::Unreachable(
                "Hub setup is already pending".into(),
            ));
        }
        let delay = *self.host_claim_delay.lock().unwrap();
        tokio::time::sleep(delay).await;
        if self
            .account
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|a| a.context != context)
        {
            return Err(CloudError::AccountChanged);
        }
        if self.fail_host_claim.load(Ordering::SeqCst) {
            return Err(CloudError::Unreachable("claim unavailable".into()));
        }
        note(&self.journal, "host:claimed");
        Ok(())
    }

    async fn setup_product_hub(
        &self,
        context: &str,
        scope: &str,
        host: &str,
        key: &str,
    ) -> Result<(), CloudError> {
        assert_eq!(context, "ctx-1");
        assert!(["product-host", "host-1"].contains(&host));
        if self.fail_hub_setup.load(Ordering::SeqCst) {
            *self.product_hub_host.lock().unwrap() = host.into();
            self.product_pending.store(true, Ordering::SeqCst);
            return Err(CloudError::Unreachable("Hub setup unavailable".into()));
        }
        *self.product_hub_host.lock().unwrap() = host.into();
        *self.product_hub_key.lock().unwrap() = Some(serde_json::from_str(key).unwrap());
        self.bootstrap.store(false, Ordering::SeqCst);
        self.product_pending.store(false, Ordering::SeqCst);
        note(&self.journal, "product:hub-ready");
        // A CREATING Space stays out of the account until explicit activation.
        let mut account = self.account.lock().unwrap();
        let spaces = &mut account.as_mut().unwrap().spaces;
        if let Some(space) = spaces.iter_mut().find(|s| s.space_id == scope) {
            space.local = true;
        } else {
            assert!(spaces.is_empty());
        }
        Ok(())
    }

    async fn client_id(&self) -> Option<String> {
        Some("client-1".into())
    }

    async fn cloud_endpoints(&self) -> CloudEndpoints {
        self.endpoints.lock().unwrap().clone()
    }
}

pub struct FakeSink {
    pub events: Mutex<Vec<(String, Value)>>,
    journal: Journal,
}

impl FakeSink {
    pub fn new(journal: Journal) -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            journal,
        }
    }
}

impl EventSink for FakeSink {
    fn publish(&self, target: &str, payload: &str) {
        let value: Value = serde_json::from_str(payload).unwrap();
        if let Some(state) = value.get("state").and_then(Value::as_str) {
            note(&self.journal, format!("event:{state}"));
        }
        self.events
            .lock()
            .unwrap()
            .push((target.to_string(), value));
    }
}

pub struct Harness {
    pub core: Arc<Commissioning>,
    pub lan: Arc<FakeLan>,
    pub radio: Arc<FakeRadio>,
    pub central: Arc<FakeCentral>,
    pub cloud: Arc<FakeCloud>,
    pub sink: Arc<FakeSink>,
    pub journal: Journal,
}

pub fn ready() -> AdapterStatus {
    AdapterStatus {
        state: AdapterState::Ready,
        message: None,
    }
}

impl Harness {
    pub fn new() -> Self {
        let journal: Journal = Arc::default();
        let radio = Arc::new(FakeRadio::default());
        let central = Arc::new(FakeCentral::default());
        let cloud = Arc::new(FakeCloud::new(journal.clone()));
        let sink = Arc::new(FakeSink::new(journal.clone()));
        let lan = Arc::new(FakeLan {
            central: central.clone(),
            core: Mutex::new(None),
            enabled: AtomicBool::new(true),
        });
        let platform = Platform {
            lan: lan.clone(),
            radio: radio.clone(),
            central: central.clone(),
            cloud: cloud.clone(),
            events: sink.clone(),
        };
        let core = Arc::new(Commissioning::new(
            platform,
            tokio::runtime::Handle::current(),
        ));
        *lan.core.lock().unwrap() = Some(Arc::downgrade(&core));
        core.on_adapter_state(ready());
        Self {
            core,
            lan,
            radio,
            central,
            cloud,
            sink,
            journal,
        }
    }

    pub async fn with_discovery(transport: &str) -> Self {
        let harness = Self::new();
        harness
            .ok(
                "/local/pod/discovery/start",
                json!({"transport": transport}),
            )
            .await;
        tokio::time::sleep(Duration::from_millis(1)).await;
        harness
    }

    pub fn add_device(&self, id: &str, script: Script) -> Arc<FakeDevice> {
        let kind = script.kind;
        let wifi_configured = script.wifi_configured;
        let device = FakeDevice::new(script, self.journal.clone());
        self.central
            .devices
            .lock()
            .unwrap()
            .insert(id.to_string(), device.clone());
        self.core
            .on_advertisement(advertisement(id, kind, wifi_configured));
        device
    }

    pub fn advertise(&self, id: &str, kind: DeviceKind, flags: u8, rssi: i16) {
        self.core
            .on_advertisement(advertisement_with(id, kind, flags, rssi));
    }

    pub async fn call(&self, target: &str, body: Value) -> Result<Value, ErrorResponse> {
        self.core
            .handle(target, &body.to_string())
            .await
            .map(|response| serde_json::from_str(&response).unwrap())
    }

    pub async fn ok(&self, target: &str, body: Value) -> Value {
        match self.call(target, body).await {
            Ok(value) => value,
            Err(error) => panic!("{target} failed: {error:?}"),
        }
    }

    pub async fn reason(&self, target: &str, body: Value) -> String {
        match self.call(target, body).await {
            Ok(value) => panic!("{target} unexpectedly succeeded: {value}"),
            Err(error) => error
                .details
                .and_then(|details| details["reason"].as_str().map(str::to_string))
                .unwrap_or(error.error),
        }
    }

    /// Polls the core-owned session until `done`.
    pub async fn wait(&self, kind: DeviceKind, done: impl Fn(&Value) -> bool) -> Value {
        let status = match kind {
            DeviceKind::Pod => "/local/pod/commission/status",
            DeviceKind::Host => "/local/host/provision/status",
        };
        for _ in 0..20_000 {
            let session = self.ok(status, json!({})).await["session"].clone();
            if done(&session) {
                return session;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        panic!("session never reached the expected state");
    }

    pub async fn wait_state(&self, kind: DeviceKind, state: &str) -> Value {
        self.wait(kind, |session| session["state"] == state).await
    }

    /// Waits for a snapshot delivered to the platform event sink. Session status
    /// can advance before the asynchronous event pump publishes that snapshot.
    pub async fn wait_event(&self, target: &str, done: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..20_000 {
            if let Some(event) = self.events(target).into_iter().find(|event| done(event)) {
                return event;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        panic!("{target} never delivered the expected event");
    }

    pub fn journal(&self) -> Vec<String> {
        self.journal.lock().unwrap().clone()
    }

    pub fn position(&self, entry: &str) -> usize {
        self.journal()
            .iter()
            .position(|item| item == entry)
            .unwrap_or_else(|| panic!("{entry} not in {:?}", self.journal()))
    }

    pub fn events(&self, target: &str) -> Vec<Value> {
        self.sink
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|(event, _)| event == target)
            .map(|(_, value)| value.clone())
            .collect()
    }
}

pub fn advertisement(id: &str, kind: DeviceKind, wifi_configured: bool) -> Advertisement {
    let mut flags = BLE_FLAG_COMMISSIONABLE;
    if wifi_configured {
        flags |= BLE_FLAG_WIFI_CONFIGURED;
    }
    advertisement_with(id, kind, flags, -55)
}

pub fn advertisement_with(id: &str, kind: DeviceKind, flags: u8, rssi: i16) -> Advertisement {
    let (kind, name) = match kind {
        DeviceKind::Pod => (BLE_KIND_POD, "MeowPod S1"),
        DeviceKind::Host => (BLE_KIND_HOST, "Kitchen Host"),
    };
    Advertisement {
        peripheral_id: id.into(),
        local_name: Some(name.into()),
        manufacturer_data: Some(
            BleAdvertisement {
                kind,
                flags,
                short_id: [0xA1, 0xB2, 0xC3, 0xD4],
            }
            .encode()
            .to_vec(),
        ),
        service_uuids: vec![app_facade_api::pod::BLE_SERVICE_UUID.into()],
        rssi: Some(rssi),
    }
}

pub fn session_id(session: &Value) -> String {
    session["sessionId"].as_str().unwrap().to_string()
}
