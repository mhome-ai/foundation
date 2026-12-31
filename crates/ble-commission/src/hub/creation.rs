//! One local Client operation for App and CLI. Cloud owns creation identity and
//! activation, the existing commissioning engine owns the Hub and pairing session.
//! The private receipt identifies the request. It is never evidence of success.
mod appliance;
pub use appliance::{AppliancePlan, ApplianceRequest};
mod preflight;
use super::{api, Commissioning, READ_TIMEOUT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::Arc,
};

const OFFLINE: &str = "Reconnect to this Host on its local network, then try again.";
const WRONG: &str = "Space creation does not match the original request.";
const STORAGE: &str = "Could not access the local Space creation record.";
const UNKNOWN: &str = "Could not verify Space creation. Check the original request again.";

pub struct Account {
    pub root: PathBuf,
    pub environment: String,
    pub tenant: String,
    pub user: String,
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl Account {
    fn directory(self) -> Result<PathBuf, String> {
        let parts = [self.environment, self.tenant, self.user];
        if parts.iter().any(|p| p.trim().is_empty()) || !self.root.is_absolute() {
            return Err("Sign in before creating a Space.".into());
        }
        Ok(self
            .root
            .join("space-creation")
            .join(hash(&serde_json::to_vec(&parts).map_err(|_| STORAGE)?)))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    request_id: String,
    host_id: String,
    name: String,
    address_id: String,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Route {
    #[default]
    Core,
    Dedicated,
    Appliance {
        digest: String,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    input: Input,
    route: Route,
    space_id: Option<String>,
    hub_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Request {
    Preflight {
        host_id: Option<String>,
    },
    SelectAppliance {
        host_id: String,
        host_key_id: String,
        generation: String,
    },
    Pending,
    Status {
        request_id: String,
    },
    Cancel {
        request_id: String,
    },
    Abandon {
        request_id: String,
        operation_id: String,
    },
    DeclinePairing {
        request_id: String,
        pairing_session: String,
    },
    Acknowledge {
        request_id: String,
        space_id: String,
        hub_id: String,
    },
    Start {
        input: Input,
        #[serde(default)]
        route: Route,
        #[serde(default)]
        require_created: bool,
        session_id: Option<String>,
    },
    Continue {
        request_id: String,
        #[serde(default)]
        poll: bool,
        pairing_session: Option<String>,
        product_hub: Option<String>,
    },
}

struct Client<'a> {
    engine: &'a Arc<Commissioning>,
    context: String,
    user: String,
    tenant: String,
    dir: PathBuf,
}

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| WRONG.to_string())
}

impl Record {
    fn accept(&mut self, v: &Value) -> Result<(), String> {
        match text(v, "action")? {
            "SetupRequired" | "Preparing" | "Created" => {
                let id = text(v, "spaceId")?;
                if text(v, "hostId")? != self.input.host_id
                    || self.space_id.as_deref().is_some_and(|s| s != id)
                {
                    return Err(WRONG.into());
                }
                self.space_id = Some(id.to_owned());
                if v["action"] == "Created" {
                    self.hub(text(v, "hubId")?)?;
                }
            }
            "NotStarted" if self.space_id.is_none() => (),
            "Cancelled" | "Cancelling" | "CleanupFailed" => {
                if self.space_id.as_ref().is_some_and(|s| v["spaceId"] != *s) {
                    return Err(WRONG.into());
                }
            }
            _ => return Err(UNKNOWN.into()),
        }
        Ok(())
    }
    fn hub(&mut self, id: &str) -> Result<(), String> {
        if id.trim().is_empty() || self.hub_id.as_deref().is_some_and(|s| s != id) {
            return Err(WRONG.into());
        }
        self.hub_id = Some(id.into());
        Ok(())
    }
    fn progress(&self, action: &str) -> Value {
        json!({"action":action, "spaceId":self.space_id,"hostId":self.input.host_id,"requestId":self.input.request_id})
    }
}

impl Client<'_> {
    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{}.json", hash(id.as_bytes())))
    }
    fn read(&self, id: &str) -> Result<Option<Record>, String> {
        match fs::read(self.path(id)) {
            Ok(bytes) => {
                let r: Record = serde_json::from_slice(&bytes).map_err(|_| STORAGE)?;
                if r.input.request_id != id {
                    return Err(WRONG.into());
                }
                Ok(Some(r))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(STORAGE.into()),
        }
    }
    fn save(&self, r: &Record) -> Result<(), String> {
        let file = self.path(&r.input.request_id);
        let tmp = file.with_extension("tmp");
        let write = || -> std::io::Result<()> {
            let mut dir = fs::DirBuilder::new();
            dir.recursive(true);
            let mut opts = fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
                dir.mode(0o700);
                opts.mode(0o600);
            }
            dir.create(&self.dir)?;
            let mut f = opts.open(&tmp)?;
            f.write_all(&serde_json::to_vec(r)?)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, file)?;
            #[cfg(unix)]
            fs::File::open(&self.dir)?.sync_all()?;
            Ok(())
        };
        write().map_err(|_| STORAGE.to_owned())
    }
    fn forget(&self, id: &str) -> Result<(), String> {
        match fs::remove_file(self.path(id)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(_) => Err(STORAGE.into()),
        }
    }
    async fn current(&self) -> Result<(), String> {
        self.engine.current(&self.context).await
    }
    async fn cloud(&self, verb: &str, input: Value) -> Result<Value, String> {
        self.current().await?;
        let path = format!("/app/space/create/{verb}");
        let mut call = app_facade_api::FacadeCall::direct(input);
        call.control.response_detail = Some(app_facade_api::ResponseDetail::Full);
        let reply = self
            .engine
            .platform
            .cloud(&self.context, "", &path, json!(call), READ_TIMEOUT)
            .await?;
        self.current().await?;
        if verb == "prepare"
            && reply["status"] == "error"
            && reply["error"]["code"] == "BAD_REQUEST"
        {
            return Ok(
                json!({"action":"InputRejected","message":reply["error"]["message"].as_str().unwrap_or("Check the Space name and address.")}),
            );
        }
        if reply["status"] != "success" || !reply["data"].is_object() {
            return Err(reply["error"]["message"].as_str().unwrap_or(UNKNOWN).into());
        }
        Ok(reply["data"].clone())
    }
    async fn cancel(&self, id: String, operation: Option<String>) -> Result<Value, String> {
        let id = id.trim();
        if id.is_empty() {
            return Err("Creation request ID required.".into());
        }
        let input = match operation {
            None => json!({"requestId":id}),
            Some(op) if !op.trim().is_empty() => {
                json!({"requestId":id,"action":"abandon","operationId":op.trim()})
            }
            Some(_) => return Err("Cancellation ID required.".into()),
        };
        let reply = self.cloud("cancel", input).await?;
        if reply["action"] == "Cancelled" || reply["deleted"] == true {
            self.forget(id)?;
        }
        Ok(reply)
    }
    async fn status(&self, id: &str) -> Result<Value, String> {
        self.cloud("status", json!({"requestId":id})).await
    }
    async fn pending(&self) -> Result<Value, String> {
        let remote = self.cloud("pending", json!({})).await?;
        if remote["action"] != "Pending" {
            return Err(UNKNOWN.into());
        }
        let mut rows = remote["pending"].as_array().ok_or(UNKNOWN)?.clone();
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(remote),
            Err(_) => return Err(STORAGE.into()),
        };
        for entry in entries {
            let path = entry.map_err(|_| STORAGE)?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let r: Record = serde_json::from_slice(&fs::read(&path).map_err(|_| STORAGE)?)
                .map_err(|_| STORAGE)?;
            if path != self.path(&r.input.request_id) {
                return Err(STORAGE.into());
            }
            if let Some(row) = rows.iter().find(|v| v["requestId"] == r.input.request_id) {
                if row["hostId"] != r.input.host_id
                    || row["addressId"] != r.input.address_id
                    || row["name"] != r.input.name
                    || r.space_id.as_ref().is_some_and(|id| row["spaceId"] != *id)
                {
                    return Err(WRONG.into());
                }
            } else {
                let mut item = json!(r.input);
                if let Some(space) = r.space_id {
                    item["spaceId"] = json!(space)
                }
                rows.push(item);
            }
        }
        Ok(json!({"action":"Pending","pending":rows}))
    }

    async fn check_route(&self, r: &Record, session: Option<&str>) -> Result<(), String> {
        let host = &r.input.host_id;
        match r.route {
            Route::Core => {
                let rows = self.host_steps(Some(host)).await?;
                let step = rows.first().ok_or(OFFLINE)?;
                match step["action"].as_str() {
                    Some("create") => (),
                    Some("claim" | "requestAccess") => return Err("Claim this Host or request Host administrator access before creating a Space.".into()),
                    _ => return Err(OFFLINE.into()),
                }
            }
            Route::Dedicated if session.is_some() => {
                let observed = self
                    .engine
                    .platform
                    .creation_observation(&self.context, true, None)
                    .await?;
                let s = &observed["session"];
                if s["state"] != "awaiting_wifi"
                    || s["host"]["authorizationMode"] != "spaceSelf"
                    || s["host"]["onboardingRequired"] != true
                    || s["host"]["canHostHub"] != true
                    || !s["authorization"].is_object()
                    || s["host"]["hostId"] != *host
                    || s["sessionId"].as_str() != session
                    || session == Some("")
                {
                    return Err(OFFLINE.into());
                }
            }
            _ => {
                let row = self.observe(host).await?;
                if row["canHostHub"] != true
                    || row["authorization"]["mode"] != "spaceSelf"
                    || !row["authorization"]["claim"].is_null()
                {
                    return Err(OFFLINE.into());
                }
            }
        }
        self.current().await
    }
    async fn observe(&self, host: &str) -> Result<Value, String> {
        let data = self
            .engine
            .platform
            .creation_observation(&self.context, false, Some(host))
            .await?;
        data["hosts"]
            .as_array()
            .and_then(|rows| {
                let mut matching = rows
                    .iter()
                    .filter(|r| r["hostId"] == host && r["route"] != "core");
                let row = matching.next()?;
                (matching.next().is_none()
                    && row["reachable"] == true
                    && row["identityUnverified"] != true
                    && row["authorization"]["hostId"] == host)
                    .then_some(row)
            })
            .cloned()
            .ok_or_else(|| OFFLINE.into())
    }
    // Re-read the selected product through the account's native LAN transport.
    // The transport verified the fresh probe and the TLS peer. Never accept
    // component IDs, a capability bit or a binding supplied by the UI.
    async fn select_appliance(
        &self,
        host: &str,
        key: &str,
        generation: &str,
    ) -> Result<Value, String> {
        use core_api::host::access::{HostChallenge, HostMode};
        let row = self.observe(host).await?;
        self.current().await?;
        if row["canHostHub"] != true || row["claimable"] != true || row["claimPending"] == true {
            return Err(OFFLINE.into());
        }
        let signed = text(&row, "challenge")?;
        let proof: HostChallenge = serde_json::from_value(
            host_protocol::signatures::jws_payload_json(signed).map_err(|_| WRONG)?,
        )
        .map_err(|_| WRONG)?;
        super::proof::verify_host(signed, &proof.host_public_key, host, &proof.probe_id)?;
        if proof.status.mode != HostMode::SpaceDep
            || proof.status.claim.is_some()
            || proof.status.host_key_id != key
            || proof.status.generation != generation
            || row["authorization"] != json!(proof.status)
        {
            return Err(WRONG.into());
        }
        let binding = proof.device_binding.ok_or(WRONG)?;
        Ok(
            json!({"action":"ApplianceSelected","hostId":host,"hostKeyId":key,
            "generation":generation,"podId":binding.client.id,"podKeyId":binding.client.key_id}),
        )
    }
    // A second phone has no private receipt. A missing UI selection cannot
    // determine whether to bind a product or pair a running ordinary Core.
    async fn recover_route(&self, r: &Record, session: Option<&str>) -> Result<Route, String> {
        if session.is_some() {
            let dedicated = Record {
                route: Route::Dedicated,
                ..r.clone()
            };
            self.check_route(&dedicated, session).await?;
            return Ok(Route::Dedicated);
        }
        let row = self.observe(&r.input.host_id).await?;
        self.current().await?;
        let auth = &row["authorization"];
        match auth["mode"].as_str() {
            Some("admin")
                if !auth["claim"].is_null() && row["info"]["hostId"] == r.input.host_id =>
            {
                Ok(Route::Core)
            }
            Some("spaceSelf")
                if (auth["claim"].is_null() && row["canHostHub"] == true)
                    || r.space_id
                        .as_ref()
                        .is_some_and(|space| auth["claim"]["space"]["spaceId"] == *space) =>
            {
                Ok(Route::Dedicated)
            }
            _ => Err(OFFLINE.into()),
        }
    }
    async fn allocate(
        &self,
        input: Input,
        route: Route,
        session: Option<String>,
        require_created: bool,
    ) -> Result<(Record, Value), String> {
        let id = &input.request_id;
        if [&input.name, &input.address_id, &input.host_id, id]
            .iter()
            .any(|s| s.trim().is_empty() || s.trim() != s.as_str())
            || id.encode_utf16().count() > 200
        {
            return Err(WRONG.into());
        }
        let appliance = matches!(route, Route::Appliance { .. });
        let prior = self.read(id)?;
        let known = prior.is_some();
        let mut r = match prior {
            Some(r)
                if r.input == input
                    && (r.route == route
                        || (!appliance && !matches!(r.route, Route::Appliance { .. }))) =>
            {
                r
            }
            Some(_) => return Err(WRONG.into()),
            None => Record {
                input,
                route,
                space_id: None,
                hub_id: None,
            },
        };
        let id = &r.input.request_id;
        let mut state = self.status(id).await?;
        r.accept(&state)?;
        if require_created && state["action"] != "Created" {
            return Err(
                "First Hub setup requires an interactive terminal or --yes with an explicit Host"
                    .into(),
            );
        }
        if appliance && state["action"] == "Created" {
            return Err(WRONG.into());
        }
        if !appliance && state["action"] == "NotStarted" {
            self.check_route(&r, session.as_deref()).await?;
        } else if !appliance
            && !known
            && matches!(
                state["action"].as_str(),
                Some("SetupRequired" | "Preparing")
            )
        {
            r.route = self.recover_route(&r, session.as_deref()).await?;
        }
        if state["action"] == "Cancelled" {
            self.forget(&r.input.request_id)?;
            return Err("This creation was cancelled.".into());
        }
        // A request recovered from another Client needs the server's immutable
        // input check. Only retries backed by our exact receipt can skip it.
        if !known || state["action"] == "NotStarted" || state["action"] == "Preparing" {
            if !matches!(
                state["action"].as_str(),
                Some("NotStarted" | "Preparing" | "SetupRequired" | "Created")
            ) {
                return Err(UNKNOWN.into());
            }
            // A foreign request ID cannot become a trusted local retry until
            // the server accepts the exact name, address and Host.
            let fresh = state["action"] == "NotStarted";
            if fresh {
                self.save(&r)?;
            }
            state = match self.cloud("prepare", json!(r.input)).await {
                Ok(v) => v,
                Err(e) if !fresh && !known => return Err(e),
                Err(e) => match self.status(&r.input.request_id).await {
                    Ok(v) if v["action"] == "SetupRequired" || v["action"] == "Created" => v,
                    _ => return Err(e),
                },
            };
            if state["action"] == "InputRejected" {
                if fresh && !known {
                    self.forget(&r.input.request_id)?;
                    return Ok((r, state));
                }
                return Err(text(&state, "message")?.into());
            }
            r.accept(&state)?;
        }
        self.save(&r)?;
        if state["action"] != "Created" && (require_created || state["action"] != "SetupRequired") {
            return Err(UNKNOWN.into());
        }
        Ok((r, state))
    }
    async fn confirm_space(
        &self,
        id: &str,
        space: &str,
        host: &str,
        hub: &str,
    ) -> Result<Value, String> {
        let receipt = match self
            .cloud(
                "confirm",
                json!({"requestId":id,"spaceId":space,"hostId":host,"hubId":hub}),
            )
            .await
        {
            Ok(v) => v,
            Err(e) => match self.status(id).await {
                Ok(v) if v["action"] == "Created" => v,
                _ => return Err(e),
            },
        };
        if receipt["action"] != "Created" {
            return Err(UNKNOWN.into());
        }
        if receipt["hostId"] != host || receipt["spaceId"] != space || receipt["hubId"] != hub {
            return Err(WRONG.into());
        }
        Ok(receipt)
    }

    async fn drive(
        &self,
        r: &mut Record,
        poll: bool,
        session: Option<String>,
    ) -> Result<Value, String> {
        self.current().await?;
        let space = r.space_id.clone().ok_or(WRONG)?;
        let host = r.input.host_id.clone();
        let view = self.engine.view(&space).await?;
        self.current().await?;
        if view.space_id != space
            || view.revocation.is_some()
            || view.configured != view.hub.is_some()
            || view.hub.as_ref().is_some_and(|h| {
                h.cloud.host_id != host || r.hub_id.as_ref().is_some_and(|id| id != &h.cloud.id)
            })
            || view.operation.as_ref().is_some_and(|o| {
                o.kind != api::HubOperationKind::Setup
                    || o.host_id.as_ref().is_some_and(|v| v != &host)
            })
            || view
                .pairing
                .as_ref()
                .is_some_and(|o| o.host_id.as_ref().is_some_and(|v| v != &host))
        {
            return Err(WRONG.into());
        }
        if let Some(ref prep) = view.preparation {
            if prep.host_id() != host || r.hub_id.is_some() {
                return Err(WRONG.into());
            }
            if let api::HubSetupPreparation::PairingRequired {
                session_id,
                pairing_code,
                ..
            } = prep
            {
                if let Some(id) = session {
                    if session_id != &id {
                        return Err(WRONG.into());
                    }
                    self.engine.confirm(&space, &id).await?;
                    self.current().await?;
                } else {
                    return Ok(pairing(r, session_id.clone(), pairing_code.clone()));
                }
            }
            return Ok(r.progress("Waiting"));
        }
        if session.is_some() {
            return Err("Pairing changed. Check setup again.".into());
        }
        let failed = view
            .operation
            .as_ref()
            .is_some_and(|o| o.state == api::HubOperationState::Failed)
            || view.pairing.as_ref().is_some_and(|p| p.state == "FAILED");
        if failed && poll {
            if let Some(failure) = view.pairing.as_ref().and_then(|p| p.failure.as_ref()) {
                return Err(failure.reason.clone());
            }
            return Err("Hub setup failed. Retry setup.".into());
        }
        if !failed && (view.pairing.is_some() || view.operation.is_some()) {
            return Ok(r.progress("Waiting"));
        }
        if let Some(hub) = view.hub.as_ref().filter(|_| !failed) {
            if !hub.cloud.status.eq_ignore_ascii_case("ready")
                || !hub.local.connected
                || !hub.local.ready
            {
                return if poll {
                    Ok(r.progress("Waiting"))
                } else {
                    Err(OFFLINE.into())
                };
            }
            r.hub(&hub.cloud.id)?;
            self.save(r)?;
            return self
                .confirm_space(&r.input.request_id, &space, &host, &hub.cloud.id)
                .await;
        }
        // Never pair again over a product-created Hub, or implicitly issue a
        // second setup after loss of a start/confirm response.
        if poll {
            return Ok(r.progress("Waiting"));
        }
        if let Some(expected) = &r.hub_id {
            // A saved ID permits only finalization of this exact committed attempt.
            if let Some(op) = &view.operation {
                if op.hub_id.as_ref() != Some(expected)
                    || op.phase != api::HubOperationPhase::Finalizing
                {
                    return Err(WRONG.into());
                }
                self.engine
                    .continue_setup(&self.context, &space, &host, &view)
                    .await?;
            }
            return Ok(r.progress("Waiting"));
        }
        if r.route == Route::Dedicated {
            let status = self
                .engine
                .platform
                .creation_observation(&self.context, true, None)
                .await;
            self.current().await?;
            if let Ok(v) = status {
                let s = &v["session"];
                if s["host"]["hostId"] == host
                    && !matches!(
                        s["state"].as_str(),
                        Some("completed" | "failed" | "cancelled" | "timed_out") | None
                    )
                {
                    let mut action = r.progress("BindingRequired");
                    action["sessionId"] = json!(text(s, "sessionId")?);
                    return Ok(action);
                }
            }
            let row = self.observe(&host).await?;
            let binding = &row["authorization"]["claim"]["space"];
            if binding.is_null()
                && row["authorization"]["mode"] == "spaceSelf"
                && row["authorization"]["claim"].is_null()
            {
                if row["canHostHub"] != true {
                    return Err(OFFLINE.into());
                }
                return Ok(r.progress("BindingRequired"));
            }
            if binding["spaceId"] != space {
                return Err(WRONG.into());
            }
        }
        self.current().await?;
        match self
            .engine
            .start(
                &space,
                api::HubSetupStartRequest {
                    host_id: host.clone(),
                    endpoint: None,
                },
            )
            .await?
        {
            api::HubSetupStartResponse::PairingRequired {
                space_id,
                candidate,
                session_id,
                pairing_code,
                ..
            } if space_id == space && candidate.host_id == host => {
                Ok(pairing(r, session_id, pairing_code))
            }
            api::HubSetupStartResponse::Completed { space_id, hub_id }
            | api::HubSetupStartResponse::Running { space_id, hub_id }
                if space_id == space =>
            {
                r.hub(&hub_id)?;
                self.save(r)?;
                Ok(r.progress("Waiting"))
            }
            _ => Err(WRONG.into()),
        }
    }
    async fn run(&self, request: Request) -> Result<Value, String> {
        match request {
            Request::Preflight { host_id } => self.preflight(host_id.as_deref()).await,
            Request::Start {
                input,
                route,
                session_id,
                require_created,
            } => {
                if matches!(route, Route::Appliance { .. }) {
                    return Err(WRONG.into());
                }
                let (mut r, state) = self
                    .allocate(input, route, session_id, require_created)
                    .await?;
                if state["action"] == "SetupRequired" {
                    self.drive(&mut r, false, None).await
                } else {
                    Ok(state)
                }
            }
            Request::Continue {
                request_id,
                poll,
                pairing_session,
                product_hub,
            } => {
                let mut r = self.read(&request_id)?.ok_or(WRONG)?;
                if matches!(r.route, Route::Appliance { .. }) {
                    return Err(WRONG.into());
                }
                if let Some(hub) = product_hub {
                    if r.route != Route::Dedicated {
                        return Err(WRONG.into());
                    }
                    r.hub(&hub)?;
                    self.save(&r)?;
                }
                let state = self.status(&request_id).await?;
                r.accept(&state)?;
                if state["action"] == "Created" {
                    return Ok(state);
                }
                if state["action"] != "SetupRequired" {
                    return Err(UNKNOWN.into());
                }
                self.drive(&mut r, poll, pairing_session).await
            }
            Request::Status { request_id } => {
                let state = self.status(&request_id).await?;
                if let Some(mut r) = self.read(&request_id)? {
                    r.accept(&state)?;
                    if state["action"] == "Cancelled" {
                        self.forget(&request_id)?;
                    }
                }
                Ok(state)
            }
            Request::SelectAppliance {
                host_id,
                host_key_id,
                generation,
            } => {
                self.select_appliance(&host_id, &host_key_id, &generation)
                    .await
            }
            Request::Pending => self.pending().await,
            Request::Cancel { request_id } => self.cancel(request_id, None).await,
            Request::Abandon {
                request_id,
                operation_id,
            } => self.cancel(request_id, Some(operation_id)).await,
            Request::DeclinePairing {
                request_id,
                pairing_session,
            } => {
                let record = self.read(&request_id)?.ok_or(WRONG)?;
                let space = record.space_id.ok_or(WRONG)?;
                self.engine.cancel(&space, &pairing_session).await?;
                Ok(json!({"action":"PairingDeclined"}))
            }
            Request::Acknowledge {
                request_id,
                space_id,
                hub_id,
            } => {
                if let Some(mut r) = self.read(&request_id)? {
                    let state = self.status(&request_id).await?;
                    r.accept(&state)?;
                    if state["action"] != "Created"
                        || state["spaceId"] != space_id
                        || state["hubId"] != hub_id
                    {
                        return Err(WRONG.into());
                    }
                    self.forget(&request_id)?;
                }
                Ok(json!({"action":"Acknowledged"}))
            }
        }
    }
}

fn pairing(r: &Record, id: String, code: String) -> Value {
    let mut v = r.progress("PairingRequired");
    v["sessionId"] = json!(id);
    v["pairingCode"] = json!(code);
    v
}

impl Commissioning {
    async fn creation_client(self: &Arc<Self>, context: String) -> Result<Client<'_>, String> {
        self.current(&context).await?;
        let account = self.platform.creation_account(&context).await?;
        let user = account.user.clone();
        let tenant = account.tenant.clone();
        let dir = account.directory()?;
        self.current(&context).await?;
        Ok(Client {
            engine: self,
            context,
            user,
            tenant,
            dir,
        })
    }
    pub async fn create_space(self: &Arc<Self>, payload: &str) -> Result<Value, String> {
        let context = self.platform.account_context().await?;
        let request =
            serde_json::from_str(payload).map_err(|_| "Invalid local Space creation request.")?;
        let _guard = self.creation.lock().await;
        let client = self.creation_client(context).await?;
        let v = client.run(request).await?;
        client.current().await?;
        Ok(v)
    }
}
