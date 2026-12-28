use super::*;
use crate::{
    file_gateway::{DirectReadGrant, FileGateway},
    p2p_transport::{P2pErrorKind, P2pServerLimits},
    signatures::{new_key, public_key},
};
use axum::{
    body::Body,
    http::{Method, Request, Response, StatusCode},
};
use futures_util::future::join_all;
use rustls::pki_types::{pem::PemObject, PrivateKeyDer};
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Notify;

fn config() -> P2pTransportConfig {
    let mut cfg = P2pTransportConfig::default();
    cfg.ice.include_loopback = true;
    cfg.ice.allow_ipv6 = false;
    cfg
}
fn phone() -> core_api::client_identity::AuthenticatedClient {
    core_api::client_identity::AuthenticatedClient {
        app_client_id: Some(
            core_api::client_object_id::app_client_id(
                "tenant",
                "user",
                "800ac07c-2096-44be-b72e-fe9a057aa6c8",
            )
            .unwrap(),
        ),
        principal: core_api::client_identity::ClientPrincipal::User {
            user_id: "user".into(),
        },
        credential_id: None,
    }
}
fn target() -> ContentTarget {
    ContentTarget {
        space_id: "home".into(),
        hub_id: "living-room".into(),
        hub_generation: "42".into(),
    }
}
fn grant(pin: &PublicKey, id: &str) -> DirectReadGrant {
    DirectReadGrant {
        path: format!("/artifact/v1/proxy/{id}"),
        lease: Some("lease".into()),
        expires_at_unix_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
            + 60_000,
        target: target(),
        host_public_key: pin.clone(),
    }
}
fn wire(s: ContentSignal) -> ContentSignal {
    let encoded = serde_json::to_vec(&s).unwrap();
    serde_json::from_slice(&encoded).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_gateway_multiplexes_real_reads_with_isolated_authority() {
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let key = new_key();
    let pin = public_key(key.verifying_key());
    let (pem, private) = crate::tls::certificate(&key).unwrap();
    let der = PrivateKeyDer::from_pem_slice(private.as_bytes()).unwrap();
    let signer = rustls::crypto::ring::sign::any_supported_type(&der).unwrap();
    let cfg = config();
    let shutdown = CancellationToken::new();
    let channel = owner.content_channel(target(), pin.clone()).unwrap();
    let offered = AtomicUsize::new(0);
    let calls = Arc::new(AtomicUsize::new(0));
    let blocked = Arc::new(Notify::new());
    let server_task = std::sync::OnceLock::new();
    let exchange = |offer| async {
        offered.fetch_add(1, Ordering::SeqCst);
        let (reply, host) = answer(
            "tenant",
            &phone(),
            &target(),
            wire(offer),
            &cfg,
            &P2pServerLimits::default(),
        )
        .await?;
        let (pem, signer, cancel, calls, blocked) = (
            pem.clone(),
            signer.clone(),
            shutdown.clone(),
            calls.clone(),
            blocked.clone(),
        );
        server_task
            .set(tokio::spawn(async move {
                host.serve(pem.as_bytes(), signer, cancel, move |client, req: Request<Body>| {
                    assert_eq!(*client, phone());
                    let blocked = blocked.clone();
                    calls.fetch_add(1, Ordering::SeqCst);
                    async move {
                        let path = req.uri().path();
                        if path == "/artifact/v1/content/signed.token" {
                            assert!(!req.headers().contains_key("authorization"));
                            return Response::new(Body::from("stored"));
                        }
                        if req.headers().get("authorization").unwrap() != "Bearer lease" {
                            return Response::builder().status(401).body(Body::empty()).unwrap();
                        }
                        assert!(!req.headers().contains_key("cookie"));
                        if path.ends_with("/redirect") {
                            return Response::builder()
                                .status(302)
                                .header("location", "https://example.invalid/")
                                .body(Body::empty())
                                .unwrap();
                        }
                        if path.ends_with("/stream") {
                            let chunks = async_stream::stream! {
                                yield Ok::<_,std::io::Error>(bytes::Bytes::from_static(b"first"));
                                std::future::pending::<()>().await;
                            };
                            return Response::new(Body::from_stream(chunks));
                        }
                        if path.ends_with("/missing") {
                            return Response::builder().status(404).body(Body::empty()).unwrap();
                        }
                        if path.ends_with("/pending") {
                            blocked.notify_one();
                            return std::future::pending().await;
                        }
                        if req.method() == Method::HEAD {
                            return Response::builder()
                                .header("content-length", "10")
                                .body(Body::empty())
                                .unwrap();
                        }
                        if let Some(range) = req.headers().get("range") {
                            assert_eq!(range, "bytes=2-5");
                            assert_eq!(req.headers()["if-range"], "tag");
                            return Response::builder()
                                .status(206)
                                .header("content-range", "bytes 2-5/10")
                                .header("set-cookie", "not-forwarded")
                                .body(Body::from("2345"))
                                .unwrap();
                        }
                        Response::new(Body::from(path.to_owned()))
                    }
                })
                .await
            }))
            .unwrap();
        Ok(wire(reply))
    };
    let ready = join_all((0..32).map(|_| async {
        let request_channel = owner.content_channel(target(), pin.clone()).unwrap();
        request_channel
            .select_read_route(None, &cfg, exchange)
            .await
    }))
    .await;
    for r in ready {
        assert_eq!(r.unwrap(), ReadRoute::P2p);
    }
    assert_eq!(offered.load(Ordering::SeqCst), 1);
    let file = |id: &str| crate::file_gateway::FileGrant {
        url: format!("https://192.168.1.2:3210/artifact/v1/proxy/{id}"),
        host_public_key: pin.clone(),
        expires_at_unix_ms: grant(&pin, id).expires_at_unix_ms,
        headers: [("Authorization".to_owned(), "Bearer lease".to_owned())].into(),
        method: None,
        storage_prefix: false,
    };
    let cached = |_, _| async { panic!("a connected channel must not signal again") };
    let batch = files
        .register_remote_many(&owner, "home", vec![file("session")], cached)
        .await
        .unwrap();
    assert!(files.renew(&owner, &batch[0], file("other")).await.is_err());
    files
        .renew(&owner, &batch[0], file("session"))
        .await
        .unwrap();
    assert!(files
        .register_remote_many(&owner, "away", vec![file("session")], cached)
        .await
        .is_err());
    files.release(&owner, &batch[0]);
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap();
    let register = |g| {
        files
            .register_direct_many(&owner, &channel, vec![g])
            .unwrap()
            .remove(0)
    };
    let urls = files
        .register_direct_many(
            &owner,
            &channel,
            (0..32).map(|i| grant(&pin, &format!("read_{i}"))).collect(),
        )
        .unwrap();
    let reads = join_all(urls.iter().map(|u| http.get(u).send())).await;
    for (i, response) in reads.into_iter().enumerate() {
        assert_eq!(
            response.unwrap().text().await.unwrap(),
            format!("/artifact/v1/proxy/read_{i}")
        );
    }
    let url = &urls[0];
    assert_eq!(
        http.head(url).send().await.unwrap().headers()["content-length"],
        "10"
    );
    let response = http
        .get(url)
        .header("range", "bytes=2-5")
        .header("if-range", "tag")
        .header("authorization", "Bearer override")
        .header("cookie", "secret")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()["content-range"], "bytes 2-5/10");
    assert!(!response.headers().contains_key("set-cookie"));
    assert_eq!(response.text().await.unwrap(), "2345");

    let mut stored = grant(&pin, "unused");
    stored.path = "/artifact/v1/content/signed.token".into();
    stored.lease = None;
    assert_eq!(
        http.get(register(stored))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
        "stored"
    );

    let before = calls.load(Ordering::SeqCst);
    for req in [
        http.get(format!("{url}?x=1")),
        http.get(format!("{url}/file")),
        http.post(url),
    ] {
        assert_eq!(req.send().await.unwrap().status(), StatusCode::BAD_GATEWAY);
    }
    assert_eq!(before, calls.load(Ordering::SeqCst));
    let mut wrong = grant(&pin, "read_0");
    wrong.target.hub_generation = "43".into();
    assert!(files
        .register_direct_many(&owner, &channel, vec![grant(&pin, "valid"), wrong])
        .is_err());
    assert!(files
        .register_direct_many(&owner.child(), &channel, vec![grant(&pin, "foreign")])
        .is_err());
    assert!(files
        .register_direct_many(
            &owner,
            &channel,
            vec![grant(&public_key(new_key().verifying_key()), "foreign")]
        )
        .is_err());
    assert!(files
        .renew_direct(&owner, url, &channel, grant(&pin, "read_1"))
        .is_err());
    let mut expired = grant(&pin, "read_0");
    expired.expires_at_unix_ms = 0;
    assert!(files.renew_direct(&owner, url, &channel, expired).is_err());
    let mut stale = grant(&pin, "read_0");
    stale.lease = Some("expired".into());
    files.renew_direct(&owner, url, &channel, stale).unwrap();
    assert_eq!(http.get(url).send().await.unwrap().status(), 401);
    files
        .renew_direct(&owner, url, &channel, grant(&pin, "read_0"))
        .unwrap();
    assert_eq!(
        http.get(register(grant(&pin, "missing")))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        http.get(register(grant(&pin, "redirect")))
            .send()
            .await
            .unwrap()
            .status(),
        502
    );
    let streaming = register(grant(&pin, "stream"));
    let mut body = http.get(&streaming).send().await.unwrap();
    assert_eq!(body.chunk().await.unwrap().unwrap().as_ref(), b"first");
    files.release(&owner, &streaming);
    assert!(tokio::time::timeout(Duration::from_secs(2), body.chunk())
        .await
        .unwrap()
        .is_err());
    let pending = register(grant(&pin, "pending"));
    let read = tokio::spawn(http.get(&pending).send());
    tokio::time::timeout(Duration::from_secs(3), blocked.notified())
        .await
        .unwrap();
    files.release(&owner, &pending);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), read)
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .status(),
        502
    );
    assert_eq!(http.get(url).send().await.unwrap().status(), 200);
    files.release(&owner, url);
    assert_eq!(http.get(url).send().await.unwrap().status(), 502);
    assert_eq!(http.get(&urls[1]).send().await.unwrap().status(), 200);
    owner.retire();
    assert!(!channel.is_ready());
    assert_eq!(http.get(&urls[1]).send().await.unwrap().status(), 502);
    assert_eq!(offered.load(Ordering::SeqCst), 1);
    shutdown.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(6), server_task.into_inner().unwrap())
        .await
        .unwrap()
        .unwrap();
    files.stop().await;
}

#[tokio::test]
async fn rejected_exchange_is_shared_and_never_replays_automatically() {
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let channel = owner
        .content_channel(target(), public_key(new_key().verifying_key()))
        .unwrap();
    let calls = AtomicUsize::new(0);
    let cfg = config();
    let results = join_all((0..24).map(|_| {
        channel.connect(&cfg, |mut offer| async {
            calls.fetch_add(1, Ordering::SeqCst);
            offer.direction = Direction::Answer;
            offer.channel_id = crate::signatures::random_id();
            Ok(offer)
        })
    }))
    .await;
    assert!(results
        .into_iter()
        .all(|r| r.unwrap_err().kind == P2pErrorKind::ProtocolError));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!channel.is_ready());
    files.stop().await;
}

#[tokio::test]
async fn retiring_owner_cancels_stalled_signal() {
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let channel = owner
        .content_channel(target(), public_key(new_key().verifying_key()))
        .unwrap();
    let cfg = config();
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        channel.connect(&cfg, |_| async {
            owner.retire();
            std::future::pending().await
        }),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(result.kind, P2pErrorKind::Closed);
    files.stop().await;
}

#[test]
fn only_exact_read_paths_are_valid() {
    for path in [
        "/",
        "/app/space/list",
        "/artifact/v1/upload/write",
        "/artifact/v1/content/..",
        "/artifact/v1/proxy/",
        "/artifact/v1/proxy/read?key=v",
        "/artifact/v1/content/ok%2fmore",
        "/artifact/v1/proxy/a/b",
        "https://example.test/",
        "/artifact/v1/content/a..c",
    ] {
        assert!(!allowed_path(path), "{path}");
    }
    assert!(allowed_path("/artifact/v1/content/a.b-c_d.e"));
    assert!(allowed_path("/artifact/v1/proxy/read_token_1"));
}

#[tokio::test]
async fn binding_lifetime_guards_reset_and_failed_path_classification() {
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let cfg = config();
    let pin = public_key(new_key().verifying_key());
    let open = || owner.content_channel(target(), pin.clone()).unwrap();
    for error in [
        P2pError::timeout(Code::NoDirectPath, "untrusted signal"),
        P2pError::new(Code::NoDirectPath, "untrusted signal"),
        P2pError::cancelled(Code::NoDirectPath, "cancelled"),
        P2pError::identity_mismatch("pin mismatch"),
        P2pError::new(Code::SignalingUnavailable, "offline"),
        P2pError::timeout(Code::TransportHandshakeFailed, "handshake timeout"),
        P2pError::closed(Code::NoDirectPath, "shutdown"),
        P2pError::protocol_error(Code::NoDirectPath, "bad signal"),
    ] {
        let channel = open();
        assert!(channel.same_channel(&open()));
        assert!(!channel.is_ready());
        assert!(owner
            .content_channel(
                ContentTarget {
                    space_id: "away".into(),
                    ..target()
                },
                pin.clone()
            )
            .is_err());
        assert!(owner
            .content_channel(target(), public_key(new_key().verifying_key()))
            .is_err());
        assert!(channel
            .select_read_route(None, &cfg, |_| async move { Err(error) })
            .await
            .is_err());
        assert!(!channel.is_ready());
        owner.reset_content_channel(&channel);
        assert!(!channel.is_ready());
        let newer = open();
        assert!(!channel.same_channel(&newer));
        owner.reset_content_channel(&channel);
        assert!(open().same_channel(&newer));
    }
    owner.retire();
    assert!(owner.content_channel(target(), pin).is_err());
    files.stop().await;
}

#[tokio::test]
async fn host_rejects_stale_or_invalid_signals_and_limits_pending_negotiations() {
    let cfg = config();
    let limits = P2pServerLimits::new(1, 1);
    let mut client = IcePeer::new(P2pRole::Client, cfg.ice.clone())
        .await
        .unwrap();
    let offer = gather(
        &mut client,
        Direction::Offer,
        target(),
        crate::signatures::random_id(),
    )
    .await
    .unwrap();
    let redacted = format!("{offer:?}");
    for secret in [
        &offer.pwd,
        &offer.ufrag,
        &offer.candidates[0],
        &offer.channel_id,
    ] {
        assert!(!redacted.contains(secret));
    }
    let value = serde_json::to_value(&offer).unwrap();
    let copy = || serde_json::from_value::<ContentSignal>(value.clone()).unwrap();
    let mut unknown = value.clone();
    unknown["sessionId"] = "per-artifact".into();
    assert!(serde_json::from_value::<ContentSignal>(unknown).is_err());
    let stale = ContentTarget {
        hub_generation: "43".into(),
        ..target()
    };
    let mut invalid = phone();
    invalid.app_client_id = None;
    assert!(answer("tenant", &invalid, &target(), copy(), &cfg, &limits)
        .await
        .is_err());
    invalid = phone();
    invalid.credential_id = Some("cert".into());
    invalid.principal = core_api::client_identity::ClientPrincipal::Space {
        tenant_id: "tenant".into(),
        space_id: "away".into(),
    };
    assert!(answer("tenant", &invalid, &target(), copy(), &cfg, &limits)
        .await
        .is_err());
    assert!(answer("tenant", &phone(), &stale, copy(), &cfg, &limits)
        .await
        .is_err());
    for bad in [
        "candidate:1 1 udp 1 127.0.0.1 54321 typ relay",
        "not an SDP candidate",
        "\r\n",
    ] {
        let mut msg = copy();
        msg.candidates = vec![bad.into()];
        assert!(answer("tenant", &phone(), &target(), msg, &cfg, &limits)
            .await
            .is_err());
    }
    let mut too_many = copy();
    too_many.candidates = vec![offer.candidates[0].clone(); 33];
    assert!(
        answer("tenant", &phone(), &target(), too_many, &cfg, &limits)
            .await
            .is_err()
    );
    let (reply, pending) = answer("tenant", &phone(), &target(), copy(), &cfg, &limits)
        .await
        .unwrap();
    assert!(answer("tenant", &phone(), &target(), reply, &cfg, &limits)
        .await
        .is_err());
    assert!(answer("tenant", &phone(), &target(), copy(), &cfg, &limits)
        .await
        .is_err());
    assert_eq!(limits.handshake_slots.available_permits(), 0);
    drop(pending);
    assert_eq!(limits.handshake_slots.available_permits(), 1);
    assert!(answer("tenant", &phone(), &target(), copy(), &cfg, &limits)
        .await
        .is_ok());
}

#[test]
fn server_only_dispatches_exact_read_requests() {
    let valid = "https://meow-host.local/artifact/v1/proxy/session_1";
    for req in [
        Request::post(valid).body(()).unwrap(),
        Request::get("https://wrong/abc").body(()).unwrap(),
        Request::get("https://wrong/artifact/v1/proxy/x")
            .body(())
            .unwrap(),
        Request::get("https://meow-host.local/app/space/list")
            .body(())
            .unwrap(),
        Request::get(format!("{valid}?x=1")).body(()).unwrap(),
        Request::get(valid)
            .header("Authorization", "A")
            .header("Authorization", "B")
            .body(())
            .unwrap(),
    ] {
        assert!(server::read_request(req).is_none());
    }
    let request = server::read_request(
        Request::head(valid)
            .header("cookie", "private")
            .header("authorization", "Bearer lease")
            .body(())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(request.uri().to_string(), "/artifact/v1/proxy/session_1");
    assert_eq!(request.headers().len(), 1);
    assert_eq!(request.headers()["authorization"], "Bearer lease");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_ice_timeout_is_distinct_from_signal_failure_and_retirement() {
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let channel = owner
        .content_channel(target(), public_key(new_key().verifying_key()))
        .unwrap();
    let mut cfg = config();
    cfg.ice.connect_timeout = Duration::from_millis(250);
    // Keep the port occupied but deliberately never respond to connectivity checks.
    let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let choice = channel
        .select_read_route(None, &cfg, |mut offer| async move {
            offer.direction = Direction::Answer;
            offer.ufrag = "remote01".into();
            offer.pwd = "c".repeat(24);
            offer.candidates = vec![format!(
                "candidate:1 1 udp 2130706431 127.0.0.1 {port} typ host"
            )];
            Ok(offer)
        })
        .await
        .unwrap();
    assert_eq!(choice, ReadRoute::NoDirectPath);
    let bad_pin = public_key(new_key().verifying_key());
    let err = channel
        .select_read_route(Some((&target(), &bad_pin)), &cfg, |_| async {
            panic!("unexpected exchange")
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, P2pErrorKind::IdentityMismatch);
    owner.reset_content_channel(&channel);
    assert!(!channel.is_ready());
    files.stop().await;
}

#[tokio::test]
async fn active_lan_must_match_current_target_and_pin_without_signaling() {
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let pin = public_key(new_key().verifying_key());
    let channel = owner.content_channel(target(), pin.clone()).unwrap();
    let cfg = config();
    let no_exchange = |_| async { panic!("LAN selection attempted to exchange ICE candidates") };
    let live = target();
    assert_eq!(
        channel
            .select_read_route(Some((&live, &pin)), &cfg, no_exchange)
            .await
            .unwrap(),
        ReadRoute::Local
    );
    let stale = ContentTarget {
        hub_generation: "retired".into(),
        ..target()
    };
    let wrong = public_key(new_key().verifying_key());
    for (binding, key) in [(&stale, &pin), (&live, &wrong)] {
        let error = channel
            .select_read_route(Some((binding, key)), &cfg, no_exchange)
            .await
            .unwrap_err();
        assert_eq!(error.kind, P2pErrorKind::IdentityMismatch);
        assert!(!channel.is_ready());
    }
    owner.retire();
    assert!(channel
        .select_read_route(Some((&live, &pin)), &cfg, no_exchange)
        .await
        .is_err());
    files.stop().await;
}

#[tokio::test]
async fn native_registration_checks_the_authenticated_binding_before_signaling() {
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let pin = public_key(new_key().verifying_key());
    let item = || crate::file_gateway::FileGrant {
        url: "https://192.168.1.2/artifact/v1/content/a.b".into(),
        host_public_key: pin.clone(),
        expires_at_unix_ms: grant(&pin, "file").expires_at_unix_ms,
        headers: Default::default(),
        method: None,
        storage_prefix: false,
    };
    let get = |path, payload: String| {
        assert_eq!(path, GET_TARGET);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&payload).unwrap(),
            serde_json::json!({"control":{"mode":"direct","responseDetail":"full"},"input":{}})
        );
        let response = serde_json::json!({"status":"success","data":ContentBinding{target:target(),host_public_key:pin.clone()}}).to_string();
        async move { Some(response) }
    };
    let mut wrong = item();
    wrong.host_public_key = public_key(new_key().verifying_key());
    assert!(files
        .register_remote_many(&owner, "home", vec![wrong], get)
        .await
        .is_err());
    assert!(files
        .register_remote_many(&owner, "other", vec![item()], get)
        .await
        .is_err());
    for url in [
        "http://home/artifact/v1/content/a",
        "https://home/artifact/v1/upload/id",
        "https://home/storage/v1/id",
        "https://home/artifact/v1/content/a?q=1",
        "//example.org/artifact/v1/content/a.b",
        "/artifact/v1/content/a.b?q=1",
        "/artifact/v1/proxy/../other",
        "/artifact/v1/upload/x",
    ] {
        let mut invalid = item();
        invalid.url = url.into();
        assert!(!invalid.is_content_read());
    }
    files.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cold_native_open_uses_authenticated_control_then_only_the_private_stream() {
    use serde_json::{json, Value};
    let files = FileGateway::start().await.unwrap();
    let owner = files.owner();
    let key = new_key();
    let pin = public_key(key.verifying_key());
    let (pem, private) = crate::tls::certificate(&key).unwrap();
    let der = PrivateKeyDer::from_pem_slice(private.as_bytes()).unwrap();
    let signer = rustls::crypto::ring::sign::any_supported_type(&der).unwrap();
    let cfg = config();
    let shutdown = CancellationToken::new();
    let calls = AtomicUsize::new(0);
    let exchange = |path, body: String| {
        let index = calls.fetch_add(1, Ordering::SeqCst);
        assert!(
            !body.contains("https:")
                && !body.contains("private_ticket")
                && !body.contains("Bearer")
        );
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            value["control"],
            json!({"mode":"direct","responseDetail":"full"})
        );
        let (pin, pem, signer, cancel, cfg) = (
            pin.clone(),
            pem.clone(),
            signer.clone(),
            shutdown.clone(),
            cfg.clone(),
        );
        async move {
            let data = match (index, path) {
                (0, GET_TARGET) => {
                    assert_eq!(value["input"], json!({}));
                    json!(ContentBinding {
                        target: target(),
                        host_public_key: pin
                    })
                }
                (1, CONNECT_TARGET) => {
                    let offer = serde_json::from_value(value["input"].clone()).unwrap();
                    let (reply, host) = answer(
                        "tenant",
                        &phone(),
                        &target(),
                        offer,
                        &cfg,
                        &P2pServerLimits::default(),
                    )
                    .await
                    .unwrap();
                    tokio::spawn(async move {
                        let _ = host
                            .serve(pem.as_bytes(), signer, cancel, |client, req| async move {
                                assert_eq!(client.app_client_id, phone().app_client_id);
                                assert_eq!(req.uri().path(), "/artifact/v1/proxy/private_ticket");
                                assert_eq!(req.headers()["authorization"], "Bearer renewed");
                                Response::new(Body::from("content"))
                            })
                            .await;
                    });
                    json!(reply)
                }
                _ => panic!("unexpected control exchange"),
            };
            Some(json!({"status":"success","data":data}).to_string())
        }
    };
    let file = |lease: &str| crate::file_gateway::FileGrant {
        url: "https://192.168.0.1:3210/artifact/v1/proxy/private_ticket".into(),
        host_public_key: pin.clone(),
        expires_at_unix_ms: grant(&pin, "file").expires_at_unix_ms,
        storage_prefix: false,
        method: None,
        headers: [("Authorization".into(), format!("Bearer {lease}"))].into(),
    };
    let mut path_only = file("original");
    path_only.url = "/artifact/v1/proxy/private_ticket".into();
    assert!(path_only.is_content_read());
    let mut local = file("original");
    local.url.clone_from(&path_only.url);
    assert!(files.register(&owner, local).await.is_err());
    let urls = files
        .register_remote_with_config(&owner, "home", vec![path_only], exchange, &cfg)
        .await
        .unwrap();
    let absolute = files
        .register_remote_with_config(&owner, "home", vec![file("renewed")], exchange, &cfg)
        .await
        .unwrap();
    let mut renewed = file("renewed");
    renewed.url = "/artifact/v1/proxy/private_ticket".into();
    files.renew(&owner, &urls[0], renewed).await.unwrap();
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap();
    for ticket in [&urls[0], &absolute[0]] {
        assert_eq!(
            http.get(ticket).send().await.unwrap().text().await.unwrap(),
            "content"
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    owner.retire();
    shutdown.cancel();
    files.stop().await;
}
