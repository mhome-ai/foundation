use super::*;
use crate::{Account, Cloud, CloudEndpoints, CloudError, CloudResponse};

#[async_trait]
impl Cloud for Fake {
    async fn account(&self) -> Option<Account> {
        Some(Account {
            context: "http-session".into(),
            user_id: self.context.lock().unwrap().clone(),
            user_name: "owner".into(),
            spaces: vec![],
            active_space_id: None,
        })
    }
    async fn post_json(
        &self,
        context: &str,
        path: &str,
        space: Option<&str>,
        body: &str,
    ) -> Result<CloudResponse, CloudError> {
        assert_eq!(context, "http-session");
        assert!(space.is_none());
        let (expected, reply) = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected authority request");
        assert_eq!(expected, path);
        self.calls
            .lock()
            .unwrap()
            .push((path.to_owned(), serde_json::from_str(body).unwrap()));
        if reply.is_null() {
            return Err(CloudError::Unreachable("Reply lost".into()));
        }
        Ok(CloudResponse {
            status: 200,
            body: reply.to_string(),
        })
    }
    async fn cloud_endpoints(&self) -> CloudEndpoints {
        unreachable!()
    }
    async fn client_id(&self) -> Option<String> {
        unreachable!()
    }
}

const REQUEST: &str = "4c910f78-5107-4250-8243-d108597be59c";
fn local_ready(setup: &creation::AppliancePlan) -> onboard_api::Status {
    serde_json::from_value(json!({
        "plan": setup.plan(), "phase":"hub", "state":"needsInput",
        "components":[{"role":"host","state":"confirmed"},{"role":"pod","state":"pending"}],
        "reason":"space_activation_required","firstHubId":"hub-one","updatedAtMs":1795000000123u64
    }))
    .unwrap()
}

#[tokio::test]
async fn early_device_retry_keeps_the_original_confirmation_available() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let setup = start(&p, &engine).await;
    let mut status = local_ready(&setup);
    status.state = onboard_api::State::RecoveryRequired;
    status.reason = Some("hub_setup_unconfirmed".into());
    p.ready.store(true, SeqCst);
    assert!(!engine.confirm_appliance_hub(&setup, &status).await.unwrap());
    status.reason = Some("space_activation_unconfirmed".into());
    p.local_ready.store(false, SeqCst);
    assert!(!engine.confirm_appliance_hub(&setup, &status).await.unwrap());
    p.local_ready.store(true, SeqCst);
    p.reply(APPROVAL, json!({"plan":setup.plan()}));
    p.reply("confirm", Value::Null);
    p.reply("status", activated());
    assert!(engine.confirm_appliance_hub(&setup, &status).await.unwrap());
    assert_eq!(p.sent("confirm").len(), 1);
    assert!(p.sent("/hub/setup/initiate").is_empty());
}

#[tokio::test]
async fn only_the_exact_authorized_local_ready_status_can_request_activation() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let setup = start(&p, &engine).await;
    p.ready.store(true, SeqCst);
    let mut status = local_ready(&setup);
    status.plan.operation_id = "f".repeat(32);
    assert!(engine.confirm_appliance_hub(&setup, &status).await.is_err());
    status = local_ready(&setup);
    status.first_hub_id = None;
    assert!(engine.confirm_appliance_hub(&setup, &status).await.is_err());
    status = local_ready(&setup);
    status.first_hub_id = Some("another-hub".into());
    assert!(engine.confirm_appliance_hub(&setup, &status).await.is_err());
    status = local_ready(&setup);
    status.state = onboard_api::State::NeedsAuthorization;
    status.reason = Some("authorization_required".into());
    assert!(!engine.confirm_appliance_hub(&setup, &status).await.unwrap());
    assert!(p.sent("confirm").is_empty());
}

fn fresh(name: &str) -> creation::ApplianceRequest<'_> {
    creation::ApplianceRequest::Create {
        request_id: REQUEST,
        name,
        address_id: "address",
    }
}
const APPROVAL: &str = "/onboard/authority/approval";

fn paired(p: &Fake, bound: bool) -> onboard_api::control::PublicDescription {
    use host_protocol::signatures::{key_id, random_id};
    let key = Fake::host_key();
    let host = json!({"id":"host","keyId":key_id(key.verifying_key())});
    let pod = json!({"id":"screen","keyId":key_id(Fake::key().verifying_key())});
    let generation = "1".repeat(32);
    let space = if bound {
        json!({"tenantId":"tenant","spaceId":"home"})
    } else {
        Value::Null
    };
    let proof = Fake::signed_probe_with(&random_id(), |v| {
        v["status"]["mode"] = json!("spaceDep");
        v["status"]["generation"] = json!(generation);
        v["status"]["claim"] = if bound {
            json!({"kind":"space","space":space})
        } else {
            Value::Null
        };
        v["deviceBinding"] = json!({"version":1,"generation":generation,"env":RuntimeEnv::current(),
            "host":host,"client":pod,"space":space});
    });
    *p.observation.lock().unwrap() = json!({"hosts":[{"hostId":"host","reachable":true,"claimable":!bound,
        "authorization":host_protocol::signatures::jws_payload_json(&proof).unwrap()["status"],
        "challenge":proof,"canHostHub":!bound}]});
    serde_json::from_value(json!({
        "rootPublicPoint":hex::encode(key.verifying_key().to_sec1_point(false).as_bytes()),
        "product":{"protocolVersion":1,"environment":RuntimeEnv::current(),"identity":host,
        "ownership":"space","generation":generation,"canHostHub":true,
        "components":[{"role":"host","identity":host},{"role":"pod","identity":pod}],
        "network":{"owner":"product","lan":true,"ble":true}}
    }))
    .unwrap()
}

fn intent() -> Value {
    json!({"intentId":host_protocol::signatures::random_id(),"space":{"tenantId":"tenant","spaceId":"home"}})
}

async fn start(p: &Arc<Fake>, engine: &Arc<Commissioning>) -> creation::AppliancePlan {
    let target = paired(p, false);
    p.reply(APPROVAL, json!({"plan":null}));
    p.expect_preparation();
    p.reply(crate::first_hub::BEGIN, intent());
    engine
        .prepare_appliance("login-one", p.clone(), &target, fresh("Home"))
        .await
        .unwrap()
}

#[tokio::test]
async fn paired_lan_first_hub_does_not_send_wifi_or_start_another_hub() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let setup = start(&p, &engine).await;
    let plan = setup.plan();
    assert_eq!(plan.operation_id, REQUEST.replace('-', ""));
    assert_eq!(plan.hub, onboard_api::Hub::First);
    assert_eq!(plan.space.space_id, "home");
    assert_eq!(
        p.sent(crate::first_hub::BEGIN),
        vec![
            json!({"hostId":"host","hostPublicKey":Fake::peer(),"spaceId":"home","env":RuntimeEnv::current()})
        ]
    );
    assert!(p.sent("/hub/setup/initiate").is_empty());
    assert_eq!(p.sent("prepare").len(), 1);
    // The original request must not fall through to standalone pairing.
    assert!(
        create(&engine, json!({"action":"continue","requestId":REQUEST}))
            .await
            .is_err()
    );
    assert!(create(&engine,json!({"action":"start","input":{"hostId":"host","name":"Home","addressId":"address","requestId":REQUEST},
        "route":{"appliance":{"digest":plan.descriptor_digest}}})).await.is_err());

    for (ready, local) in [(false, false), (true, false), (true, true)] {
        p.ready.store(ready, SeqCst);
        p.local_ready.store(local, SeqCst);
        if local {
            p.reply(APPROVAL, json!({"plan":plan}));
            p.reply("confirm", Value::Null);
            p.reply("status", activated());
        }
        assert_eq!(
            engine
                .confirm_appliance_hub(&setup, &local_ready(&setup))
                .await
                .unwrap(),
            local
        );
    }
    assert_eq!(p.sent("confirm").len(), 1);
    assert!(p.sent("/hub/setup/initiate").is_empty());
    assert_eq!(p.count.load(SeqCst), 0);
    assert!(p.replies.lock().unwrap().is_empty());
}

#[tokio::test]
async fn failed_hub_setup_stops_waiting_without_confirming_the_space() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let setup = start(&p, &engine).await;
    *p.operation.lock().unwrap() = Some(finalizing());
    for ready in [false, true] {
        p.ready.store(ready, SeqCst);
        assert_eq!(
            engine
                .confirm_appliance_hub(&setup, &local_ready(&setup))
                .await
                .unwrap_err(),
            "Hub setup failed. Retry setup."
        );
    }
    assert!(p.sent("confirm").is_empty());
}

#[tokio::test]
async fn original_approval_resumes_from_a_second_phone_even_after_activation() {
    let p = Fake::new();
    let setup = start(&p, &Commissioning::new(p.clone())).await;
    for state in [prepared(), activated()] {
        let phone = Fake::new();
        let product = paired(&phone, true);
        let engine = Commissioning::new(phone.clone());
        phone.reply(APPROVAL, json!({"plan":setup.plan()}));
        phone.reply("status", state.clone());
        *phone.observation.lock().unwrap() = json!({"hosts":[]});
        let recovered = engine
            .prepare_appliance(
                "login-one",
                phone.clone(),
                &product,
                creation::ApplianceRequest::Resume,
            )
            .await
            .unwrap();
        assert_eq!(recovered.plan(), setup.plan());
        assert!(phone.sent(crate::first_hub::BEGIN).is_empty());
        assert!(phone.sent("prepare").is_empty());
        phone.ready.store(true, SeqCst);
        phone.reply(APPROVAL, json!({"plan":setup.plan()}));
        phone.reply("confirm", activated());
        assert!(engine
            .confirm_appliance_hub(&recovered, &local_ready(&recovered))
            .await
            .unwrap());
        *phone.context.lock().unwrap() = "login-two".into();
        assert!(engine
            .confirm_appliance_hub(&recovered, &local_ready(&recovered))
            .await
            .is_err());
    }
}

#[tokio::test]
async fn failures_and_other_installations_never_grant_fresh_intent() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let paired_device = paired(&p, false);
    let try_start = |d| engine.prepare_appliance("login-one", p.clone(), d, fresh("Home"));
    for id in [
        REQUEST.to_uppercase(),
        REQUEST.replace('-', ""),
        "invalid".into(),
    ] {
        assert!(engine
            .prepare_appliance(
                "login-one",
                p.clone(),
                &paired_device,
                creation::ApplianceRequest::Create {
                    request_id: &id,
                    name: "Home",
                    address_id: "address"
                }
            )
            .await
            .is_err());
    }
    let mut invalid = paired_device.clone();
    invalid.product.components[1].identity.key_id = invalid.product.identity.key_id.clone();
    assert!(try_start(&invalid).await.is_err());
    let mut invalid = paired_device.clone();
    invalid.product.generation = "2".repeat(31);
    assert!(try_start(&invalid).await.is_err());
    let mut invalid = paired_device.clone();
    invalid.product.can_host_hub = false;
    assert!(try_start(&invalid).await.is_err());
    assert!(p.calls.lock().unwrap().is_empty());
    for reply in [json!({}), Value::Null, json!({"plan":{}})] {
        p.reply(APPROVAL, reply);
        assert!(try_start(&paired_device).await.is_err());
    }
    let bound = paired(&p, true);
    p.reply(APPROVAL, json!({"plan":null}));
    assert!(engine
        .prepare_appliance(
            "login-one",
            p.clone(),
            &bound,
            creation::ApplianceRequest::Resume
        )
        .await
        .is_err());
    let host = &bound.product.components[0].identity;
    assert!(create(&engine,json!({"action":"selectAppliance","hostId":host.id,"hostKeyId":host.key_id,"generation":bound.product.generation})).await.is_err());
    assert!(p.sent("prepare").is_empty());
    assert!(p.sent(crate::first_hub::BEGIN).is_empty());
}

#[tokio::test]
async fn explicit_retry_reuses_the_request_after_lost_begin_and_rejects_changed_input() {
    let p = Fake::new();
    let engine = Commissioning::new(p.clone());
    let target = paired(&p, false);
    p.reply(APPROVAL, json!({"plan":null}));
    p.expect_preparation();
    p.reply(crate::first_hub::BEGIN, Value::Null);
    assert!(engine
        .prepare_appliance("login-one", p.clone(), &target, fresh("Home"))
        .await
        .is_err());
    p.reply(APPROVAL, json!({"plan":null}));
    assert!(engine
        .prepare_appliance("login-one", p.clone(), &target, fresh("Other"))
        .await
        .is_err());
    p.reply(APPROVAL, json!({"plan":null}));
    p.reply("status", prepared());
    p.reply(crate::first_hub::BEGIN, intent());
    let setup = engine
        .prepare_appliance("login-one", p.clone(), &target, fresh("Home"))
        .await
        .unwrap();
    assert_eq!(p.sent("prepare").len(), 1);
    let calls = p.sent(crate::first_hub::BEGIN);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    p.ready.store(true, SeqCst);
    let mut other = setup.plan().clone();
    other.operation_id = "3".repeat(32);
    p.reply(APPROVAL, json!({"plan":other}));
    assert!(engine
        .confirm_appliance_hub(&setup, &local_ready(&setup))
        .await
        .is_err());
    assert!(p.sent("confirm").is_empty());
}
