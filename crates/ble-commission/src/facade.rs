//! `/local/pod/*` and `/local/host/provision/*` request handling.
use std::sync::Arc;

use app_facade_api::host_provision::{self as host, ProvisionStatus};
use app_facade_api::pod::{
    self, AdapterState, BluetoothSettingsResponse, CommissionAuthorizeRequest,
    CommissionCodeRequest, CommissionSessionRequest, CommissionStartRequest, CommissionStatus,
    DeviceKind, DiscoveryLease, DiscoveryStartRequest, DiscoveryTransport, EmptyRequest,
    LeaseRequest, RequestErrorReason, DISCOVERY_LEASE_MS, SESSION_LIFETIME_MS,
};
use core_api::ErrorResponse;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::info;

use crate::actor::Actor;
use crate::cloud::is_loopback_url;
use crate::engine::Engine;
use crate::session::{Command, Live, Op, Phase};

/// A rejected request: the facade error code, its stable reason and a
/// developer-facing message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct RequestError {
    pub code: &'static str,
    pub reason: Option<RequestErrorReason>,
    pub message: String,
}

impl RequestError {
    pub fn rejected(reason: RequestErrorReason, message: impl Into<String>) -> Self {
        Self {
            code: "PRECONDITION_FAIL",
            reason: Some(reason),
            message: message.into(),
        }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            code: "BAD_REQUEST",
            reason: None,
            message: message.into(),
        }
    }
}

impl From<RequestError> for ErrorResponse {
    fn from(error: RequestError) -> Self {
        let response = ErrorResponse::new(error.code, error.message);
        match error.reason {
            Some(reason) => response.with_details(json!({ "reason": reason.as_str() })),
            None => response,
        }
    }
}

use RequestErrorReason as Reason;

/// True only for a valid, explicit Client Bluetooth discovery request.
pub fn requests_bluetooth_discovery(target: &str, payload: &str) -> bool {
    target == pod::DISCOVERY_START_TARGET
        && serde_json::from_str::<DiscoveryStartRequest>(payload)
            .is_ok_and(|request| request.transport == DiscoveryTransport::Ble)
}

/// Whether `target` is served by [`crate::Commissioning::handle`].
pub fn is_target(target: &str) -> bool {
    pod::LOCAL_TARGETS.contains(&target) || host::LOCAL_TARGETS.contains(&target)
}

fn parse<T: DeserializeOwned>(payload: &str) -> Result<T, RequestError> {
    let payload = if payload.trim().is_empty() {
        "{}"
    } else {
        payload
    };
    serde_json::from_str(payload).map_err(|error| RequestError::bad_request(error.to_string()))
}

fn to_json(value: &impl Serialize) -> Result<String, ErrorResponse> {
    serde_json::to_string(value).map_err(|error| ErrorResponse::new("INTERNAL", error.to_string()))
}

pub(crate) async fn dispatch(
    engine: &Arc<Engine>,
    target: &str,
    payload: &str,
) -> Result<String, ErrorResponse> {
    use DeviceKind::{Host, Pod};
    let guarded = if host::LOCAL_TARGETS.contains(&target) && target != host::PROVISION_START_TARGET
    {
        Some(Host)
    } else if pod::LOCAL_TARGETS.contains(&target)
        && target.starts_with("/local/pod/commission/")
        && target != pod::COMMISSION_START_TARGET
    {
        Some(Pod)
    } else {
        None
    };
    if let Some(kind) = guarded {
        if !engine.check_account(kind).await {
            if target == host::PROVISION_STATUS_TARGET || target == pod::COMMISSION_STATUS_TARGET {
                let _: EmptyRequest = parse(payload)?;
                return Ok(json!({"session":null}).to_string());
            }
            return Err(
                RequestError::rejected(Reason::NotSignedIn, "the setup account changed").into(),
            );
        }
    }
    let value = match target {
        pod::DISCOVERY_START_TARGET => {
            let request: DiscoveryStartRequest = parse(payload)?;
            let lease = DiscoveryLease {
                lease_id: uuid::Uuid::new_v4().to_string(),
                expires_at_ms: engine.now_ms() + DISCOVERY_LEASE_MS,
            };
            engine.discovery.lock().unwrap().leases.insert(
                lease.lease_id.clone(),
                (request.transport, lease.expires_at_ms),
            );
            engine.reconcile();
            return to_json(&lease);
        }
        pod::DISCOVERY_RENEW_TARGET => {
            let request: LeaseRequest = parse(payload)?;
            let now = engine.now_ms();
            let expires_at_ms = now + DISCOVERY_LEASE_MS;
            {
                let mut discovery = engine.discovery.lock().unwrap();
                let Some((_, expires)) = discovery
                    .leases
                    .get_mut(&request.lease_id)
                    .filter(|(_, expires)| *expires > now)
                else {
                    return Err(RequestError::rejected(
                        Reason::UnknownLease,
                        "the discovery lease expired",
                    )
                    .into());
                };
                *expires = expires_at_ms;
            }
            return to_json(&DiscoveryLease {
                lease_id: request.lease_id,
                expires_at_ms,
            });
        }
        pod::DISCOVERY_STOP_TARGET => {
            let request: LeaseRequest = parse(payload)?;
            engine
                .discovery
                .lock()
                .unwrap()
                .leases
                .remove(&request.lease_id);
            engine.reconcile();
            return to_json(&EmptyRequest {});
        }
        pod::DISCOVERY_LIST_TARGET => {
            let _: EmptyRequest = parse(payload)?;
            return to_json(&engine.discovery.lock().unwrap().snapshot());
        }
        pod::BLUETOOTH_SETTINGS_TARGET => {
            let _: EmptyRequest = parse(payload)?;
            let opened = engine.platform.radio.open_bluetooth_settings().await;
            return to_json(&BluetoothSettingsResponse { opened });
        }
        pod::COMMISSION_STATUS_TARGET => {
            let _: EmptyRequest = parse(payload)?;
            let session = engine
                .sessions
                .lock()
                .unwrap()
                .pod
                .as_ref()
                .map(Live::pod_snapshot);
            return to_json(&CommissionStatus { session });
        }
        host::PROVISION_STATUS_TARGET => {
            let _: EmptyRequest = parse(payload)?;
            let session = engine
                .sessions
                .lock()
                .unwrap()
                .host
                .as_ref()
                .map(Live::host_snapshot);
            return to_json(&ProvisionStatus { session });
        }
        pod::COMMISSION_START_TARGET => start(engine, Pod, parse(payload)?).await,
        host::PROVISION_START_TARGET => start(engine, Host, parse(payload)?).await,
        host::PROVISION_CANCEL_TARGET => cancel_host(engine, parse(payload)?),
        pod::COMMISSION_CODE_TARGET => code(engine, Pod, parse(payload)?).await,
        host::PROVISION_CODE_TARGET => code(engine, Host, parse(payload)?).await,
        pod::COMMISSION_WIFI_TARGET => {
            wifi(
                engine,
                Pod,
                host::ProvisionWifiRequest::Wifi(parse(payload)?),
            )
            .await
        }
        host::PROVISION_WIFI_TARGET => wifi(engine, Host, parse(payload)?).await,
        host::PROVISION_AUTHORIZE_TARGET => authorize_host(engine, parse(payload)?).await,
        pod::COMMISSION_WIFI_SCAN_TARGET => wifi_scan(engine, Pod, parse(payload)?).await,
        host::PROVISION_WIFI_SCAN_TARGET => wifi_scan(engine, Host, parse(payload)?).await,
        pod::COMMISSION_AUTHORIZE_TARGET => authorize(engine, parse(payload)?).await,
        _ => {
            return Err(ErrorResponse::new(
                "UNSUPPORTED",
                format!("unsupported target: {target}"),
            ))
        }
    }?;
    Ok(value.to_string())
}

fn cancel_host(
    engine: &Arc<Engine>,
    request: host::ProvisionSessionRequest,
) -> Result<Value, RequestError> {
    let mut sessions = engine.sessions.lock().unwrap();
    let live = sessions
        .current(DeviceKind::Host, &request.session_id)
        .ok_or_else(|| unknown(DeviceKind::Host))?;
    // Wi-Fi apply and the claim-token handoff are one bounded critical section.
    // Disconnecting in it can strand an online device without its claim token.
    if matches!(live.phase, Phase::JoiningWifi | Phase::Issuing) {
        return Err(busy());
    }
    if !live.phase.is_terminal() && live.phase != Phase::Cancelling {
        live.set(Phase::Cancelling, None);
        live.revision += 1;
        let _ = live.cancel.send(true);
        engine.emit_session(live);
    }
    Ok(live.snapshot())
}

fn unknown(kind: DeviceKind) -> RequestError {
    RequestError::rejected(
        Reason::UnknownSession,
        format!("no {} session with this id", crate::session::noun(kind)),
    )
}

fn wrong_state(live: &Live) -> RequestError {
    RequestError::rejected(
        Reason::WrongState,
        format!("the session is {:?}", live.phase),
    )
}

fn busy() -> RequestError {
    RequestError::rejected(Reason::Busy, "the session is handling another request")
}

async fn start(
    engine: &Arc<Engine>,
    kind: DeviceKind,
    request: CommissionStartRequest,
) -> Result<Value, RequestError> {
    engine.check_account(DeviceKind::Host).await;
    engine.check_account(DeviceKind::Pod).await;
    let account = engine.platform.cloud.account().await.ok_or_else(|| {
        RequestError::rejected(Reason::NotSignedIn, "sign in before adding a device")
    })?;
    if kind == DeviceKind::Pod && account.spaces.is_empty() {
        return Err(RequestError::rejected(
            Reason::SpaceNotOffered,
            "the account has no Space",
        ));
    }
    let now = engine.now_ms();
    let (snapshot, id, peripheral_id, commands, cancel) = {
        let mut sessions = engine.sessions.lock().unwrap();
        if sessions.active() {
            return Err(RequestError::rejected(
                Reason::SessionActive,
                "a pod or Host session is already running",
            ));
        }
        if sessions.radio_owned() {
            return Err(busy());
        }
        let candidate = {
            let discovery = engine.discovery.lock().unwrap();
            let candidate = discovery
                .candidates
                .get(&request.candidate_id)
                .cloned()
                .ok_or_else(|| {
                    RequestError::rejected(Reason::DeviceGone, "this device is no longer nearby")
                })?;
            if candidate.kind != kind {
                return Err(RequestError::rejected(
                    Reason::WrongKind,
                    format!("this device is a {:?}", candidate.kind),
                ));
            }
            if !candidate.commissionable {
                return Err(RequestError::rejected(
                    Reason::NotCommissionable,
                    "this device is not accepting setup now",
                ));
            }
            if candidate.transport == DiscoveryTransport::Ble
                && discovery.adapter.state != AdapterState::Ready
            {
                return Err(RequestError::rejected(
                    Reason::BluetoothUnavailable,
                    "Bluetooth is not ready",
                ));
            }
            candidate
        };
        let (commands_tx, commands) = mpsc::unbounded_channel();
        let (cancel_tx, cancel) = watch::channel(false);
        let live = Live {
            kind,
            id: uuid::Uuid::new_v4().to_string(),
            revision: 1,
            phase: Phase::Connecting,
            candidate,
            expires_at_ms: now + SESSION_LIFETIME_MS,
            networks: Vec::new(),
            error: None,
            device: None,
            authorization: None,
            enrollment: None,
            pod_id: None,
            client_mode: None,
            mode: None,
            host: None,
            addresses: Vec::new(),
            claim_token: None,
            host_result: None,
            account_context: Some(account.context),
            busy: false,
            scanning: false,
            released: false,
            commands: commands_tx,
            cancel: cancel_tx,
        };
        engine.emit_session(&live);
        let snapshot = live.snapshot();
        let id = live.id.clone();
        let peripheral_id = live.candidate.candidate_id.clone();
        *sessions.slot(kind) = Some(live);
        (snapshot, id, peripheral_id, commands, cancel)
    };
    info!(?kind, session = %id, "BLE setup started");
    engine.reconcile();
    engine.spawn_watchdog(kind, id.clone());
    Actor::spawn(engine.clone(), kind, id, peripheral_id, commands, cancel);
    Ok(snapshot)
}

/// Runs `check` on the current session under the lock. When it yields an op,
/// the op is queued for the session task and the reply waits for it.
async fn request(
    engine: &Arc<Engine>,
    kind: DeviceKind,
    id: &str,
    check: impl FnOnce(&mut Live) -> Result<Option<Op>, RequestError>,
) -> Result<Value, RequestError> {
    if !engine.check_account(kind).await {
        return Err(RequestError::rejected(
            Reason::NotSignedIn,
            "the setup account changed",
        ));
    }
    let done = {
        let mut sessions = engine.sessions.lock().unwrap();
        let live = sessions.current(kind, id).ok_or_else(|| unknown(kind))?;
        let before = live.revision;
        let op = check(live)?;
        if live.revision != before {
            engine.emit_session(live);
        }
        op.and_then(|op| {
            let (done, wait) = oneshot::channel();
            live.commands.send(Command { op, done }).ok().map(|_| wait)
        })
    };
    if let Some(done) = done {
        let _ = done.await;
    }
    if !engine.check_account(kind).await {
        return Err(RequestError::rejected(
            Reason::NotSignedIn,
            "the setup account changed",
        ));
    }
    let mut sessions = engine.sessions.lock().unwrap();
    let live = sessions.current(kind, id).ok_or_else(|| unknown(kind))?;
    Ok(live.snapshot())
}

async fn code(
    engine: &Arc<Engine>,
    kind: DeviceKind,
    request: CommissionCodeRequest,
) -> Result<Value, RequestError> {
    let code = request.code.trim().to_string();
    self::request(engine, kind, &request.session_id, |live| {
        if !crate::device::valid_code(&code) {
            return Err(RequestError::rejected(
                Reason::InvalidCode,
                "the code must be 6 digits",
            ));
        }
        if live.phase != Phase::AwaitingCode {
            return Err(wrong_state(live));
        }
        if live.busy {
            return Err(busy());
        }
        live.busy = true;
        live.set(Phase::Securing, None);
        live.revision += 1;
        Ok(Some(Op::Code(code)))
    })
    .await
}

async fn wifi(
    engine: &Arc<Engine>,
    kind: DeviceKind,
    request: host::ProvisionWifiRequest,
) -> Result<Value, RequestError> {
    let (id, ssid, password, enrollment) = match request {
        host::ProvisionWifiRequest::Wifi(input) => (
            input.session_id,
            Some(input.ssid),
            input.password.unwrap_or_default(),
            input.enrollment,
        ),
        host::ProvisionWifiRequest::Current {
            session_id,
            enrollment,
        } => (session_id, None, String::new(), Some(enrollment)),
    };
    self::request(engine, kind, &id, |live| {
        if live.phase != Phase::AwaitingWifi {
            return Err(wrong_state(live));
        }
        let initial_pod = kind == DeviceKind::Pod && live.mode.is_none();
        let initial_space_host = kind == DeviceKind::Host && live.host.as_ref().is_some_and(|host|
            host.onboarding_required && host.authorization_mode == core_api::host::access::HostMode::SpaceSelf);
        if initial_pod || initial_space_host {
            let target = enrollment.as_ref().ok_or_else(|| {
                RequestError::bad_request("choose the device's identity and Space before Wi-Fi")
            })?;
            let dependent = initial_space_host || live.device.as_ref().is_some_and(|d| d.dependent_host);
            if target.first_hub && (!dependent || target.client_mode != pod::ClientMode::Space) {
                return Err(RequestError::bad_request("only a product with a linked Host can establish the first Hub"));
            }
            // A dedicated Host can pause here while its owner prepares a new Space.
            // This target cannot occur in the earlier ACTIVE membership snapshot.
            // The actor must obtain a Host-bound first-Hub intent before sending Wi-Fi.
            let pending_first = initial_space_host && target.first_hub && !target.space_id.trim().is_empty();
            if !pending_first && !offered(live, &target.space_id, target.client_mode, dependent) {
                return Err(RequestError::rejected(Reason::SpaceNotOffered, "choose an offered Space and mode"));
            }
        } else if enrollment.is_some() {
            return Err(RequestError::bad_request("this Wi-Fi change does not select an enrollment target"));
        }
        if let Some(ssid) = &ssid {
            if !crate::device::valid_wifi(ssid, &password) {
                return Err(RequestError::rejected(
                    Reason::InvalidWifi,
                    "the network name must be 1 to 32 bytes and the password empty, 8 to 63 characters or 64 hex digits",
                ));
            }
        } else if !initial_space_host || !live.host.as_ref().is_some_and(|host| host.network_online) {
            return Err(RequestError::rejected(Reason::InvalidWifi,
                "only an online paired Space Host can keep its current network"));
        }
        if live.busy {
            return Err(busy());
        }
        live.busy = true;
        if kind == DeviceKind::Host {
            // The device may apply the settings before its BLE reply arrives.
            // Reserve the critical section atomically with accepting the command.
            live.set(Phase::JoiningWifi, None);
            live.revision += 1;
        }
        Ok(Some(Op::Wifi { ssid, password, enrollment }))
    })
    .await
}

async fn wifi_scan(
    engine: &Arc<Engine>,
    kind: DeviceKind,
    request: CommissionSessionRequest,
) -> Result<Value, RequestError> {
    self::request(engine, kind, &request.session_id, |live| {
        if live.phase != Phase::AwaitingWifi {
            return Err(wrong_state(live));
        }
        if live.busy {
            return Err(busy());
        }
        let join = live.scanning;
        live.scanning = true;
        Ok(Some(Op::Scan { join }))
    })
    .await
}

async fn authorize_host(
    engine: &Arc<Engine>,
    request: CommissionSessionRequest,
) -> Result<Value, RequestError> {
    self::request(engine, DeviceKind::Host, &request.session_id, |live| {
        if live.phase != Phase::AwaitingAuthorization {
            return Err(wrong_state(live));
        }
        if live.busy {
            return Err(busy());
        }
        if live.claim_token.is_none()
            && !(live
                .host
                .as_ref()
                .is_some_and(|host| !host.onboarding_required)
                && live
                    .enrollment
                    .as_ref()
                    .is_some_and(|target| target.first_hub))
        {
            return Err(RequestError::bad_request(
                "Host claim handoff is unavailable",
            ));
        }
        live.busy = true;
        live.set(Phase::Issuing, None);
        live.revision += 1;
        Ok(Some(Op::HostAuthorize))
    })
    .await
}

async fn authorize(
    engine: &Arc<Engine>,
    request: CommissionAuthorizeRequest,
) -> Result<Value, RequestError> {
    let endpoints = engine.platform.cloud.cloud_endpoints().await;
    let space_id = request.space_id;
    let client_mode = request.client_mode;
    let first_hub = request.first_hub;
    self::request(engine, DeviceKind::Pod, &request.session_id, |live| {
        if live.phase != Phase::AwaitingAuthorization {
            return Err(wrong_state(live));
        }
        if live.busy {
            return Err(busy());
        }
        let dependent = live
            .device
            .as_ref()
            .is_some_and(|device| device.dependent_host);
        if first_hub && (!dependent || client_mode != pod::ClientMode::Space) {
            return Err(RequestError::bad_request(
                "only a product with a linked Host can establish the first Hub",
            ));
        }
        if live
            .enrollment
            .as_ref()
            .is_some_and(|target| target.first_hub != first_hub)
        {
            return Err(RequestError::bad_request(
                "use the Hub setup intent chosen before joining Wi-Fi",
            ));
        }
        if !offered(live, &space_id, client_mode, dependent) {
            return Err(RequestError::rejected(
                Reason::SpaceNotOffered,
                "choose one of the offered Spaces",
            ));
        }
        if client_mode == app_facade_api::pod::ClientMode::User
            && (is_loopback_url(&endpoints.api) || is_loopback_url(&endpoints.ws))
        {
            return Err(RequestError::rejected(
                Reason::CloudUnreachableForDevice,
                "The pod can't reach this MeowLink cloud address. Use an address on your network.",
            ));
        }
        live.busy = true;
        live.set(Phase::Issuing, None);
        live.revision += 1;
        Ok(Some(Op::Authorize {
            space_id,
            client_mode,
            first_hub,
            endpoints,
        }))
    })
    .await
}

fn offered(live: &Live, space_id: &str, client_mode: pod::ClientMode, dependent: bool) -> bool {
    live.client_mode.is_none_or(|mode| mode == client_mode)
        && live
            .enrollment
            .as_ref()
            .is_none_or(|target| target.space_id == space_id && target.client_mode == client_mode)
        && (!dependent || client_mode == pod::ClientMode::Space)
        && live.authorization.as_ref().is_some_and(|prompt| {
            prompt.spaces.iter().any(|space| {
                space.space_id == space_id
                    && (client_mode == pod::ClientMode::User
                        || (space.local || dependent) && space.owner)
            })
        })
}
