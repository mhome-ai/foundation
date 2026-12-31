mod appliance;
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

struct Fake {
    root: std::path::PathBuf,
    replies: Mutex<std::collections::VecDeque<(&'static str, Value)>>,
    calls: Mutex<Vec<(String, Value)>>,
    views: AtomicUsize,
    observation: Mutex<Value>,
    context: Mutex<String>,
    ready: AtomicBool,
    local_ready: AtomicBool,
    hub_host: Mutex<String>,
    offline: AtomicBool,
    stall_discovery: AtomicBool,
    installed: AtomicBool,
    operation: Mutex<Option<api::HubOperation>>,
    cloud_outcome: Mutex<String>,
    rejection: Mutex<Option<Value>>,
    cloud_delay: Mutex<Duration>,
    cloud_count: AtomicUsize,
    wrong_peer: AtomicBool,
    fail: AtomicBool,
    lost_response: AtomicBool,
    count: AtomicUsize,
    setup: AtomicUsize,
    connected: AtomicUsize,
    entered: tokio::sync::Notify,
}
impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            root: std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()),
            calls: Default::default(),
            replies: Default::default(),
            views: 0.into(),
            observation: Mutex::new(json!({"hosts":[{
                "hostId":"host","reachable":true,"authorization":{"hostId":"host",
                "mode":"admin","claim":{"kind":"admin","userIds":["login-one"]}},"info":{"hostId":"host"}
            }]})),
            context: Mutex::new("login-one".into()),
            ready: false.into(),
            local_ready: true.into(),
            hub_host: Mutex::new("host".into()),
            offline: false.into(),
            stall_discovery: false.into(),
            installed: true.into(),
            operation: Mutex::new(None),
            cloud_outcome: Mutex::new("COMPLETED".into()),
            rejection: Mutex::new(None),
            cloud_delay: Mutex::new(Duration::ZERO),
            cloud_count: 0.into(),
            wrong_peer: false.into(),
            fail: false.into(),
            lost_response: false.into(),
            count: 0.into(),
            setup: 0.into(),
            connected: 0.into(),
            entered: tokio::sync::Notify::new(),
        })
    }
    fn key() -> SigningKey {
        SigningKey::from_slice(&[7; 32]).unwrap()
    }
    fn host_key() -> SigningKey {
        SigningKey::from_slice(&[8; 32]).unwrap()
    }
    fn peer() -> PublicKey {
        host_protocol::signatures::public_key(Self::host_key().verifying_key())
    }
    fn signed_probe(id: &str) -> String {
        Self::signed_probe_with(id, |_| {})
    }
    fn signed_probe_with(id: &str, edit: impl FnOnce(&mut Value)) -> String {
        use host_protocol::signatures::{key_id, sign_jws};
        let key = Self::host_key();
        let now = now_ms() / 1000;
        let mut value = json!({
            "status":{"hostId":"host","env":RuntimeEnv::current(),"hostKeyId":key_id(key.verifying_key()),
                "generation":"generation","mode":"admin","claim":{"kind":"admin","userIds":["user"]}},
            "probeId":id,"exchangeKeyHash":null,"hostName":"Host","hostPublicKey":Self::peer(),
            "iat":now,"exp":now+60
        });
        edit(&mut value);
        sign_jws(&key, core_api::host::access::CHALLENGE_TYPE, &value).unwrap()
    }
    fn candidate() -> Candidate {
        Candidate {
            host_id: "host".into(),
            host_name: "Host".into(),
            hub_type: "linux".into(),
            fingerprint: hex::encode(Sha256::digest(
                Self::key().verifying_key().to_sec1_point(false).as_bytes(),
            )),
            public_key: STANDARD
                .encode(Self::key().verifying_key().to_sec1_point(false).as_bytes()),
            addresses: vec!["192.168.1.2".into()],
            port: 443,
            runtime_space_policy: RuntimeSpacePolicy::Multi {},
            route_context: "lan-one".into(),
        }
    }
}
#[async_trait]
impl Platform for Fake {
    async fn creation_account(&self, context: &str) -> Result<creation::Account, String> {
        Ok(creation::Account {
            root: self.root.clone(),
            user: context.into(),
            tenant: "tenant".into(),
            environment: "testing".into(),
        })
    }
    async fn creation_inspect(&self, _: &str, host: &str) -> Result<Value, String> {
        if host != "host" {
            return Err("unavailable".into());
        }
        Ok(json!({"hostId":host, "operations":[], "components":[{
            "id":"core","deviceSupported":true,"installed":true,"structurallyValid":true,
            "enabled":true,"serviceId":"meowcore","restartSupported":true
        }],"services":[{"serviceId":"meowcore","status":"running"}]}))
    }
    async fn creation_observation(
        &self,
        _: &str,
        _: bool,
        _: Option<&str>,
    ) -> Result<Value, String> {
        Ok(self.observation.lock().unwrap().clone())
    }
    async fn account_context(&self) -> Result<String, String> {
        Ok(self.context.lock().unwrap().clone())
    }
    async fn candidates(&self, _: &str, _: &str) -> Result<Vec<Candidate>, String> {
        if self.stall_discovery.load(SeqCst) {
            std::future::pending::<()>().await;
        }
        if self.offline.load(SeqCst) {
            return Err("LAN unavailable".into());
        }
        if !self.installed.load(SeqCst) {
            return Ok(vec![]);
        }
        Ok(vec![Self::candidate()])
    }
    async fn view(&self, _: &str, scope: &str) -> Result<api::LocalHubState, String> {
        self.views.fetch_add(1, SeqCst);
        let ready = self.ready.load(SeqCst);
        serde_json::from_value(json!({"spaceId":scope,"configured":ready,"operation":self.operation.lock().unwrap().clone(),"hub":if ready{json!({"id":"hub-one","hostId":self.hub_host.lock().unwrap().as_str(),"type":"linux","isTest":false,"status":"ready","cloud":{},"local":{"discovered":true,"connected":true,"ready":self.local_ready.load(SeqCst)}})}else{Value::Null}})).map_err(|e|e.to_string())
    }
    async fn cloud(
        &self,
        _: &str,
        _: &str,
        path: &str,
        body: Value,
        _: Duration,
    ) -> Result<Value, String> {
        if let Some(verb) = path.strip_prefix("/app/space/create/") {
            let (expected, reply) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected Space call");
            assert_eq!(verb, expected);
            assert!(body["input"].is_object());
            self.calls
                .lock()
                .unwrap()
                .push((verb.to_owned(), body["input"].clone()));
            if reply["status"] == "error" {
                return Ok(reply);
            }
            if reply.is_null() {
                return Err("Reply lost".into());
            }
            return Ok(json!({"status":"success","data":reply}));
        }
        if path == "/hub/setup/probe" || path == "/hub/setup/initiate" {
            self.calls.lock().unwrap().push((path.into(), body.clone()));
        }
        if path == "/hub/setup/probe" {
            assert_eq!(body["hostId"], "host");
            assert_eq!(body["candidateFingerprint"], Self::candidate().fingerprint);
            return Ok(json!({"probeId":host_protocol::signatures::random_id()}));
        }
        assert_eq!(path, "/hub/setup/initiate");
        assert_eq!(body["hostProof"].is_string(), body["hubId"].is_null());
        if body["hubId"].is_null() {
            assert_eq!(body["env"], json!(RuntimeEnv::current()));
            for key in [
                "hostId",
                "hostProof",
                "hubType",
                "candidateFingerprint",
                "clientNonce",
            ] {
                assert!(!body[key].as_str().unwrap().is_empty());
            }
        }
        self.cloud_count.fetch_add(1, SeqCst);
        let delay = *self.cloud_delay.lock().unwrap();
        tokio::time::sleep(delay).await;
        if self.fail.load(SeqCst) {
            return Err("Cloud unavailable".into());
        }
        if let Some(reply) = self.rejection.lock().unwrap().take() {
            return Ok(reply);
        }
        if body["hubId"] == "hub-one" {
            assert_eq!(body["hostId"], "host");
            assert!(body.get("candidateFingerprint").is_none());
            let outcome = self.cloud_outcome.lock().unwrap().clone();
            if outcome == "COMPLETED" {
                *self.operation.lock().unwrap() = None;
                self.ready.store(true, SeqCst);
            }
            return Ok(json!({"hubId":"hub-one","outcome":outcome}));
        }
        Ok(
            json!({"outcome":"AUTHORIZED","hostVerified":true,"hubId":"hub-one","setupToken":"secret","commissionSessionId":"cs","commissionSessionSecret":"cs-secret"}),
        )
    }
    async fn lan(
        &self,
        _: &str,
        c: &Candidate,
        _: &str,
        pin: Option<&PublicKey>,
        path: &str,
        body: Value,
        timeout: Duration,
    ) -> Result<LanResponse, String> {
        let mut peer = Self::peer();
        let value = match path {
            "/v1/auth/challenge" => {
                assert_eq!(pin, Some(&Self::peer()));
                assert!(body["exchangeKeyHash"].is_null());
                json!({"proof":Self::signed_probe(body["probeId"].as_str().unwrap())})
            }
            "/commission/challenge" => {
                let nonce = body["nonce"].as_str().unwrap();
                let key = Self::key();
                json!({"env":RuntimeEnv::current(),"runtimeSpacePolicy":c.runtime_space_policy,"hostId":c.host_id,"hostPublicKey":peer,"nonce":nonce,"fingerprint":c.fingerprint,"publicKey":c.public_key,"signature":STANDARD.encode(<SigningKey as Signer<Signature>>::sign(&key, nonce.as_bytes()).to_bytes()),"hostTlsSignature":STANDARD.encode(<SigningKey as Signer<Signature>>::sign(&key, &core_api::hub_commission_tls_payload(nonce,&c.host_id,&peer,RuntimeEnv::current(),&c.runtime_space_policy)).to_bytes())})
            }
            "/commission/pairing/start" => {
                assert!(pin.is_some());
                json!({"pairingSessionId":format!("pair-{}",self.count.fetch_add(1,SeqCst)),"pairingCode":"123456","expiresIn":120})
            }
            "/setup/start" => {
                assert!(pin.is_some());
                assert!(timeout > Duration::from_secs(45));
                self.setup.fetch_add(1, SeqCst);
                self.entered.notify_one();
                tokio::time::sleep(Duration::from_secs(60)).await;
                if self.lost_response.load(SeqCst) {
                    return Err("Response lost".into());
                }
                json!({"ok":true,"state":"completion_pending"})
            }
            _ => panic!("unexpected LAN path {path}"),
        };
        if self.wrong_peer.load(SeqCst) {
            peer.x = "other".into();
        }
        Ok(LanResponse {
            body: value,
            peer_key: peer,
        })
    }
    async fn connected(&self, _: &str, _: &str, hub: &str, _: &Candidate) -> Result<(), String> {
        assert_eq!(hub, "hub-one");
        self.connected.fetch_add(1, SeqCst);
        Ok(())
    }
}
async fn start(engine: &Arc<Commissioning>) -> String {
    let result = engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
        .await
        .unwrap();
    match result {
        api::HubSetupStartResponse::PairingRequired { session_id, .. } => session_id,
        _ => panic!("Expected pairing"),
    }
}

#[test]
fn cloud_rejection_without_a_message_does_not_expose_the_reply() {
    for message in [Value::Null, json!("  "), json!({"detail": "unexpected"})] {
        let reply =
            json!({"error":"PRECONDITION_FAIL", "message":message, "details":{"id":"internal"}});
        assert_eq!(
            check_setup_reply(&reply).unwrap_err(),
            "Cloud declined Hub setup. Try again later."
        );
    }
    assert!(check_setup_reply(&json!({"error":null, "hubId":"hub-one"})).is_ok());
}

#[tokio::test(start_paused = true)]
async fn cloud_rejection_explains_pending_save_before_setup_and_allows_retry() {
    let platform = Fake::new();
    let reason = "A Circadian Widget is still being saved. Try moving this Space again later.";
    *platform.rejection.lock().unwrap() = Some(json!({
        "error": "PRECONDITION_FAIL", "message": reason, "details": {"ignored": true}
    }));
    let engine = Commissioning::new(platform.clone());
    let pair = start(&engine).await;
    engine.confirm("home", &pair).await.unwrap();
    tokio::task::yield_now().await;
    let failed = engine.status("home", &pair).await.unwrap().pairing.unwrap();
    assert_eq!(failed.state, "FAILED");
    assert_eq!(failed.failure.unwrap().reason, reason);
    let view = engine.view("home").await.unwrap();
    assert_eq!(view.pairing.unwrap().failure.unwrap().reason, reason);
    assert!(failed.hub_id.is_none());
    assert_eq!(platform.setup.load(SeqCst), 0);

    let retry = start(&engine).await;
    engine.confirm("home", &retry).await.unwrap();
    platform.entered.notified().await;
    assert_eq!(platform.cloud_count.load(SeqCst), 2);
    assert_eq!(platform.setup.load(SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn cloud_rejection_preserves_the_committed_attempt_even_with_a_matching_hub_id() {
    let platform = Fake::new();
    *platform.operation.lock().unwrap() = Some(finalizing());
    *platform.rejection.lock().unwrap() = Some(json!({
        "error": "PRECONDITION_FAIL", "message": "Retry after saving.",
        "hubId": "hub-one", "outcome": "COMPLETED"
    }));
    let engine = Commissioning::new(platform.clone());
    let result = engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
        .await;
    assert_eq!(result.err().as_deref(), Some("Retry after saving."));
    assert!(engine.view("home").await.unwrap().operation.is_some());
    assert_eq!(platform.setup.load(SeqCst), 0);
    assert_eq!(platform.count.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn slow_import_uses_the_setup_deadline_and_waits_for_exact_cloud_commit() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let pair = start(&engine).await;
    engine.confirm("home", &pair).await.unwrap();
    platform.entered.notified().await;
    tokio::time::advance(Duration::from_secs(46)).await;
    let status = engine.status("home", &pair).await.unwrap();
    assert!(!status.complete);
    assert_eq!(status.pairing.unwrap().state, "RUNNING");
    tokio::time::advance(Duration::from_secs(15)).await;
    tokio::task::yield_now().await;
    assert!(!engine.status("home", &pair).await.unwrap().complete);
    platform.ready.store(true, SeqCst);
    assert!(engine.status("home", &pair).await.unwrap().complete);
    assert_eq!(platform.connected.load(SeqCst), 1);
}
#[tokio::test(start_paused = true)]
async fn retry_replaces_old_job_and_late_work_cannot_replace_new_attempt() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let old = start(&engine).await;
    engine.confirm("home", &old).await.unwrap();
    platform.entered.notified().await;
    let new = start(&engine).await;
    engine.confirm("home", &new).await.unwrap();
    platform.entered.notified().await;
    tokio::time::advance(Duration::from_secs(65)).await;
    tokio::task::yield_now().await;
    assert!(engine.status("home", &old).await.is_err());
    assert_eq!(
        engine
            .status("home", &new)
            .await
            .unwrap()
            .pairing
            .unwrap()
            .session_id,
        new
    );
}
#[tokio::test]
async fn replacement_login_cannot_confirm_or_read_another_accounts_attempt() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let pair = start(&engine).await;
    *platform.context.lock().unwrap() = "login-two".into();
    assert!(engine.confirm("home", &pair).await.is_err());
    assert!(engine.cancel("home", &pair).await.is_err());
    assert!(engine.view("home").await.unwrap().preparation.is_none());
    assert_eq!(platform.setup.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn local_view_recovers_lost_start_reply_without_restarting_pairing() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let pair = start(&engine).await;
    let preparation = engine.view("home").await.unwrap().preparation.unwrap();
    match &preparation {
        api::HubSetupPreparation::PairingRequired {
            session_id,
            candidate,
            pairing_code,
            ..
        } => {
            assert_eq!(session_id, &pair);
            assert_eq!(candidate.host_id, "host");
            assert_eq!(pairing_code, "123456");
        }
        _ => panic!("expected unconfirmed pairing"),
    }
    assert!(engine
        .view("other-space")
        .await
        .unwrap()
        .preparation
        .is_none());
    tokio::time::advance(Duration::from_secs(60)).await;
    assert_eq!(
        engine.view("home").await.unwrap().preparation,
        Some(preparation)
    );
    assert_eq!(platform.count.load(SeqCst), 1);
    assert_eq!(platform.cloud_count.load(SeqCst), 0);
    engine.confirm("home", &pair).await.unwrap();
    let view = engine.view("home").await.unwrap();
    assert!(view.preparation.is_none());
    assert_eq!(view.pairing.unwrap().host_id.as_deref(), Some("host"));
}

#[tokio::test(start_paused = true)]
async fn recovered_preparation_disappears_after_cancel_or_original_expiry() {
    let engine = Commissioning::new(Fake::new());
    let pair = start(&engine).await;
    engine.cancel("home", &pair).await.unwrap();
    assert!(engine.view("home").await.unwrap().preparation.is_none());
    start(&engine).await;
    tokio::time::advance(Duration::from_secs(121)).await;
    assert!(engine.view("home").await.unwrap().preparation.is_none());
}
#[tokio::test]
async fn tls_peer_must_match_signed_device_proof_before_pairing_or_cloud() {
    let platform = Fake::new();
    platform.wrong_peer.store(true, SeqCst);
    let engine = Commissioning::new(platform.clone());
    assert!(engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None
            }
        )
        .await
        .is_err());
    assert_eq!(platform.count.load(SeqCst), 0);
    assert!(engine.view("home").await.unwrap().preparation.is_none());
    platform.wrong_peer.store(false, SeqCst);
    start(&engine).await;
}

#[tokio::test(start_paused = true)]
async fn failed_cancelled_and_superseded_starts_only_release_their_own_slot() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let begin = || {
        engine.start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
    };
    platform.stall_discovery.store(true, SeqCst);
    let mut old = Box::pin(begin());
    let mut new = Box::pin(begin());
    for pending in [&mut old, &mut new] {
        tokio::select! {
            biased;
            _ = pending => panic!("expected pending discovery"),
            _ = tokio::task::yield_now() => {}
        }
    }
    drop(old);
    assert_eq!(engine.state.lock().unwrap().starts.len(), 1);
    drop(new);
    assert!(engine.state.lock().unwrap().starts.is_empty());
    assert!(begin().await.unwrap_err().contains("timed out"));
    assert!(engine.state.lock().unwrap().starts.is_empty());
    platform.stall_discovery.store(false, SeqCst);
    start(&engine).await;
}

#[tokio::test(start_paused = true)]
async fn expiry_does_not_extend_on_status_polls_and_cloud_failure_allows_fresh_retry() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    platform.fail.store(true, SeqCst);
    let pair = start(&engine).await;
    engine.confirm("home", &pair).await.unwrap();
    tokio::task::yield_now().await;
    assert_eq!(
        engine
            .status("home", &pair)
            .await
            .unwrap()
            .pairing
            .unwrap()
            .state,
        "FAILED"
    );
    platform.fail.store(false, SeqCst);
    let pair = start(&engine).await;
    engine.confirm("home", &pair).await.unwrap();
    platform.entered.notified().await;
    tokio::time::advance(Duration::from_secs(601)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        engine
            .status("home", &pair)
            .await
            .unwrap()
            .pairing
            .unwrap()
            .state,
        "FAILED"
    );
}

#[tokio::test(start_paused = true)]
async fn committed_hub_reconciles_a_lost_response_and_repeated_status_is_idempotent() {
    let platform = Fake::new();
    platform.lost_response.store(true, SeqCst);
    let engine = Commissioning::new(platform.clone());
    let pair = start(&engine).await;
    engine.confirm("home", &pair).await.unwrap();
    platform.entered.notified().await;
    platform.ready.store(true, SeqCst);
    assert!(engine.status("home", &pair).await.unwrap().complete);
    tokio::time::advance(Duration::from_secs(65)).await;
    tokio::task::yield_now().await;
    assert!(engine.status("home", &pair).await.unwrap().complete);
    assert_eq!(platform.connected.load(SeqCst), 1);
    assert!(engine.view("home").await.unwrap().pairing.is_none());
}
#[tokio::test]
async fn signed_proof_rejects_changed_host_space_tls_key_nonce_and_signature() {
    let platform = Fake::new();
    let candidate = Fake::candidate();
    let response = platform
        .lan(
            "login-one",
            &candidate,
            "https://192.168.1.2",
            None,
            "/commission/challenge",
            json!({"nonce":"nonce"}),
            READ_TIMEOUT,
        )
        .await
        .unwrap();
    assert!(proof::verify(&response.body, &response.peer_key, &candidate, "nonce").is_ok());
    let mut missing_env = response.body.clone();
    missing_env.as_object_mut().unwrap().remove("env");
    assert!(proof::verify(&missing_env, &response.peer_key, &candidate, "nonce").is_err());
    let mut wrong_fingerprint = candidate.clone();
    wrong_fingerprint.fingerprint = "ab".repeat(32);
    let mut changed = response.body.clone();
    changed["fingerprint"] = json!(wrong_fingerprint.fingerprint);
    assert!(proof::verify(&changed, &response.peer_key, &wrong_fingerprint, "nonce").is_err());
    for public in [STANDARD.encode([7u8; 32]), STANDARD.encode([0u8; 65])] {
        let mut invalid = candidate.clone();
        invalid.public_key = public;
        invalid.fingerprint = hex::encode(Sha256::digest(
            STANDARD.decode(&invalid.public_key).unwrap(),
        ));
        let mut changed = response.body.clone();
        changed["publicKey"] = json!(invalid.public_key);
        changed["fingerprint"] = json!(invalid.fingerprint);
        assert!(proof::verify(&changed, &response.peer_key, &invalid, "nonce").is_err());
    }
    for (field, value) in [
        ("hostId", json!("other")),
        ("nonce", json!("other")),
        ("signature", json!(STANDARD.encode([0u8; 64]))),
        ("hostTlsSignature", json!(STANDARD.encode([0u8; 64]))),
        ("hostPublicKey", json!({"x":"other","y":"y"})),
        (
            "runtimeSpacePolicy",
            json!({"mode":"single","space":{"tenantId":"tenant","spaceId":"other"}}),
        ),
    ] {
        let mut changed = response.body.clone();
        changed[field] = value;
        assert!(
            proof::verify(&changed, &response.peer_key, &candidate, "nonce").is_err(),
            "{field}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn first_product_hub_setup_rejects_a_hub_owned_by_another_host() {
    let platform = Fake::new();
    *platform.hub_host.lock().unwrap() = "existing-host".into();
    platform.ready.store(true, SeqCst);
    platform.offline.store(true, SeqCst);
    Commissioning::new(platform.clone())
        .setup_product("home", "new-product", &Fake::peer())
        .await
        .unwrap_err();
    assert_eq!(platform.cloud_count.load(SeqCst), 0);
    assert_eq!(platform.count.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn product_setup_uses_existing_hub_or_verifies_its_bound_host_before_pairing() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let mut wrong = Fake::peer();
    wrong.x = "wrong".into();
    assert!(engine.setup_product("home", "host", &wrong).await.is_err());
    assert_eq!(platform.count.load(SeqCst), 0);
    platform.ready.store(true, SeqCst);
    engine
        .setup_product("home", "host", &Fake::peer())
        .await
        .unwrap();
    assert_eq!(platform.count.load(SeqCst), 0);
    assert_eq!(platform.setup.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn product_setup_waits_for_cloud_commit_before_credential_issuance() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let task =
        tokio::spawn(async move { engine.setup_product("home", "host", &Fake::peer()).await });
    platform.entered.notified().await;
    tokio::time::advance(Duration::from_secs(65)).await;
    tokio::task::yield_now().await;
    assert!(!task.is_finished());
    platform.ready.store(true, SeqCst);
    task.await.unwrap().unwrap();
    assert_eq!(platform.count.load(SeqCst), 1);
    assert_eq!(platform.setup.load(SeqCst), 1);
}

fn finalizing() -> api::HubOperation {
    serde_json::from_value(json!({"kind":"SETUP","state":"FAILED","phase":"FINALIZING",
        "hubId":"hub-one","hostId":"host","startedAt":1,
        "failure":{"reason":"Finalization interrupted"}}))
    .unwrap()
}

#[tokio::test(start_paused = true)]
async fn committed_retry_skips_lan_and_pairing_even_when_hub_is_already_ready() {
    let platform = Fake::new();
    platform.ready.store(true, SeqCst);
    platform.offline.store(true, SeqCst);
    *platform.operation.lock().unwrap() = Some(finalizing());
    *platform.cloud_delay.lock().unwrap() = Duration::from_secs(20);
    let engine = Commissioning::new(platform.clone());
    let result = engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
        .await
        .unwrap();
    assert!(
        matches!(result, api::HubSetupStartResponse::Completed { hub_id, .. } if hub_id == "hub-one")
    );
    assert_eq!(platform.count.load(SeqCst), 0);
    assert_eq!(platform.setup.load(SeqCst), 0);
    assert!(engine.view("home").await.unwrap().operation.is_none());
    // Response loss is retried against the same ready Hub without issuing credentials.
    let again = engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        again,
        api::HubSetupStartResponse::Completed { .. }
    ));
}

#[tokio::test(start_paused = true)]
async fn committed_retry_timeout_or_error_keeps_the_saved_operation_retryable() {
    let platform = Fake::new();
    platform.ready.store(true, SeqCst);
    platform.offline.store(true, SeqCst);
    *platform.operation.lock().unwrap() = Some(finalizing());
    *platform.cloud_delay.lock().unwrap() = Duration::from_secs(61);
    let engine = Commissioning::new(platform.clone());
    assert!(engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None
            }
        )
        .await
        .is_err());
    assert!(engine.view("home").await.unwrap().operation.is_some());
    assert_eq!(platform.count.load(SeqCst), 0);
    *platform.cloud_delay.lock().unwrap() = Duration::ZERO;
    platform.fail.store(true, SeqCst);
    assert!(engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None
            }
        )
        .await
        .is_err());
    assert!(engine.view("home").await.unwrap().operation.is_some());
}

#[tokio::test]
async fn committed_retry_rejects_a_different_host_without_cloud_or_lan_work() {
    let platform = Fake::new();
    platform.ready.store(true, SeqCst);
    *platform.operation.lock().unwrap() = Some(finalizing());
    let engine = Commissioning::new(platform.clone());
    assert!(engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "other".into(),
                endpoint: None
            }
        )
        .await
        .is_err());
    assert_eq!(platform.cloud_count.load(SeqCst), 0);
    assert_eq!(platform.count.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn product_setup_continues_committed_work_without_waiting_for_lan() {
    let platform = Fake::new();
    platform.offline.store(true, SeqCst);
    *platform.operation.lock().unwrap() = Some(finalizing());
    let engine = Commissioning::new(platform.clone());
    engine
        .setup_product("home", "host", &Fake::peer())
        .await
        .unwrap();
    assert_eq!(platform.cloud_count.load(SeqCst), 1);
    assert_eq!(platform.count.load(SeqCst), 0);
}

#[tokio::test]
async fn running_finalization_returns_a_cloud_operation_without_a_pairing_session() {
    let platform = Fake::new();
    platform.offline.store(true, SeqCst);
    *platform.operation.lock().unwrap() = Some(finalizing());
    *platform.cloud_outcome.lock().unwrap() = "RUNNING".into();
    let engine = Commissioning::new(platform.clone());
    let result = engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
        .await
        .unwrap();
    assert!(matches!(result, api::HubSetupStartResponse::Running { .. }));
    assert!(engine.state.lock().unwrap().sessions.is_empty());
}

#[tokio::test(start_paused = true)]
async fn committed_completion_retires_the_old_local_pairing_failure() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let session = start(&engine).await;
    platform.fail.store(true, SeqCst);
    engine.confirm("home", &session).await.unwrap();
    tokio::task::yield_now().await;
    let key = ("login-one".to_owned(), "home".to_owned());
    engine.update(&key, &session, |operation| {
        operation.view.state = "FAILED".into();
        operation.view.hub_id = Some("hub-one".into());
    });
    platform.fail.store(false, SeqCst);
    *platform.operation.lock().unwrap() = Some(finalizing());
    let result = engine
        .start(
            "home",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        result,
        api::HubSetupStartResponse::Completed { .. }
    ));
    assert!(engine.view("home").await.unwrap().pairing.is_none());
    assert!(engine.status("home", &session).await.unwrap().complete);
    assert_eq!(platform.connected.load(SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn running_continuation_is_reconciled_by_later_cloud_state_reads() {
    let platform = Fake::new();
    let engine = Commissioning::new(platform.clone());
    let session = start(&engine).await;
    platform.fail.store(true, SeqCst);
    engine.confirm("home", &session).await.unwrap();
    tokio::task::yield_now().await;
    engine.update(
        &("login-one".into(), "home".into()),
        &session,
        |operation| {
            operation.view.state = "FAILED".into();
            operation.view.hub_id = Some("hub-one".into());
        },
    );
    platform.fail.store(false, SeqCst);
    platform.offline.store(true, SeqCst);
    *platform.operation.lock().unwrap() = Some(finalizing());
    *platform.cloud_outcome.lock().unwrap() = "RUNNING".into();
    assert!(matches!(
        engine
            .start(
                "home",
                api::HubSetupStartRequest {
                    host_id: "host".into(),
                    endpoint: None,
                }
            )
            .await
            .unwrap(),
        api::HubSetupStartResponse::Running { .. }
    ));
    assert!(engine.view("home").await.unwrap().operation.is_some());
    *platform.operation.lock().unwrap() = None;
    platform.ready.store(true, SeqCst);
    assert!(engine.view("home").await.unwrap().pairing.is_none());
    assert!(engine.view("home").await.unwrap().pairing.is_none());
    assert_eq!(platform.connected.load(SeqCst), 1);
    assert!(engine.status("home", &session).await.unwrap().complete);
}

#[tokio::test(start_paused = true)]
async fn cloud_completion_waits_for_business_readiness_without_repeating_setup() {
    let platform = Fake::new();
    platform.local_ready.store(false, SeqCst);
    let engine = Commissioning::new(platform.clone());
    let pair = start(&engine).await;
    engine.confirm("home", &pair).await.unwrap();
    platform.entered.notified().await;
    platform.ready.store(true, SeqCst);
    for _ in 0..3 {
        let state = engine.status("home", &pair).await.unwrap();
        assert!(!state.complete);
        assert_eq!(state.pairing.unwrap().phase, "WAITING_FOR_LOCAL");
        assert!(engine.view("home").await.unwrap().pairing.is_some());
    }
    assert_eq!(platform.connected.load(SeqCst), 1);
    assert_eq!(platform.setup.load(SeqCst), 1);
    platform.local_ready.store(true, SeqCst);
    assert!(engine.status("home", &pair).await.unwrap().complete);
    assert_eq!(platform.connected.load(SeqCst), 1);
}

impl Drop for Fake {
    fn drop(&mut self) {
        if self.root.is_dir() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
impl Fake {
    fn reply(&self, verb: &'static str, data: Value) {
        self.replies.lock().unwrap().push_back((verb, data));
    }
    fn expect_preparation(&self) {
        self.reply("status", json!({"action":"NotStarted"}));
        self.reply("prepare", prepared());
    }
    fn sent(&self, verb: &str) -> Vec<Value> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(v, _)| v == verb)
            .map(|(_, i)| i.clone())
            .collect()
    }
}
fn creation_start() -> Value {
    json!({"action":"start","input":{"requestId":"id","hostId":"host","name":"Home","addressId":"address"}})
}
fn prepared() -> Value {
    json!({"action":"SetupRequired","spaceId":"home","hostId":"host","name":"Home"})
}
fn activated() -> Value {
    json!({"action":"Created","spaceId":"home","hostId":"host","hubId":"hub-one","name":"Home"})
}
fn progress() -> Value {
    json!({"action":"continue","requestId":"id","poll":true})
}
async fn create(engine: &Arc<Commissioning>, command: Value) -> Result<Value, String> {
    let output = engine
        .handle("", api::LOCAL_CREATION_TARGET, &command.to_string())
        .await?;
    serde_json::from_str(&output).map_err(|err| err.to_string())
}

#[tokio::test]
async fn abandonment_requires_an_explicit_choice_and_the_original_cancellation() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    for invalid in [
        json!({"action":"abandon","requestId":"r"}),
        json!({"action":"abandon","requestId":" ","operationId":"op"}),
        json!({"action":"abandon","requestId":"r","operationId":" "}),
        json!({"action":"cancel","requestId":"r","operationId":"op"}),
        json!({"action":"abandon","requestId":"r","operationId":"op","force":true}),
    ] {
        assert!(create(&engine, invalid).await.is_err());
    }
    assert!(p.sent("cancel").is_empty());
    let status = json!({"action":"CleanupFailed","spaceId":"home",
        "cleanup":{"operationId":"op","canAbandon":true,"abandoned":false}});
    p.reply("status", status.clone());
    let result = create(&engine, json!({"action":"status","requestId":"r"}))
        .await
        .unwrap();
    assert_eq!(result, status);
    let input = json!({"action":"abandon","requestId":"r","operationId":"op"});
    p.reply(
        "cancel",
        json!({"state":"DELETING_WAITING_FOR_HUB","deleted":false}),
    );
    let padded = json!({"action":"abandon","requestId":" r ","operationId":" op "});
    create(&engine, padded).await.unwrap();
    assert_eq!(p.sent("cancel"), vec![input]);
}

#[tokio::test]
async fn creation_is_account_only_even_when_a_space_is_open() {
    let engine = Commissioning::new(Fake::new());
    assert!(api::LOCAL_TARGETS.contains(&"/local/hub/creation"));
    assert_eq!(
        engine
            .handle(
                "home",
                api::LOCAL_CREATION_TARGET,
                &creation_start().to_string()
            )
            .await
            .unwrap_err(),
        "Space creation must be unscoped"
    );
}

#[tokio::test(start_paused = true)]
async fn creation_one_submit_pairs_once_and_only_activates_after_ready() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    p.expect_preparation();
    let pair = create(&engine, creation_start()).await.unwrap();
    assert_eq!(pair["action"], "PairingRequired");
    assert_eq!(pair["pairingCode"], "123456");
    p.reply("status", prepared());
    assert_eq!(create(&engine, creation_start()).await.unwrap(), pair);
    p.reply("status", prepared());
    let step = json!({"action":"continue","requestId":"id","pairingSession":pair["sessionId"]});
    assert_eq!(create(&engine, step).await.unwrap()["action"], "Waiting");
    p.entered.notified().await;
    p.ready.store(true, SeqCst);
    p.local_ready.store(false, SeqCst);
    p.reply("status", prepared());
    assert_eq!(
        create(&engine, progress()).await.unwrap()["action"],
        "Waiting"
    );
    assert!(p.sent("confirm").is_empty());
    p.local_ready.store(true, SeqCst);
    p.reply("status", prepared());
    p.reply("confirm", activated());
    assert_eq!(create(&engine, progress()).await.unwrap(), activated());
    assert_eq!(p.sent("prepare"), vec![creation_start()["input"].clone()]);
    assert_eq!(p.count.load(SeqCst), 1);
    assert_eq!(p.setup.load(SeqCst), 1);
    assert_eq!(
        p.sent("confirm"),
        vec![json!({"requestId":"id","hostId":"host","spaceId":"home","hubId":"hub-one"})]
    );
}

#[tokio::test]
async fn creation_not_started_rechecks_lan_after_restart_and_cannot_change_input() {
    let p = Fake::new();
    p.reply("status", json!({"action":"NotStarted"}));
    p.reply("prepare", Value::Null);
    p.reply("status", json!({"action":"NotStarted"}));
    assert!(create(&Commissioning::new(p.clone()), creation_start())
        .await
        .is_err());
    let engine = Commissioning::new(p.clone());
    p.offline.store(true, SeqCst);
    p.reply("status", json!({"action":"NotStarted"}));
    assert_eq!(
        create(&engine, creation_start()).await.unwrap_err(),
        "LAN unavailable"
    );
    let mut other = creation_start();
    other["input"]["addressId"] = json!("wrong");
    assert!(create(&engine, other).await.is_err());
    assert_eq!(p.sent("prepare").len(), 1);
    assert_eq!(p.views.load(SeqCst), 0);
    for user in ["login-two", "login-one"] {
        *p.context.lock().unwrap() = user.into();
        p.reply("pending", json!({"action":"Pending","pending":[]}));
        let items = create(&engine, json!({"action":"pending"})).await.unwrap();
        assert_eq!(
            items["pending"].as_array().unwrap().len(),
            usize::from(user == "login-one")
        );
    }
    p.offline.store(false, SeqCst);
    p.expect_preparation();
    assert_eq!(
        create(&engine, creation_start()).await.unwrap()["action"],
        "PairingRequired"
    );
    assert_eq!(p.sent("prepare")[0], p.sent("prepare")[1]);
}

#[tokio::test]
async fn creation_lost_activation_and_status_reopens_without_hub_or_writes() {
    for offline in [true, false] {
        let p = Fake::new();
        p.ready.store(true, SeqCst);
        p.expect_preparation();
        p.reply("confirm", Value::Null);
        p.reply("status", Value::Null);
        assert!(create(&Commissioning::new(p.clone()), creation_start())
            .await
            .is_err());
        let engine = Commissioning::new(p.clone());
        p.offline.store(offline, SeqCst);
        p.ready.store(!offline, SeqCst);
        p.reply("pending", json!({"action":"Pending","pending":[]}));
        let pending = create(&engine, json!({"action":"pending"})).await.unwrap();
        assert_eq!(pending["pending"][0]["requestId"], "id");
        for field in ["spaceId", "hostId", "hubId"] {
            let mut wrong = activated();
            wrong[field] = json!("wrong");
            p.reply("status", wrong);
            assert!(create(&engine, creation_start()).await.is_err());
        }
        for command in [creation_start(), progress()] {
            p.reply("status", activated());
            assert_eq!(create(&engine, command).await.unwrap(), activated());
        }
        assert_eq!(p.views.load(SeqCst), 1);
        assert_eq!(p.sent("prepare").len(), 1);
        assert_eq!(p.sent("confirm").len(), 1);
        assert_eq!(p.count.load(SeqCst), 0);
        p.reply("status", activated());
        create(
            &engine,
            json!({"action":"acknowledge","requestId":"id","hubId":"hub-one","spaceId":"home"}),
        )
        .await
        .unwrap();
        p.reply("pending", json!({"action":"Pending","pending":[]}));
        assert_eq!(
            create(&engine, json!({"action":"pending"})).await.unwrap()["pending"],
            json!([])
        );
    }
}
#[tokio::test]
async fn creation_storage_failure_prevents_any_allocation() {
    let p = Fake::new();
    std::fs::write(&p.root, "blocked").unwrap();
    assert!(create(&Commissioning::new(p.clone()), creation_start())
        .await
        .is_err());
    assert!(p.sent("prepare").is_empty());
    std::fs::remove_file(&p.root).unwrap();
}
#[tokio::test]
async fn creation_unknown_external_id_must_pass_server_input_check() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    for _ in 0..2 {
        p.reply("status", activated());
        p.reply("prepare", Value::Null);
        assert!(create(&engine, creation_start()).await.is_err());
    }
    assert_eq!(p.sent("prepare").len(), 2);
    assert!(p.sent("confirm").is_empty());
}
#[tokio::test]
async fn creation_dedicated_session_stays_ephemeral_and_completed_product_never_pairs_again() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let mut cmd = creation_start();
    cmd["route"] = json!("dedicated");
    cmd["sessionId"] = json!("ble-session");
    *p.observation.lock().unwrap() = json!({"session":{"state":"awaiting_wifi","host":{"hostId":"host","authorizationMode":"spaceSelf","canHostHub":true,"onboardingRequired":true},"authorization":{},"sessionId":"ble-session"}});
    p.expect_preparation();
    let binding = create(&engine, cmd).await.unwrap();
    assert_eq!(binding["action"], "BindingRequired");
    assert_eq!(binding["sessionId"], "ble-session");
    let root = std::fs::read_dir(p.root.join("space-creation"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let file = std::fs::read_dir(root)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(!std::fs::read_to_string(&file)
        .unwrap()
        .contains("ble-session"));
    p.reply("status", Value::Null);
    assert!(create(
        &engine,
        json!({"action":"continue","requestId":"id","productHub":"hub-one"})
    )
    .await
    .is_err());
    let engine = Commissioning::new(p.clone());
    let mut other = activated();
    other["hubId"] = json!("wrong");
    p.reply("status", other);
    assert!(create(&engine, progress()).await.is_err());
    p.reply("status", prepared());
    assert_eq!(
        create(
            &engine,
            json!({"action":"continue","requestId":"id","productHub":"hub-one"})
        )
        .await
        .unwrap()["action"],
        "Waiting"
    );
    p.ready.store(true, SeqCst);
    p.reply("status", prepared());
    p.reply("confirm", activated());
    assert_eq!(create(&engine, progress()).await.unwrap(), activated());
    assert_eq!(p.count.load(SeqCst), 0);
    assert_eq!(p.setup.load(SeqCst), 0);
}

#[tokio::test]
async fn creation_waits_for_verified_running_core_before_allocating_a_space() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let mut command = creation_start();
    command["route"] = json!("install");
    assert!(create(&engine, command).await.is_err());
    let command = creation_start();
    let mut item = json!({"hostId":"host","reachable":true,"authorization":{"hostId":"host","mode":"admin","claim":{"kind":"admin","userIds":["login-one"]}},"info":{"hostId":"other"}});
    for key in ["identity", "relay", "claim"] {
        let mut invalid = item.clone();
        match key {
            "relay" => {
                invalid["route"] = json!("core");
                invalid["info"]["hostId"] = json!("host");
            }
            "claim" => {
                invalid["authorization"]["claim"] = Value::Null;
                invalid["info"]["hostId"] = json!("host");
            }
            _ => (),
        }
        *p.observation.lock().unwrap() = json!({"hosts":[invalid]});
        p.reply("status", json!({"action":"NotStarted"}));
        assert!(create(&engine, command.clone()).await.is_err());
    }
    assert!(p.sent("prepare").is_empty());
    item["info"]["hostId"] = json!("host");
    *p.observation.lock().unwrap() = json!({"hosts":[item]});
    p.installed.store(false, SeqCst);
    for offline in [false, true] {
        p.offline.store(offline, SeqCst);
        p.reply("status", json!({"action":"NotStarted"}));
        assert!(create(&engine, command.clone()).await.is_err());
        assert!(p.sent("prepare").is_empty());
    }
    assert_eq!(p.count.load(SeqCst), 0);
    p.offline.store(false, SeqCst);
    p.installed.store(true, SeqCst);
    p.expect_preparation();
    let pair = create(&engine, command).await.unwrap();
    assert_eq!(pair["action"], "PairingRequired");
    assert_eq!(p.sent("prepare").len(), 1);
    create(
        &engine,
        json!({"action":"declinePairing","requestId":"id","pairingSession":pair["sessionId"]}),
    )
    .await
    .unwrap();
    assert!(engine.view("home").await.unwrap().preparation.is_none());
    assert!(p.sent("cancel").is_empty());
    p.reply("cancel", json!({"state":"DELETED","deleted":true}));
    create(&engine, json!({"action":"cancel","requestId":"id"}))
        .await
        .unwrap();
    p.reply("pending", json!({"action":"Pending","pending":[]}));
    assert_eq!(
        create(&engine, json!({"action":"pending"})).await.unwrap()["pending"],
        json!([])
    );
}

#[tokio::test]
async fn creation_rejects_bad_input_before_allocation_but_never_unpins_an_uncertain_attempt() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let invalid = json!({"status":"error","error":{"code":"BAD_REQUEST","message":"Choose a different address"}});
    p.reply("status", json!({"action":"NotStarted"}));
    p.reply("prepare", invalid.clone());
    let rejected = create(&engine, creation_start()).await.unwrap();
    assert_eq!(rejected["action"], "InputRejected");
    let mut corrected = creation_start();
    corrected["input"]["addressId"] = json!("corrected");
    p.reply("status", json!({"action":"NotStarted"}));
    p.reply("prepare", Value::Null);
    p.reply("status", Value::Null);
    assert!(create(&engine, corrected.clone()).await.is_err());
    p.reply("status", json!({"action":"NotStarted"}));
    p.reply("prepare", invalid);
    assert!(create(&engine, corrected).await.is_err());
    assert!(create(&engine, creation_start()).await.is_err());
    assert_eq!(p.sent("prepare").len(), 3);
}

#[tokio::test]
async fn creation_without_consent_can_only_deliver_a_completed_request() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let mut cmd = creation_start();
    cmd["requireCreated"] = json!(true);
    for state in [json!({"action":"NotStarted"}), prepared()] {
        p.reply("status", state);
        assert!(create(&engine, cmd.clone())
            .await
            .unwrap_err()
            .contains("interactive terminal"));
    }
    assert_eq!(p.views.load(SeqCst), 0);
    assert!(p.sent("prepare").is_empty());
    p.reply("status", activated());
    p.reply("prepare", activated());
    assert_eq!(create(&engine, cmd).await.unwrap(), activated());
    assert_eq!(p.count.load(SeqCst), 0);
    assert!(p.sent("confirm").is_empty());
}

#[test]
fn deployment_proof_requires_the_paired_key_host_and_exact_cloud_probe() {
    let id = host_protocol::signatures::random_id();
    let signed = Fake::signed_probe(&id);
    let peer = Fake::peer();
    proof::verify_host(&signed, &peer, "host", &id).unwrap();
    let other = host_protocol::signatures::public_key(Fake::key().verifying_key());
    assert!(proof::verify_host(&signed, &other, "host", &id).is_err());
    assert!(proof::verify_host(&signed, &peer, "other", &id).is_err());
    assert!(proof::verify_host(&signed, &peer, "host", "other").is_err());
}

#[tokio::test(start_paused = true)]
async fn setup_never_sends_credentials_without_explicit_host_verification() {
    for (reply, expected) in [
        (
            json!({"outcome":"AUTHORIZED","hubId":"hub-one","setupToken":"secret",
            "commissionSessionId":"cs","commissionSessionSecret":"cs-secret"}),
            "Cloud did not verify",
        ),
        (
            json!({"error":"HOST_PROOF_EXPIRED"}),
            "Host authorization expired",
        ),
        (
            json!({"error":"HOST_IDENTITY_CHANGED"}),
            "Host identity changed",
        ),
        (
            json!({"error":"HOST_CONFIRMATION_REQUIRED"}),
            "Confirm the Host identity",
        ),
    ] {
        let platform = Fake::new();
        *platform.rejection.lock().unwrap() = Some(reply);
        let engine = Commissioning::new(platform.clone());
        let pair = start(&engine).await;
        engine.confirm("home", &pair).await.unwrap();
        tokio::task::yield_now().await;
        let failed = engine.status("home", &pair).await.unwrap().pairing.unwrap();
        assert!(failed.failure.unwrap().reason.starts_with(expected));
        assert!(failed.hub_id.is_none());
        assert_eq!(platform.setup.load(SeqCst), 0);
        assert_eq!(platform.cloud_count.load(SeqCst), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn restart_binds_both_requests_to_the_observed_uncommitted_hub() {
    let platform = Fake::new();
    let mut original = finalizing();
    original.phase = api::HubOperationPhase::WaitingForHub;
    original.hub_id = Some("previous-hub".into());
    *platform.operation.lock().unwrap() = Some(original);
    let engine = Commissioning::new(platform.clone());
    let pair = start(&engine).await;
    assert!(platform.sent("/hub/setup/probe").is_empty());
    engine.confirm("home", &pair).await.unwrap();
    platform.entered.notified().await;
    for verb in ["/hub/setup/probe", "/hub/setup/initiate"] {
        let sent = platform.sent(verb);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["replacesHubId"], "previous-hub");
        assert!(sent[0]["hubId"].is_null());
    }
}

#[tokio::test(start_paused = true)]
async fn creation_poll_preserves_host_recovery_instructions_without_restarting_setup() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    p.expect_preparation();
    let pair = create(&engine, creation_start()).await.unwrap();
    *p.rejection.lock().unwrap() = Some(json!({"error":"HOST_IDENTITY_CHANGED"}));
    p.reply("status", prepared());
    let step = json!({"action":"continue","requestId":"id","pairingSession":pair["sessionId"]});
    assert_eq!(create(&engine, step).await.unwrap()["action"], "Waiting");
    tokio::task::yield_now().await;
    p.reply("status", prepared());
    let reason = create(&engine, progress()).await.unwrap_err();
    assert!(reason.starts_with("Host identity changed"), "{reason}");
    assert_eq!(p.cloud_count.load(SeqCst), 1);
    assert_eq!(p.setup.load(SeqCst), 0);
    assert!(p.sent("confirm").is_empty());
}

#[tokio::test(start_paused = true)]
async fn retry_reports_only_the_new_attempt_until_cloud_replacement() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let mut previous = finalizing();
    previous.phase = api::HubOperationPhase::WaitingForHub;
    previous.hub_id = Some("old".into());
    *p.operation.lock().unwrap() = Some(previous.clone());
    p.expect_preparation();
    let pair = create(&engine, creation_start()).await.unwrap();
    let id = pair["sessionId"].as_str().unwrap();
    let view = engine.view("home").await.unwrap();
    assert!(view.preparation.is_some() && view.operation.is_none());
    engine.confirm("home", id).await.unwrap();
    let status = engine.status("home", id).await.unwrap();
    assert!(status.operation.is_none());
    assert_eq!(status.pairing.unwrap().state, "RUNNING");
    p.reply("status", prepared());
    assert_eq!(
        create(&engine, progress()).await.unwrap()["action"],
        "Waiting"
    );
    previous.phase = api::HubOperationPhase::Finalizing;
    *p.operation.lock().unwrap() = Some(previous.clone());
    assert!(engine.view("home").await.unwrap().operation.is_some());
    previous.phase = api::HubOperationPhase::WaitingForHub;
    previous.hub_id = Some("different".into());
    *p.operation.lock().unwrap() = Some(previous);
    assert!(engine.status("home", id).await.unwrap().operation.is_some());
}

#[tokio::test(start_paused = true)]
async fn automatic_product_setup_does_not_interrupt_a_running_or_local_attempt() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let mut running = finalizing();
    running.phase = api::HubOperationPhase::WaitingForHub;
    running.state = api::HubOperationState::Running;
    running.failure = None;
    *p.operation.lock().unwrap() = Some(running);
    assert!(engine
        .setup_product("home", "host", &Fake::peer())
        .await
        .is_err());
    assert_eq!(p.count.load(SeqCst), 0);
    *p.operation.lock().unwrap() = None;
    let id = start(&engine).await;
    assert!(engine
        .setup_product("home", "host", &Fake::peer())
        .await
        .is_err());
    assert!(engine.state.lock().unwrap().sessions.contains_key(&id));
    assert!(p.sent("/hub/setup/probe").is_empty());

    tokio::time::advance(Duration::from_secs(601)).await;
    let request = || api::HubSetupStartRequest {
        host_id: "host".into(),
        endpoint: None,
    };
    let mut failed = finalizing();
    failed.phase = api::HubOperationPhase::WaitingForHub;
    *p.operation.lock().unwrap() = Some(failed);
    let product = Fake::peer();
    assert!(engine
        .start_pinned("home", request(), Some((&product, None)))
        .await
        .is_err());
    assert!(engine
        .start_pinned("home", request(), Some((&product, Some("hub-other"))))
        .await
        .is_err());
    assert!(engine
        .start_pinned("home", request(), Some((&product, Some("hub-one"))))
        .await
        .is_ok());
    assert!(!engine.state.lock().unwrap().sessions.contains_key(&id));
}

#[tokio::test(start_paused = true)]
async fn creation_can_retry_saved_finalization_without_reissuing_credentials() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    *p.operation.lock().unwrap() = Some(finalizing());
    *p.cloud_outcome.lock().unwrap() = "RUNNING".into();
    p.expect_preparation();
    assert_eq!(
        create(&engine, creation_start()).await.unwrap()["action"],
        "Waiting"
    );
    p.reply("status", prepared());
    assert!(create(&engine, progress()).await.is_err());
    *p.cloud_outcome.lock().unwrap() = "COMPLETED".into();
    let engine = Commissioning::new(p.clone());
    p.reply("status", prepared());
    assert_eq!(
        create(&engine, creation_start()).await.unwrap()["action"],
        "Waiting"
    );
    p.reply("status", prepared());
    p.reply("confirm", activated());
    assert_eq!(create(&engine, progress()).await.unwrap(), activated());
    assert_eq!(p.sent("/hub/setup/initiate").len(), 2);
    assert!(p.sent("/hub/setup/probe").is_empty());
    assert_eq!(p.count.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn unpublished_testing_hub_keeps_its_scope_purpose_on_resume() {
    let p = Fake::new();
    *p.operation.lock().unwrap() = Some(finalizing());
    *p.cloud_outcome.lock().unwrap() = "RUNNING".into();
    Commissioning::new(p.clone())
        .start(
            "test-alice",
            api::HubSetupStartRequest {
                host_id: "host".into(),
                endpoint: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(p.sent("/hub/setup/initiate")[0]["isTest"], true);
}

#[tokio::test]
async fn core_without_verified_host_access_never_allocates_a_space() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    for kind in [
        "unclaimed",
        "denied",
        "changed",
        "relay",
        "otherAdmin",
        "staleInfo",
    ] {
        let mut row = json!({"hostId":"host","reachable":true,"authorization":{"hostId":"host",
            "mode":"admin","claim":{"kind":"admin","userIds":["login-one"]}},"info":{"hostId":"host"}});
        match kind {
            "otherAdmin" => row["authorization"]["claim"]["userIds"] = json!(["other"]),
            "staleInfo" => row["infoError"] = json!("unauthorized"),
            "unclaimed" => row["authorization"]["claim"] = Value::Null,
            "denied" => row["info"] = Value::Null,
            "changed" => row["identityUnverified"] = json!(true),
            _ => row["route"] = json!("core"),
        }
        *p.observation.lock().unwrap() = json!({"hosts":[row]});
        p.reply("status", json!({"action":"NotStarted"}));
        assert!(create(&engine, creation_start()).await.is_err(), "{kind}");
    }
    assert!(p.sent("prepare").is_empty());
}

#[test]
fn host_verification_rejects_claim_exchange_environment_changes_and_expiry() {
    let id = host_protocol::signatures::random_id();
    for kind in ["exchange", "environment", "expired"] {
        let signed = Fake::signed_probe_with(&id, |body| match kind {
            "exchange" => body["exchangeKeyHash"] = json!(host_protocol::signatures::random_id()),
            "environment" => {
                body["status"]["env"] = json!(if RuntimeEnv::current() == RuntimeEnv::Prod {
                    "dev"
                } else {
                    "prod"
                })
            }
            _ => {
                body["iat"] = json!(now_ms() / 1000 - 100);
                body["exp"] = json!(now_ms() / 1000 - 40);
            }
        });
        assert!(
            proof::verify_host(&signed, &Fake::peer(), "host", &id).is_err(),
            "{kind}"
        );
    }
}

#[tokio::test]
async fn phone_without_a_receipt_rediscovers_the_original_unbound_host_before_resuming() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let row = json!({"hostId":"host","reachable":true,"canHostHub":true,"claimable":true,
        "authorization":{"hostId":"host","mode":"spaceSelf","claim":null}});
    for hosts in [
        json!([]),
        json!([row, row]),
        json!([{"canHostHub":false,"hostId":"host","reachable":true,
        "authorization":{"hostId":"host","mode":"spaceSelf","claim":null}}]),
    ] {
        *p.observation.lock().unwrap() = json!({"hosts":hosts});
        p.reply("status", prepared());
        assert!(create(&engine, creation_start()).await.is_err());
    }
    assert!(p.sent("prepare").is_empty());
    *p.observation.lock().unwrap() = json!({"hosts":[row]});
    p.reply("status", prepared());
    p.reply("prepare", prepared());
    assert_eq!(
        create(&engine, creation_start()).await.unwrap()["action"],
        "BindingRequired"
    );
    p.reply("status", prepared());
    let reopened = Commissioning::new(p.clone());
    assert_eq!(
        create(&reopened, creation_start()).await.unwrap()["action"],
        "BindingRequired"
    );
    assert_eq!(p.sent("prepare").len(), 1);
    assert_eq!(p.count.load(SeqCst), 0);
}
#[tokio::test]
async fn select_one_unbound_appliance_without_allocating_a_space_or_starting_a_hub() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let key = host_protocol::signatures::key_id(Fake::host_key().verifying_key());
    let cmd = json!({"action":"selectAppliance","hostId":"host","hostKeyId":key,"generation":"generation"});
    let proof = Fake::signed_probe_with(&host_protocol::signatures::random_id(), |v| {
        v["status"]["mode"] = json!("spaceDep");
        v["status"]["claim"] = Value::Null;
        v["deviceBinding"] = json!({"version":1,"generation":"generation","env":RuntimeEnv::current(),
            "host":{"id":"host","keyId":key},"client":{"id":"screen","keyId":"screen-key"},"space":null});
    });
    let row = json!({"authorization":host_protocol::signatures::jws_payload_json(&proof).unwrap()["status"],
        "hostId":"host","reachable":true,"claimable":true,"challenge":proof,"canHostHub":true});
    *p.observation.lock().unwrap() = json!({"hosts":[row]});
    let result = create(&engine, cmd.clone()).await.unwrap();
    assert_eq!(result["action"], "ApplianceSelected");
    assert_eq!(result["podId"], "screen");
    let mut swapped = cmd.clone();
    swapped["generation"] = json!("reset");
    assert!(create(&engine, swapped).await.is_err());
    for (field, value) in [
        ("canHostHub", json!(false)),
        ("canHostHub", Value::Null),
        ("claimable", json!(false)),
        ("challenge", json!("bad")),
        ("identityUnverified", json!(true)),
    ] {
        let mut invalid = row.clone();
        invalid[field] = value;
        *p.observation.lock().unwrap() = json!({"hosts":[invalid]});
        assert!(create(&engine, cmd.clone()).await.is_err());
    }
    assert!(p.calls.lock().unwrap().is_empty());
    assert_eq!(p.count.load(SeqCst), 0);
}

#[tokio::test]
async fn preflight_isolates_hosts_and_rechecks_access_before_allocation() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let good = p.observation.lock().unwrap()["hosts"][0].clone();
    let bad = json!({"hostId":"bad","reachable":true,"authorization":{"hostId":"bad","mode":"admin","claim":{"kind":"admin","userIds":["login-one"]}},"info":{"hostId":"bad"}});
    *p.observation.lock().unwrap() = json!({"hosts":[good,bad]});
    p.reply("pending", json!({"action":"Pending","pending":[]}));
    let result = create(&engine, json!({"action":"preflight"}))
        .await
        .unwrap();
    assert_eq!(result["hosts"][0]["reason"], "inspectionFailed");
    assert_eq!(result["hosts"][1]["action"], "create");
    *p.observation.lock().unwrap() = json!({"hosts":[good,good]});
    p.reply(
        "pending",
        json!({"action":"Pending","pending":[{"requestId":"saved","hostId":"host"}]}),
    );
    let result = create(&engine, json!({"action":"preflight","hostId":"host"}))
        .await
        .unwrap();
    assert_eq!(result["hosts"][0]["reason"], "ambiguousHost");
    assert_eq!(result["hosts"][0]["action"], "resume");
    let mut denied = good;
    denied["info"] = Value::Null;
    denied["infoError"] = json!("unauthorized");
    *p.observation.lock().unwrap() = json!({"hosts":[denied]});
    p.reply("status", json!({"action":"NotStarted"}));
    assert!(create(&engine, creation_start()).await.is_err());
    assert!(p.sent("prepare").is_empty());
}
