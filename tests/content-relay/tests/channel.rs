//! Local feasibility tests only. The product route selector is deliberately absent.
mod support;

use axum::{
    body::{Body, Bytes},
    http::{header, HeaderMap, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use host_auth::{
    signatures::{new_key, public_key},
    tls::{self, PeerPin},
};
use http_body_util::BodyExt;
use hyper::{body::Incoming, client::conn::http2 as client, server::conn::http2 as server};
use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    service::TowerToHyperService,
};
use std::{convert::Infallible, io, sync::Arc, time::Duration};
use support::{outbound, Admission, Lease, Report, Role, Stop};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    task::JoinHandle,
    time::{timeout, Instant},
};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_util::sync::CancellationToken;

const APP: Admission = Admission {
    role: Role::App,
    pair: "authorized-pair",
};
const HUB: Admission = Admission {
    role: Role::Hub,
    ..APP
};
const WAIT: Duration = Duration::from_secs(5);
const MIB: u64 = 1 << 20;

fn lease() -> Lease {
    Lease {
        pair: APP.pair,
        deadline: Instant::now() + WAIT,
        limit: 4 * MIB,
        revoked: CancellationToken::new(),
    }
}

struct Channel {
    sender: client::SendRequest<Body>,
    relay: JoinHandle<Report>,
    revoked: CancellationToken,
}

impl Channel {
    async fn open(lease: Lease, router: Router, expected: Option<PeerPin>) -> io::Result<Self> {
        let (app, app_socket) = outbound().await;
        let (hub, hub_socket) = outbound().await;
        let revoked = lease.revoked.clone();
        let relay = tokio::spawn(lease.bridge((APP, app_socket), (HUB, hub_socket)));

        // Use the existing Host TLS implementation, with a throwaway Host identity.
        // The App knows the trusted public key before it connects to the relay.
        let key = new_key();
        let pin =
            expected.unwrap_or_else(|| PeerPin::trusted(public_key(key.verifying_key())).unwrap());
        let (cert, pem) = tls::certificate(&key).unwrap();
        let mut server_config = tls::server_config(cert.as_bytes(), pem.as_bytes()).unwrap();
        let mut client_config = pin.config();
        server_config.alpn_protocols = vec![b"h2".to_vec()];
        client_config.alpn_protocols = vec![b"h2".to_vec()];
        let acceptor = TlsAcceptor::from(Arc::new(server_config));
        let connector = TlsConnector::from(Arc::new(client_config));
        let (app_tls, hub_tls) = tokio::try_join!(
            connector.connect("meow-host.local".try_into().unwrap(), app),
            acceptor.accept(hub),
        )?;
        assert_eq!(app_tls.get_ref().1.alpn_protocol(), Some(b"h2".as_slice()));

        tokio::spawn(async move {
            let _ = server::Builder::new(TokioExecutor::new())
                .serve_connection(TokioIo::new(hub_tls), TowerToHyperService::new(router))
                .await;
        });
        let (sender, connection) = client::handshake(TokioExecutor::new(), TokioIo::new(app_tls))
            .await
            .map_err(io::Error::other)?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(Self {
            sender,
            relay,
            revoked,
        })
    }

    async fn close(self) -> Report {
        self.revoked.cancel();
        timeout(WAIT, self.relay).await.unwrap().unwrap()
    }
}

async fn read(
    mut sender: client::SendRequest<Body>,
    grant: &str,
    range: Option<&str>,
) -> Result<hyper::Response<Incoming>, hyper::Error> {
    let mut req = Request::get("https://meow-host.local/artifact/v1/proxy/sample")
        .header(header::AUTHORIZATION, grant);
    if let Some(range) = range {
        req = req.header(header::RANGE, range);
    }
    sender.ready().await?;
    sender.send_request(req.body(Body::empty()).unwrap()).await
}

// Stand-in for the Hub's private read router. Independent authorization on each
// request, a fixed range for seeking and an upstream that can stall indefinitely.
fn media(upstream_dropped: CancellationToken) -> Router {
    Router::new().route(
        "/artifact/v1/proxy/sample",
        get(move |headers: HeaderMap| async move {
            if headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                != Some("valid-grant")
            {
                return StatusCode::FORBIDDEN.into_response();
            }
            match headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
                Some("bytes=8-11") => (
                    StatusCode::PARTIAL_CONTENT,
                    [(header::CONTENT_RANGE, "bytes 8-11/2097152")],
                    "****",
                )
                    .into_response(),
                Some("bytes=12-") => {
                    let guard = upstream_dropped.drop_guard();
                    let stalled = async_stream::stream! {
                        let _guard = guard;
                        yield Ok::<_, Infallible>(Bytes::from_static(b"*****"));
                        std::future::pending::<()>().await;
                    };
                    (
                        StatusCode::PARTIAL_CONTENT,
                        [(header::CONTENT_RANGE, "bytes 12-2097151/2097152")],
                        Body::from_stream(stalled),
                    )
                        .into_response()
                }
                Some(_) => StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
                None => {
                    let chunks = async_stream::stream! {
                        for _ in 0..256 {
                            yield Ok::<_, Infallible>(Bytes::from_static(&[b'*'; 8192]));
                        }
                    };
                    Response::new(Body::from_stream(chunks))
                }
            }
        }),
    )
}

#[tokio::test]
async fn cancelled_read_and_denied_grant_do_not_break_another_read_on_the_pair() {
    let dropped = CancellationToken::new();
    let channel = Channel::open(lease(), media(dropped.clone()), None)
        .await
        .unwrap();
    let mut stalled = read(channel.sender.clone(), "valid-grant", Some("bytes=12-"))
        .await
        .unwrap()
        .into_body();
    assert_eq!(
        stalled.frame().await.unwrap().unwrap().into_data().unwrap(),
        "*****"
    );
    let (denied, seek) = tokio::join!(
        read(channel.sender.clone(), "expired-grant", None),
        read(channel.sender.clone(), "valid-grant", Some("bytes=8-11")),
    );
    assert_eq!(denied.unwrap().status(), StatusCode::FORBIDDEN);
    let seek = seek.unwrap();
    assert_eq!(seek.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(seek.headers()[header::CONTENT_RANGE], "bytes 8-11/2097152");
    assert_eq!(seek.collect().await.unwrap().to_bytes(), "****");
    assert!(!dropped.is_cancelled());
    drop(stalled);
    timeout(WAIT, dropped.cancelled()).await.unwrap();
    let again = read(channel.sender.clone(), "valid-grant", Some("bytes=8-11"))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(channel.close().await.stop, Stop::Revoked);
}

#[tokio::test]
async fn streams_more_than_the_public_file_limit_without_a_public_url() {
    let channel = Channel::open(lease(), media(CancellationToken::new()), None)
        .await
        .unwrap();
    let mut body = read(channel.sender.clone(), "valid-grant", None)
        .await
        .unwrap()
        .into_body();
    let mut size = 0;
    while let Some(frame) = body.frame().await {
        let bytes = frame.unwrap().into_data().unwrap();
        assert!(bytes.iter().all(|b| *b == b'*'));
        size += bytes.len() as u64;
    }
    assert_eq!(size, 2 * MIB);
    let report = channel.close().await;
    assert_eq!(report.stop, Stop::Revoked);
    assert!(report.to_hub > 0 && report.to_app > size);
    assert!(report.to_app + report.to_hub <= 4 * MIB);
}

#[tokio::test]
async fn rejects_a_different_host_before_any_http() {
    let wrong_pin = PeerPin::trusted(public_key(new_key().verifying_key())).unwrap();
    let err = Channel::open(lease(), Router::new(), Some(wrong_pin))
        .await
        .err()
        .unwrap();
    assert!(tls::is_identity_error(&err), "{err:?}");
}

#[tokio::test]
async fn limit_includes_both_directions_and_a_short_response_is_an_error() {
    let cap = 128 * 1024;
    let channel = Channel::open(
        Lease {
            limit: cap,
            ..lease()
        },
        media(CancellationToken::new()),
        None,
    )
    .await
    .unwrap();
    // This is a ciphertext limit. It must not promise 128 KiB of media.
    let response = read(channel.sender.clone(), "valid-grant", None)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(timeout(WAIT, response.collect()).await.unwrap().is_err());
    let report = channel.relay.await.unwrap();
    assert_eq!(report.stop, Stop::Limit);
    assert!(report.to_app > 0 && report.to_hub > 0);
    assert!(report.to_app + report.to_hub <= cap);
}

#[tokio::test]
async fn revoke_during_a_stalled_read_stops_both_ends() {
    let dropped = CancellationToken::new();
    let channel = Channel::open(lease(), media(dropped.clone()), None)
        .await
        .unwrap();
    let mut body = read(channel.sender.clone(), "valid-grant", Some("bytes=12-"))
        .await
        .unwrap()
        .into_body();
    assert!(body.frame().await.unwrap().is_ok());
    assert_eq!(channel.close().await.stop, Stop::Revoked);
    assert!(timeout(WAIT, body.collect()).await.unwrap().is_err());
    timeout(WAIT, dropped.cancelled()).await.unwrap();
}

#[tokio::test]
async fn mismatched_pair_roles_or_stale_lease_never_forward_a_byte() {
    let other_app = Admission {
        pair: "other-pair",
        ..APP
    };
    let expired = Lease {
        deadline: Instant::now(),
        ..lease()
    };
    let revoked = lease();
    revoked.revoked.cancel();
    for (grant, app, hub, expected) in [
        (lease(), other_app, HUB, Stop::NotPaired),
        (lease(), HUB, APP, Stop::NotPaired),
        (lease(), APP, APP, Stop::NotPaired),
        (expired, APP, HUB, Stop::Expired),
        (revoked, APP, HUB, Stop::Revoked),
        (
            Lease {
                limit: 0,
                ..lease()
            },
            APP,
            HUB,
            Stop::Limit,
        ),
    ] {
        let (mut first, a) = outbound().await;
        let (mut second, b) = outbound().await;
        first.write_all(b"a").await.unwrap();
        second.write_all(b"b").await.unwrap();
        let report = grant.bridge((app, a), (hub, b)).await;
        assert_eq!(report.stop, expected);
        assert_eq!((report.to_hub, report.to_app), (0, 0));
    }
}

#[tokio::test]
async fn both_directions_spend_the_same_budget() {
    let (mut app, a) = outbound().await;
    let (mut hub, b) = outbound().await;
    let bridge = tokio::spawn(
        Lease {
            limit: 5,
            ..lease()
        }
        .bridge((APP, a), (HUB, b)),
    );
    let mut buf = [0; 2];
    app.write_all(b"ab").await.unwrap();
    hub.read_exact(&mut buf).await.unwrap();
    assert_eq!(buf, *b"ab");
    hub.write_all(b"cdefgh").await.unwrap();
    let mut rest = Vec::new();
    app.read_to_end(&mut rest).await.unwrap();
    assert_eq!(rest, b"cde");
    let report = bridge.await.unwrap();
    assert_eq!(report.stop, Stop::Limit);
    assert_eq!((report.to_hub, report.to_app), (2, 3));
}

#[tokio::test(start_paused = true)]
async fn even_an_idle_pair_expires() {
    let (_app, a) = outbound().await;
    let (_hub, b) = outbound().await;
    let grant = lease();
    let deadline = grant.deadline;
    let report = grant.bridge((APP, a), (HUB, b)).await;
    assert_eq!(report.stop, Stop::Expired);
    assert!(Instant::now() >= deadline);
    assert_eq!((report.to_app, report.to_hub), (0, 0));
}

#[tokio::test]
async fn either_endpoint_disconnect_releases_the_other() {
    for close_app in [true, false] {
        let (app, a) = outbound().await;
        let (hub, b) = outbound().await;
        let relay = tokio::spawn(lease().bridge((APP, a), (HUB, b)));
        let (closed, mut remaining) = if close_app { (app, hub) } else { (hub, app) };
        drop(closed);
        let report = timeout(WAIT, relay).await.unwrap().unwrap();
        assert_eq!(report.stop, Stop::Closed);
        assert_eq!(remaining.read(&mut [0; 1]).await.unwrap(), 0);
    }
}
