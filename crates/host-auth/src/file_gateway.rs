//! Native file URLs for WebViews. Tickets authorize a pinned HTTPS resource,
//! one Storage session prefix, or one exact read on a pinned direct channel.
#[cfg(feature = "direct-content")]
mod direct;
use anyhow::{ensure, Context, Result};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::any,
    Router,
};
use core_api::host::auth::PublicKey;
#[cfg(feature = "direct-content")]
pub use direct::DirectReadGrant;
use futures_util::StreamExt;
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileGrant {
    pub url: String,
    pub host_public_key: PublicKey,
    pub expires_at_unix_ms: u64,
    #[serde(default)]
    pub storage_prefix: bool,
    /// Exact-resource writes are limited to PUT. Folder control tickets use storage_prefix.
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub headers: std::collections::BTreeMap<String, String>,
}
/// A session or page owns its authorizations. Children retire with their parent;
/// retiring an old owner can never invalidate a replacement owner.
#[derive(Clone)]
pub struct FileOwner(Arc<Owner>);
struct Owner {
    id: String,
    cancel: CancellationToken,
    state: Arc<GatewayState>,
    #[cfg(feature = "direct-content")]
    channel: Mutex<Option<crate::direct_content::ContentChannel>>,
}
impl Owner {
    fn retire(&self) {
        self.cancel.cancel();
        self.state
            .tickets
            .lock()
            .expect("file tickets")
            .retain(|_, ticket| !ticket.cancel.is_cancelled());
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.retire();
    }
}
impl FileOwner {
    pub fn child(&self) -> Self {
        Self(Arc::new(Owner {
            id: crate::signatures::random_id(),
            #[cfg(feature = "direct-content")]
            channel: Mutex::new(None),
            cancel: self.0.cancel.child_token(),
            state: self.0.state.clone(),
        }))
    }
    pub fn retire(&self) {
        self.0.retire();
    }
    pub fn is_retired(&self) -> bool {
        self.0.cancel.is_cancelled()
    }
}

#[derive(Clone)]
enum Endpoint {
    Https {
        url: reqwest::Url,
        client: reqwest::Client,
    },
    #[cfg(feature = "direct-content")]
    Direct {
        channel: crate::direct_content::ContentChannel,
        path: String,
    },
}
impl Endpoint {
    fn same_resource(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Https { url: a, .. }, Self::Https { url: b, .. }) => a == b,
            #[cfg(feature = "direct-content")]
            (
                Self::Direct {
                    channel: a,
                    path: p,
                },
                Self::Direct {
                    channel: b,
                    path: q,
                },
            ) => p == q && a.same_channel(b),
            #[cfg(feature = "direct-content")]
            _ => false,
        }
    }
}
struct TicketGrant {
    endpoint: Endpoint,
    host_public_key: PublicKey,
    expires: u64,
    prefix: bool,
    method: Option<Method>,
    headers: reqwest::header::HeaderMap,
}
struct TicketSlot {
    owner_id: String,
    cancel: CancellationToken,
    grant: Mutex<Arc<TicketGrant>>,
}
impl TicketSlot {
    fn current_grant(&self) -> Arc<TicketGrant> {
        self.grant.lock().expect("file ticket grant").clone()
    }
    fn expires(&self) -> u64 {
        self.grant.lock().expect("file ticket grant").expires
    }
}
impl Drop for TicketSlot {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
struct GatewayState {
    tickets: Mutex<HashMap<String, Arc<TicketSlot>>>,
    slots: Arc<Semaphore>,
    clients: Mutex<HashMap<String, reqwest::Client>>,
    #[cfg(test)]
    pump_send_pending: Arc<tokio::sync::Notify>,
    #[cfg(test)]
    pump_send_pending_count: Arc<std::sync::atomic::AtomicUsize>,
}
#[derive(Clone)]
pub struct FileGateway {
    state: Arc<GatewayState>,
    base: String,
    shutdown: CancellationToken,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
impl FileGateway {
    pub async fn start() -> Result<Self> {
        let tcp = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let base = format!("http://127.0.0.1:{}/files/", tcp.local_addr()?.port());
        let state = Arc::new(GatewayState {
            tickets: Mutex::new(HashMap::new()),
            slots: Arc::new(Semaphore::new(32)),
            clients: Mutex::new(HashMap::new()),
            #[cfg(test)]
            pump_send_pending: Arc::new(tokio::sync::Notify::new()),
            #[cfg(test)]
            pump_send_pending_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        });
        let router = Router::new()
            .fallback(any(serve_file))
            .with_state(state.clone());
        let shutdown = CancellationToken::new();
        let stopped = shutdown.clone();
        tokio::spawn(async move {
            let _ = axum::serve(tcp, router)
                .with_graceful_shutdown(stopped.cancelled_owned())
                .await;
        });
        Ok(Self {
            state,
            base,
            shutdown,
        })
    }
    pub fn owner(&self) -> FileOwner {
        FileOwner(Arc::new(Owner {
            id: crate::signatures::random_id(),
            #[cfg(feature = "direct-content")]
            channel: Mutex::new(None),
            cancel: self.shutdown.child_token(),
            state: self.state.clone(),
        }))
    }
    fn prepare_grant(&self, grant: FileGrant) -> Result<TicketGrant> {
        let url = reqwest::Url::parse(&grant.url)?;
        ensure!(
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none(),
            "File endpoint requires HTTPS without userinfo/fragment"
        );
        ensure!(
            grant.expires_at_unix_ms > now(),
            "File authorization expired"
        );
        ensure!(
            !grant.storage_prefix
                || (url.query().is_none()
                    && url
                        .path()
                        .strip_prefix("/storage/v1/")
                        .is_some_and(|id| id.len() == 36
                            && id.bytes().enumerate().all(|(i, b)| {
                                if [8, 13, 18, 23].contains(&i) {
                                    b == b'-'
                                } else {
                                    b.is_ascii_hexdigit()
                                }
                            }))),
            "Invalid Storage session prefix"
        );
        let mut headers = reqwest::header::HeaderMap::new();
        let method = match grant.method.as_deref() {
            None => None,
            Some("PUT") if !grant.storage_prefix => Some(Method::PUT),
            _ => anyhow::bail!("Unsupported file authorization method"),
        };
        for (name, value) in grant.headers {
            ensure!(
                name.eq_ignore_ascii_case("authorization")
                    || name.eq_ignore_ascii_case("content-type"),
                "Unsupported file grant header"
            );
            headers.insert(
                reqwest::header::HeaderName::from_bytes(name.as_bytes())?,
                HeaderValue::from_str(&value)?,
            );
        }
        let host_public_key = grant.host_public_key;
        let cache_key =
            serde_json::to_string(&(url.origin().ascii_serialization(), &host_public_key))?;
        let mut clients = self.state.clients.lock().expect("file clients");
        let client = if let Some(client) = clients.get(&cache_key) {
            client.clone()
        } else {
            let client = reqwest::Client::builder()
                .use_preconfigured_tls(
                    crate::tls::PeerPin::trusted(host_public_key.clone())?.config(),
                )
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .no_gzip()
                .no_brotli()
                .no_deflate()
                .connect_timeout(std::time::Duration::from_secs(10))
                .read_timeout(std::time::Duration::from_secs(60))
                .build()?;
            if clients.len() >= 32 {
                clients.clear();
            }
            clients.insert(cache_key, client.clone());
            client
        };
        drop(clients);
        Ok(TicketGrant {
            endpoint: Endpoint::Https { url, client },
            host_public_key,
            expires: grant.expires_at_unix_ms,
            prefix: grant.storage_prefix,
            method,
            headers,
        })
    }
    pub async fn register(&self, owner: &FileOwner, grant: FileGrant) -> Result<String> {
        Ok(self.register_many(owner, vec![grant]).await?.remove(0))
    }

    /// Admit all grants under one owner and capacity check, or expose no tickets.
    pub async fn register_many(
        &self,
        owner: &FileOwner,
        grants: Vec<FileGrant>,
    ) -> Result<Vec<String>> {
        ensure!(
            Arc::ptr_eq(&owner.0.state, &self.state) && !owner.is_retired(),
            "File owner retired"
        );
        ensure!((1..=32).contains(&grants.len()), "Invalid file batch");
        let prepared = grants
            .into_iter()
            .map(|g| self.prepare_grant(g))
            .collect::<Result<Vec<_>>>()?;
        self.register_prepared(owner, prepared)
    }
    fn register_prepared(
        &self,
        owner: &FileOwner,
        prepared: Vec<TicketGrant>,
    ) -> Result<Vec<String>> {
        ensure!(
            Arc::ptr_eq(&owner.0.state, &self.state),
            "File owner mismatch"
        );
        let mut tickets = self.state.tickets.lock().expect("file tickets");
        ensure!(!owner.is_retired(), "File owner retired");
        ensure!(
            prepared.iter().all(|g| g.expires > now()),
            "File authorization expired"
        );
        tickets.retain(|_, slot| {
            // Expiry blocks new requests, but an admitted transfer owns an Arc
            // until its stream ends. Keep it releasable without cancelling it.
            !slot.cancel.is_cancelled() && (slot.expires() > now() || Arc::strong_count(slot) > 1)
        });
        ensure!(
            tickets.len() + prepared.len() <= 256,
            "Too many active file authorizations"
        );
        Ok(prepared
            .into_iter()
            .map(|prepared| {
                let id = crate::signatures::random_id();
                tickets.insert(
                    id.clone(),
                    Arc::new(TicketSlot {
                        owner_id: owner.0.id.clone(),
                        cancel: match &prepared.endpoint {
                            Endpoint::Https { .. } => owner.0.cancel.child_token(),
                            #[cfg(feature = "direct-content")]
                            Endpoint::Direct { channel, .. } => channel.ticket_lifetime(),
                        },
                        grant: Mutex::new(Arc::new(prepared)),
                    }),
                );
                format!("{}{id}", self.base)
            })
            .collect())
    }
    /// Atomically replace the active grant behind an existing loopback ticket URL
    /// without changing the URL or cancelling already-admitted in-flight streams.
    pub async fn renew(&self, owner: &FileOwner, url: &str, grant: FileGrant) -> Result<()> {
        let id = self.ticket_id(owner, url)?;
        #[cfg(feature = "direct-content")]
        if let Some(channel) = self.direct_ticket(owner, id) {
            let next = grant.into_direct(channel.target().clone())?;
            return self.renew_direct(owner, url, &channel, next);
        }
        let next = self.prepare_grant(grant)?;
        self.renew_prepared(owner, id, next)
    }

    fn ticket_id<'a>(&self, owner: &FileOwner, url: &'a str) -> Result<&'a str> {
        ensure!(
            Arc::ptr_eq(&owner.0.state, &self.state) && !owner.is_retired(),
            "File owner retired"
        );
        url.strip_prefix(&self.base)
            .filter(|id| {
                !id.is_empty() && !id.contains('/') && !id.contains('?') && !id.contains('#')
            })
            .context("Unknown file ticket")
    }
    fn renew_prepared(&self, owner: &FileOwner, id: &str, next: TicketGrant) -> Result<()> {
        let tickets = self.state.tickets.lock().expect("file tickets");
        ensure!(!owner.is_retired(), "File owner retired");
        let slot = tickets
            .get(id)
            .filter(|slot| slot.owner_id == owner.0.id && !slot.cancel.is_cancelled())
            .context("Unknown file ticket")?;
        let mut current = slot.grant.lock().expect("file ticket grant");
        ensure!(
            current.prefix == next.prefix
                && current.method == next.method
                && current.host_public_key == next.host_public_key
                && current.endpoint.same_resource(&next.endpoint),
            "File renewal cannot change ticket host, resource, or mode"
        );
        ensure!(next.expires > now(), "File authorization expired");
        *current = Arc::new(next);
        Ok(())
    }
    /// Release exactly one capability owned by the caller (idempotent).
    pub fn release(&self, owner: &FileOwner, url: &str) {
        let Some(id) = url.strip_prefix(&self.base) else {
            return;
        };
        let mut tickets = self.state.tickets.lock().expect("file tickets");
        if tickets
            .get(id)
            .is_some_and(|ticket| ticket.owner_id == owner.0.id)
        {
            if let Some(ticket) = tickets.remove(id) {
                ticket.cancel.cancel();
            }
        }
    }
    pub async fn stop(&self) {
        self.shutdown.cancel();
        self.state.tickets.lock().expect("file tickets").clear();
    }
}
async fn serve_file(State(state): State<Arc<GatewayState>>, request: Request) -> Response {
    let result = transfer(state, request).await;
    let mut response = result
        .unwrap_or_else(|_| (StatusCode::BAD_GATEWAY, "File transfer unavailable").into_response());
    let headers = response.headers_mut();
    headers.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    headers.insert(
        "access-control-allow-methods",
        HeaderValue::from_static("GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS"),
    );
    headers.insert("access-control-allow-headers", HeaderValue::from_static("Authorization, Content-Type, Range, If-Range, If-Match, If-None-Match, Content-Encoding, X-Meow-Content-Sha256"));
    headers.insert(
        "access-control-expose-headers",
        HeaderValue::from_static(
            "Content-Length, Content-Type, Content-Range, Accept-Ranges, ETag, Last-Modified, Retry-After, X-Meow-Object-Id, X-Meow-Content-Sha256",
        ),
    );
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    response
}
async fn fetch_https(
    client: &reqwest::Client,
    base: &reqwest::Url,
    grant: &TicketGrant,
    request: Request,
    suffix: &str,
) -> Result<Response> {
    let url = if grant.prefix {
        let lowered = suffix.to_ascii_lowercase();
        ensure!(
            !lowered.contains("%2f") && !lowered.contains("%5c") && !suffix.contains('\\'),
            "Invalid file path"
        );
        let mut target = reqwest::Url::parse(&format!(
            "{}/{}",
            base.as_str().trim_end_matches('/'),
            suffix
        ))?;
        ensure!(
            target.origin() == base.origin()
                && target
                    .path()
                    .starts_with(&format!("{}/", base.path().trim_end_matches('/'))),
            "File path escaped session"
        );
        target.set_query(request.uri().query());
        target
    } else {
        ensure!(
            request.uri().query().is_none(),
            "File ticket cannot change query"
        );
        base.clone()
    };
    let mut outgoing = client
        .request(request.method().clone(), url)
        .headers(grant.headers.clone());
    for name in [
        "range",
        "if-range",
        "if-match",
        "if-none-match",
        "content-type",
        "content-length",
        "content-encoding",
        "x-meow-content-sha256",
    ] {
        if let Some(value) = request.headers().get(name) {
            outgoing = outgoing.header(name, value);
        }
    }
    let body = request.into_body().into_data_stream();
    let response = outgoing
        .body(reqwest::Body::wrap_stream(body))
        .send()
        .await?;
    let mut result = Response::builder().status(response.status());
    *result.headers_mut().expect("valid status") = response.headers().clone();
    Ok(result.body(Body::from_stream(response.bytes_stream()))?)
}

async fn transfer(state: Arc<GatewayState>, request: Request) -> Result<Response> {
    let path = request
        .uri()
        .path()
        .strip_prefix("/files/")
        .context("Unknown file route")?;
    let (id, suffix) = path
        .split_once('/')
        .map_or((path, ""), |(id, rest)| (id, rest));
    let slot = state
        .tickets
        .lock()
        .expect("file tickets")
        .get(id)
        .cloned()
        .context("Unknown file ticket")?;
    let grant = slot.current_grant();
    ensure!(
        grant.expires > now() && !slot.cancel.is_cancelled(),
        "File authorization expired"
    );
    if request.method() == Method::OPTIONS {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    ensure!(
        grant.prefix
            || (suffix.is_empty()
                && match &grant.method {
                    Some(method) => request.method() == method,
                    None => request.method() == Method::GET || request.method() == Method::HEAD,
                }),
        "File ticket does not allow this operation"
    );
    let permit = state
        .slots
        .clone()
        .try_acquire_owned()
        .context("File transfer capacity exceeded")?;
    let suffix = suffix.to_owned();
    let outgoing = async {
        match &grant.endpoint {
            Endpoint::Https { url, client } => {
                fetch_https(client, url, &grant, request, &suffix).await
            }
            #[cfg(feature = "direct-content")]
            Endpoint::Direct { channel, path } => {
                direct::fetch(channel, path, &grant, request).await
            }
        }
    };
    let response = tokio::select! {
        biased;
        _ = slot.cancel.cancelled() => anyhow::bail!("File authorization retired"),
        result = outgoing => result?,
    };
    let mut result = Response::builder().status(response.status());
    for &name in crate::content_headers::RESPONSE_HEADERS {
        if let Some(value) = response.headers().get(name) {
            result = result.header(name, value);
        }
    }
    // Independently cancellable bounded streaming task: releasing a ticket or retiring its owner
    // wakes the pump immediately even when a paused consumer stops polling the HTTP body, dropping
    // the upstream response and reclaiming the concurrency permit without stalling (B2).
    enum PumpFrame {
        Data(axum::body::Bytes),
        Eof,
        Err(std::io::Error),
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel::<PumpFrame>(4);
    let pump_cancel = slot.cancel.clone();
    let stream_cancel = slot.cancel.clone();
    // Retain a slot reference in the downstream response until consumption or drop so ordinary
    // ticket expiry cleanup (`Arc::strong_count(slot) > 1`) never drops & cancels an admitted
    // transfer while buffered frames remain, while explicit release/retirement still wakes the
    // pump immediately to drop `permit` and the upstream HTTP stream (B2/B3).
    let downstream_slot = slot.clone();
    let pump_state = state.clone();
    tokio::spawn(async move {
        let _permit = permit;
        let _grant = grant;
        let _slot = slot;
        let mut input = response.into_body().into_data_stream();
        loop {
            let next = tokio::select! {
                biased;
                _ = pump_cancel.cancelled() => return,
                _ = tx.closed() => return,
                chunk = input.next() => chunk,
            };
            match next {
                Some(Ok(bytes)) => {
                    if bytes.is_empty() {
                        continue;
                    }
                    let sent = tokio::select! {
                        biased;
                        _ = pump_cancel.cancelled() => false,
                        res = send_pump_frame(&tx, PumpFrame::Data(bytes), &pump_state) => res.is_ok(),
                    };
                    if !sent {
                        return;
                    }
                }
                Some(Err(error)) => {
                    let _ = tokio::select! {
                        biased;
                        _ = pump_cancel.cancelled() => Ok(()),
                        res = send_pump_frame(&tx, PumpFrame::Err(std::io::Error::other(error)), &pump_state) => res.map(|_| ()),
                    };
                    return;
                }
                None => {
                    let _ = tokio::select! {
                        biased;
                        _ = pump_cancel.cancelled() => Ok(()),
                        res = send_pump_frame(&tx, PumpFrame::Eof, &pump_state) => res.map(|_| ()),
                    };
                    return;
                }
            }
        }
    });
    let stream = async_stream::stream! {
        let _slot = downstream_slot;
        let mut saw_eof = false;
        while let Some(frame) = rx.recv().await {
            if stream_cancel.is_cancelled() {
                yield Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionAborted,
                    "File authorization retired",
                ));
                return;
            }
            match frame {
                PumpFrame::Data(bytes) => yield Ok::<_, std::io::Error>(bytes),
                PumpFrame::Eof => {
                    saw_eof = true;
                    break;
                }
                PumpFrame::Err(err) => {
                    yield Err(err);
                    return;
                }
            }
        }
        if !saw_eof {
            yield Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionAborted,
                "File authorization retired",
            ));
        }
    };
    Ok(result.body(Body::from_stream(stream))?)
}

#[cfg(not(test))]
async fn send_pump_frame<T>(
    tx: &tokio::sync::mpsc::Sender<T>,
    frame: T,
    _state: &GatewayState,
) -> std::result::Result<(), tokio::sync::mpsc::error::SendError<T>> {
    tx.send(frame).await
}

#[cfg(test)]
async fn send_pump_frame<T>(
    tx: &tokio::sync::mpsc::Sender<T>,
    frame: T,
    state: &GatewayState,
) -> std::result::Result<(), tokio::sync::mpsc::error::SendError<T>> {
    use std::future::Future as _;
    let mut fut = std::pin::pin!(tx.send(frame));
    let mut notified = false;
    std::future::poll_fn(|cx| match fut.as_mut().poll(cx) {
        std::task::Poll::Ready(res) => std::task::Poll::Ready(res),
        std::task::Poll::Pending => {
            if !notified {
                notified = true;
                state
                    .pump_send_pending_count
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                state.pump_send_pending.notify_waiters();
            }
            std::task::Poll::Pending
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        signatures::{new_key, public_key},
        tls,
    };
    use axum::http::HeaderMap;

    async fn fixture() -> (String, PublicKey, tokio::task::JoinHandle<()>) {
        let key = new_key();
        let pin = public_key(key.verifying_key());
        let (cert, private) = tls::certificate(&key).unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/file?grant=secret", tcp.local_addr().unwrap());
        let listener = tls::Listener::new(
            tcp,
            tls::server_config(cert.as_bytes(), private.as_bytes()).unwrap(),
        );
        let app = Router::new().route(
            "/file",
            any(|method: Method, headers: HeaderMap| async move {
                assert_eq!(method, Method::GET);
                assert_eq!(headers.get("range").unwrap(), "bytes=5-9");
                Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header("content-range", "bytes 5-9/10")
                    .header("content-length", "5")
                    .body(Body::from("56789"))
                    .unwrap()
            }),
        );
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (url, pin, task)
    }
    fn grant(url: String, key: PublicKey) -> FileGrant {
        FileGrant {
            url,
            host_public_key: key,
            expires_at_unix_ms: now() + 60000,
            storage_prefix: false,
            method: None,
            headers: Default::default(),
        }
    }

    #[tokio::test]
    async fn preparation_backoff_survives_the_pinned_gateway() {
        let key = new_key();
        let pin = public_key(key.verifying_key());
        let (cert, private) = tls::certificate(&key).unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/playlist.m3u8", tcp.local_addr().unwrap());
        let listener = tls::Listener::new(
            tcp,
            tls::server_config(cert.as_bytes(), private.as_bytes()).unwrap(),
        );
        let app = Router::new().fallback(any(|| async {
            Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .header("retry-after", "2")
                .header("x-internal-detail", "must-not-pass")
                .body(Body::from("preparing"))
                .unwrap()
        }));
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let local = gateway.register(&owner, grant(url, pin)).await.unwrap();
        let response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(local)
            .header("origin", "http://localhost")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()["retry-after"], "2");
        assert!(response.headers()["access-control-expose-headers"]
            .to_str()
            .unwrap()
            .split(',')
            .any(|h| h.trim().eq_ignore_ascii_case("retry-after")));
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert!(!response.headers().contains_key("x-internal-detail"));
        assert_eq!(response.text().await.unwrap(), "preparing");
        gateway.stop().await;
        server.abort();
    }

    #[tokio::test]
    async fn exact_upload_tickets_allow_only_put_to_the_original_pinned_resource() {
        let key = new_key();
        let pin = public_key(key.verifying_key());
        let (cert, private) = tls::certificate(&key).unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/upload?operation=one", tcp.local_addr().unwrap());
        let listener = tls::Listener::new(
            tcp,
            tls::server_config(cert.as_bytes(), private.as_bytes()).unwrap(),
        );
        let app = Router::new().route(
            "/upload",
            any(
                |method: Method,
                 axum::extract::RawQuery(query): axum::extract::RawQuery,
                 headers: HeaderMap,
                 body: axum::body::Bytes| async move {
                    assert_eq!(method, Method::PUT);
                    assert_eq!(query.as_deref(), Some("operation=one"));
                    let expected = if &body[..] == b"media" {
                        "Bearer one"
                    } else {
                        "Bearer two"
                    };
                    assert_eq!(headers["authorization"], expected);
                    StatusCode::CREATED
                },
            ),
        );
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let mut invalid = grant(url.clone(), pin.clone());
        invalid.method = Some("DELETE".into());
        assert!(gateway.register(&owner, invalid).await.is_err());
        let mut second = grant(url.clone(), pin.clone());
        second.method = Some("PUT".into());
        second
            .headers
            .insert("Authorization".into(), "Bearer two".into());
        let second = gateway.register(&owner, second).await.unwrap();
        let mut permission = grant(url, pin);
        permission.method = Some("PUT".into());
        permission
            .headers
            .insert("Authorization".into(), "Bearer one".into());
        let local = gateway.register(&owner, permission).await.unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        assert!(!client
            .get(&local)
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        assert!(!client
            .put(format!("{local}/other"))
            .body("media")
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        assert!(!client
            .put(format!("{local}?operation=two"))
            .body("media")
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        assert_eq!(
            client
                .put(&local)
                .body("media")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::CREATED
        );
        assert_eq!(
            client
                .put(&second)
                .body("second")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::CREATED
        );
        gateway.release(&owner, &local);
        assert!(!client
            .put(local)
            .body("media")
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        gateway.stop().await;
        task.abort();
    }

    #[tokio::test]
    async fn refreshing_expired_tickets_keeps_admitted_transfers_releasable() {
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let key = public_key(new_key().verifying_key());
        let url = "https://127.0.0.1/file".to_string();
        let old = gateway
            .register(&owner, grant(url.clone(), key.clone()))
            .await
            .unwrap();
        let id = old.strip_prefix(&gateway.base).unwrap();
        let active = {
            let tickets = gateway.state.tickets.lock().unwrap();
            let slot = tickets.get(id).unwrap().clone();
            {
                let mut guard = slot.grant.lock().unwrap();
                *guard = Arc::new(TicketGrant {
                    endpoint: guard.endpoint.clone(),
                    host_public_key: guard.host_public_key.clone(),
                    expires: 0,
                    prefix: guard.prefix,
                    method: guard.method.clone(),
                    headers: guard.headers.clone(),
                });
            }
            slot // The ownership held by an admitted streaming transfer.
        };
        let new = gateway.register(&owner, grant(url, key)).await.unwrap();
        assert!(!active.cancel.is_cancelled());
        assert!(gateway.state.tickets.lock().unwrap().contains_key(id));
        gateway.release(&owner, &old);
        assert!(active.cancel.is_cancelled());
        assert!(gateway
            .state
            .tickets
            .lock()
            .unwrap()
            .contains_key(new.strip_prefix(&gateway.base).unwrap()));
        gateway.stop().await;
    }

    #[tokio::test]
    async fn released_files_do_not_exhaust_capacity_and_retired_owners_cannot_touch_replacements() {
        let (url, key, server) = fixture().await;
        let gateway = FileGateway::start().await.unwrap();
        let session_a = gateway.owner();
        let page_a = session_a.child();
        let batch = || {
            (0..24)
                .map(|_| grant(url.clone(), key.clone()))
                .collect::<Vec<_>>()
        };
        let mut invalid = batch();
        invalid[23].url = "http://example.invalid".into();
        assert!(gateway.register_many(&page_a, invalid).await.is_err());
        assert!(gateway.state.tickets.lock().unwrap().is_empty());
        let tickets = gateway.register_many(&page_a, batch()).await.unwrap();
        assert_eq!(tickets.len(), 24);
        for ticket in tickets {
            gateway.release(&page_a, &ticket);
        }
        for _ in 0..512 {
            let local = gateway
                .register(&page_a, grant(url.clone(), key.clone()))
                .await
                .unwrap();
            gateway.release(&page_a, &local);
        }
        assert!(gateway.state.tickets.lock().unwrap().is_empty());
        let old = gateway
            .register(&page_a, grant(url.clone(), key.clone()))
            .await
            .unwrap();
        session_a.retire();
        let session_b = gateway.owner();
        let page_b = session_b.child();
        let current = gateway
            .register(&page_b, grant(url.clone(), key.clone()))
            .await
            .unwrap();
        assert!(gateway.register(&page_a, grant(url, key)).await.is_err());
        // Late A callbacks cannot delete B, even if accidentally handed B's URL.
        gateway.release(&page_a, &current);
        page_a.retire();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        assert!(!client.get(old).send().await.unwrap().status().is_success());
        assert!(client
            .get(&current)
            .header("range", "bytes=5-9")
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        page_b.retire();
        assert!(gateway.state.tickets.lock().unwrap().is_empty());
        assert!(!client
            .get(current)
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        gateway.stop().await;
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn dropping_one_page_keeps_its_sibling_alive_but_session_retirement_cancels_both() {
        let gateway = FileGateway::start().await.unwrap();
        let session = gateway.owner();
        let first = session.child();
        let second = session.child();
        let key = public_key(new_key().verifying_key());
        gateway
            .register(&first, grant("https://127.0.0.1/file".into(), key.clone()))
            .await
            .unwrap();
        gateway
            .register(&second, grant("https://127.0.0.1/file".into(), key))
            .await
            .unwrap();
        drop(first);
        assert!(!second.is_retired());
        assert_eq!(gateway.state.tickets.lock().unwrap().len(), 1);
        session.retire();
        assert!(second.is_retired());
        assert!(gateway.state.tickets.lock().unwrap().is_empty());
        gateway.stop().await;
    }

    #[tokio::test]
    async fn storage_checksum_and_metadata_survive_the_native_gateway() {
        use sha2::{Digest, Sha256};

        // Exercise an authenticated Storage upload contract over real pinned TLS.
        // Missing/incorrect checksums must not become successful uploads in transit.
        async fn upload(headers: HeaderMap, body: axum::body::Bytes) -> Response {
            assert_eq!(headers["authorization"], "Bearer session-token");
            assert!(!headers.contains_key("x-unrelated-header"));
            let digest = format!("{:x}", Sha256::digest(&body));
            if headers
                .get("x-meow-content-sha256")
                .and_then(|h| h.to_str().ok())
                != Some(digest.as_str())
            {
                return (StatusCode::BAD_REQUEST, "content SHA-256 mismatch").into_response();
            }
            Response::builder()
                .status(StatusCode::CREATED)
                .header("x-meow-object-id", "object-1")
                .header("x-meow-content-sha256", digest)
                .body(Body::from("stored"))
                .unwrap()
        }

        let key = new_key();
        let pin = public_key(key.verifying_key());
        let (cert, private) = tls::certificate(&key).unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "https://{}/storage/v1/11111111-1111-4111-8111-111111111111",
            tcp.local_addr().unwrap()
        );
        let listener = tls::Listener::new(
            tcp,
            tls::server_config(cert.as_bytes(), private.as_bytes()).unwrap(),
        );
        let app = Router::new().route(
            "/storage/v1/11111111-1111-4111-8111-111111111111/objects/file",
            axum::routing::put(upload),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let mut grant = grant(endpoint, pin);
        grant.storage_prefix = true;
        grant
            .headers
            .insert("Authorization".into(), "Bearer session-token".into());
        let local = format!(
            "{}/objects/file",
            gateway.register(&owner, grant).await.unwrap()
        );
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let preflight = client
            .request(Method::OPTIONS, &local)
            .header("Origin", "http://localhost")
            .header("Access-Control-Request-Method", "PUT")
            .header("Access-Control-Request-Headers", "x-meow-content-sha256")
            .send()
            .await
            .unwrap();
        assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
        assert!(preflight.headers()["access-control-allow-headers"]
            .to_str()
            .unwrap()
            .split(',')
            .any(|h| h.trim().eq_ignore_ascii_case("x-meow-content-sha256")));

        let digest = format!("{:x}", Sha256::digest(b"data"));
        let response = client
            .put(&local)
            .header("x-meow-content-sha256", &digest)
            .header("Authorization", "Bearer must-not-override-session")
            .header("x-unrelated-header", "must-not-pass")
            .body("data")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.headers()["x-meow-object-id"], "object-1");
        assert_eq!(response.headers()["x-meow-content-sha256"], digest);
        for name in ["x-meow-object-id", "x-meow-content-sha256"] {
            assert!(response.headers()["access-control-expose-headers"]
                .to_str()
                .unwrap()
                .split(',')
                .any(|h| h.trim().eq_ignore_ascii_case(name)));
        }
        assert_eq!(response.text().await.unwrap(), "stored");

        let rejected = client
            .put(&local)
            .header("x-meow-content-sha256", "0".repeat(64))
            .body("data")
            .send()
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
        assert_eq!(rejected.text().await.unwrap(), "content SHA-256 mismatch");
        gateway.stop().await;
        server.abort();
        let _ = server.await;
    }
    #[tokio::test]
    async fn range_uses_pinned_tls_and_logout_retires_ticket() {
        let (url, key, server) = fixture().await;
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let local = gateway.register(&owner, grant(url, key)).await.unwrap();
        let client = reqwest::Client::new();
        let response = client
            .get(&local)
            .header("Range", "bytes=5-9")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.headers()["content-range"], "bytes 5-9/10");
        assert_eq!(response.text().await.unwrap(), "56789");
        assert_eq!(
            client
                .put(&local)
                .body("overwrite")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_GATEWAY
        );
        owner.retire();
        assert_eq!(
            client.get(local).send().await.unwrap().status(),
            StatusCode::BAD_GATEWAY
        );
        gateway.stop().await;
        server.abort();
        let _ = server.await;
    }
    #[tokio::test]
    async fn wrong_host_key_and_plaintext_are_rejected() {
        let (url, _, server) = fixture().await;
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let key = public_key(new_key().verifying_key());
        assert!(gateway
            .register(&owner, grant(url.replace("https:", "http:"), key.clone()))
            .await
            .is_err());
        let direct = reqwest::Client::builder()
            .use_preconfigured_tls(tls::PeerPin::trusted(key.clone()).unwrap().config())
            .build()
            .unwrap();
        let failure = direct.get(&url).send().await.unwrap_err();
        assert!(
            tls::is_identity_error(&failure),
            "certificate rejection lost its classification: {failure:?}"
        );
        let local = gateway.register(&owner, grant(url, key)).await.unwrap();
        let response = reqwest::get(local).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        gateway.stop().await;
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn renew_preserves_stable_url_and_cancels_overlapping_generations_on_release_retire_and_stop(
    ) {
        #[derive(Clone, Copy)]
        enum Teardown {
            Release,
            RetireOwner,
            StopGateway,
        }

        for teardown in [
            Teardown::Release,
            Teardown::RetireOwner,
            Teardown::StopGateway,
        ] {
            let key = new_key();
            let pin = public_key(key.verifying_key());
            let (cert, private) = tls::certificate(&key).unwrap();
            let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!(
                "https://{}/artifact/v1/proxy/sess_1",
                tcp.local_addr().unwrap()
            );
            let listener = tls::Listener::new(
                tcp,
                tls::server_config(cert.as_bytes(), private.as_bytes()).unwrap(),
            );
            let pre_started = Arc::new(tokio::sync::Notify::new());
            let post_started = Arc::new(tokio::sync::Notify::new());
            let pre_started_srv = pre_started.clone();
            let post_started_srv = post_started.clone();
            let app = Router::new().route(
                "/artifact/v1/proxy/sess_1",
                any(move |headers: HeaderMap| {
                    let pre_started = pre_started_srv.clone();
                    let post_started = post_started_srv.clone();
                    async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        let range = headers
                            .get("range")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        if auth == "Bearer lease-1" && range == "bytes=0-99" {
                            let stream = async_stream::stream! {
                                yield Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"pre:"));
                                pre_started.notify_one();
                                std::future::pending::<()>().await;
                            };
                            return Response::builder()
                                .status(StatusCode::PARTIAL_CONTENT)
                                .header("content-range", "bytes 0-99/100")
                                .body(Body::from_stream(stream))
                                .unwrap();
                        }
                        if auth == "Bearer lease-2" && range == "bytes=10-14" {
                            return Response::builder()
                                .status(StatusCode::PARTIAL_CONTENT)
                                .header("content-range", "bytes 10-14/100")
                                .body(Body::from("renew"))
                                .unwrap();
                        }
                        if auth == "Bearer lease-2" && range == "bytes=20-99" {
                            let stream = async_stream::stream! {
                                yield Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"post:"));
                                post_started.notify_one();
                                std::future::pending::<()>().await;
                            };
                            return Response::builder()
                                .status(StatusCode::PARTIAL_CONTENT)
                                .header("content-range", "bytes 20-99/100")
                                .body(Body::from_stream(stream))
                                .unwrap();
                        }
                        StatusCode::UNAUTHORIZED.into_response()
                    }
                }),
            );
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let gateway = FileGateway::start().await.unwrap();
            let owner = gateway.owner();
            let mut initial = grant(url.clone(), pin.clone());
            initial
                .headers
                .insert("Authorization".into(), "Bearer lease-1".into());
            let local = gateway.register(&owner, initial).await.unwrap();
            let client = reqwest::Client::builder().no_proxy().build().unwrap();

            // Hold a pre-renewal stream open across renew().
            let mut pre_resp = client
                .get(&local)
                .header("Range", "bytes=0-99")
                .send()
                .await
                .unwrap();
            assert_eq!(pre_resp.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(&pre_resp.chunk().await.unwrap().unwrap()[..], b"pre:");
            pre_started.notified().await;

            // Rotate authorization under the exact same loopback URL without cancelling pre_resp.
            let mut renewed = grant(url, pin);
            renewed
                .headers
                .insert("Authorization".into(), "Bearer lease-2".into());
            gateway.renew(&owner, &local, renewed).await.unwrap();

            // Immediate request on the exact same URL uses lease-2.
            let probe = client
                .get(&local)
                .header("Range", "bytes=10-14")
                .send()
                .await
                .unwrap();
            assert_eq!(probe.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(probe.text().await.unwrap(), "renew");

            // Hold a post-renewal stream open concurrently with the pre-renewal stream.
            let mut post_resp = client
                .get(&local)
                .header("Range", "bytes=20-99")
                .send()
                .await
                .unwrap();
            assert_eq!(post_resp.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(&post_resp.chunk().await.unwrap().unwrap()[..], b"post:");
            post_started.notified().await;

            // Pre-renewal stream is STILL open until explicit teardown.
            assert!(
                tokio::time::timeout(std::time::Duration::from_millis(50), pre_resp.chunk())
                    .await
                    .is_err()
            );

            match teardown {
                Teardown::Release => gateway.release(&owner, &local),
                Teardown::RetireOwner => owner.retire(),
                Teardown::StopGateway => gateway.stop().await,
            }

            // BOTH pre-renewal and post-renewal streams terminate within a bounded timeout.
            let pre_end = tokio::time::timeout(std::time::Duration::from_secs(2), pre_resp.chunk())
                .await
                .expect("pre-renewal stream did not cancel promptly");
            assert!(pre_end.is_err() || pre_end.unwrap().is_none());

            let post_end =
                tokio::time::timeout(std::time::Duration::from_secs(2), post_resp.chunk())
                    .await
                    .expect("post-renewal stream did not cancel promptly");
            assert!(post_end.is_err() || post_end.unwrap().is_none());

            // Subsequent requests to the URL are rejected (or connection refused after stop).
            match teardown {
                Teardown::StopGateway => {
                    let follow = client.get(&local).send().await;
                    assert!(follow.is_err() || follow.unwrap().status() == StatusCode::BAD_GATEWAY);
                }
                Teardown::Release | Teardown::RetireOwner => {
                    assert_eq!(
                        client.get(&local).send().await.unwrap().status(),
                        StatusCode::BAD_GATEWAY
                    );
                    gateway.stop().await;
                }
            }
            server.abort();
            let _ = server.await;
        }
    }

    #[tokio::test]
    async fn renew_rejects_wrong_owner_retired_owner_unknown_url_host_key_resource_and_mode_change()
    {
        let gateway = FileGateway::start().await.unwrap();
        let owner_a = gateway.owner();
        let owner_b = gateway.owner();
        let key_a = public_key(new_key().verifying_key());
        let key_b = public_key(new_key().verifying_key());
        let url = "https://127.0.0.1:8443/artifact/v1/proxy/sess_2".to_string();
        let local = gateway
            .register(&owner_a, grant(url.clone(), key_a.clone()))
            .await
            .unwrap();

        // Wrong owner cannot renew.
        assert!(gateway
            .renew(&owner_b, &local, grant(url.clone(), key_a.clone()))
            .await
            .is_err());
        // Unknown or suffixed URL cannot renew.
        assert!(gateway
            .renew(
                &owner_a,
                &format!("{local}/extra"),
                grant(url.clone(), key_a.clone())
            )
            .await
            .is_err());
        assert!(gateway
            .renew(
                &owner_a,
                "http://127.0.0.1:1/files/missing",
                grant(url.clone(), key_a.clone())
            )
            .await
            .is_err());
        // Host public key cannot change on renew.
        assert!(gateway
            .renew(&owner_a, &local, grant(url.clone(), key_b))
            .await
            .is_err());
        // Upstream origin, path, or query cannot be retargeted on renew (even under same Host key).
        assert!(gateway
            .renew(
                &owner_a,
                &local,
                grant(
                    "https://127.0.0.1:9443/artifact/v1/proxy/sess_2".into(),
                    key_a.clone()
                )
            )
            .await
            .is_err());
        assert!(gateway
            .renew(
                &owner_a,
                &local,
                grant(
                    "https://127.0.0.1:8443/artifact/v1/proxy/sess_other".into(),
                    key_a.clone()
                )
            )
            .await
            .is_err());
        assert!(gateway
            .renew(
                &owner_a,
                &local,
                grant(
                    "https://127.0.0.1:8443/artifact/v1/proxy/sess_2?extra=1".into(),
                    key_a.clone()
                )
            )
            .await
            .is_err());
        // Exact PUT upload tickets cannot retarget origin or query operation on renew.
        let mut put_orig = grant(
            "https://127.0.0.1:8443/upload?operation=one".into(),
            key_a.clone(),
        );
        put_orig.method = Some("PUT".into());
        let put_local = gateway.register(&owner_a, put_orig).await.unwrap();
        for mut bad_put in [
            grant(
                "https://127.0.0.1:9443/upload?operation=one".into(),
                key_a.clone(),
            ),
            grant(
                "https://127.0.0.1:8443/upload?operation=two".into(),
                key_a.clone(),
            ),
        ] {
            bad_put.method = Some("PUT".into());
            assert!(gateway.renew(&owner_a, &put_local, bad_put).await.is_err());
        }

        // Mode/method/storage_prefix cannot change on renew.
        let mut put_grant = grant(url.clone(), key_a.clone());
        put_grant.method = Some("PUT".into());
        assert!(gateway.renew(&owner_a, &local, put_grant).await.is_err());
        let mut prefix_grant = grant(
            "https://127.0.0.1:8443/storage/v1/11111111-1111-4111-8111-111111111111".into(),
            key_a.clone(),
        );
        prefix_grant.storage_prefix = true;
        assert!(gateway.renew(&owner_a, &local, prefix_grant).await.is_err());
        // Expired grant (both before preparation and after preparation prior to swap) cannot
        // renew and leaves the existing grant intact and usable.
        let mut expired = grant(url.clone(), key_a.clone());
        expired.expires_at_unix_ms = 1;
        assert!(gateway.renew(&owner_a, &local, expired).await.is_err());
        let id = local.strip_prefix(&gateway.base).unwrap();
        let mut expired_after_prepare = gateway
            .prepare_grant(grant(url.clone(), key_a.clone()))
            .unwrap();
        expired_after_prepare.expires = now().saturating_sub(1);
        assert!(gateway
            .renew_prepared(&owner_a, id, expired_after_prepare)
            .is_err());
        assert!(
            gateway
                .state
                .tickets
                .lock()
                .unwrap()
                .get(id)
                .unwrap()
                .expires()
                > now()
        );
        // Retired owner cannot renew.
        owner_a.retire();
        assert!(gateway
            .renew(&owner_a, &local, grant(url, key_a))
            .await
            .is_err());

        gateway.stop().await;
    }

    #[tokio::test]
    async fn renew_expired_after_preparation_preserves_usable_original_grant() {
        let (url, key, server) = fixture().await;
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let local = gateway
            .register(&owner, grant(url.clone(), key.clone()))
            .await
            .unwrap();
        let id = local.strip_prefix(&gateway.base).unwrap();

        let mut prepared = gateway.prepare_grant(grant(url, key)).unwrap();
        prepared.expires = now().saturating_sub(1);
        let error = gateway
            .renew_prepared(&owner, id, prepared)
            .expect_err("expired prepared grant must fail at pre-swap check");
        assert!(
            error.to_string().contains("File authorization expired"),
            "unexpected renew error: {error:#}"
        );

        // The original valid grant must remain installed and serve requests cleanly.
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client
            .get(&local)
            .header("Range", "bytes=5-9")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(resp.text().await.unwrap(), "56789");

        gateway.stop().await;
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn release_and_owner_retirement_reclaim_backpressured_transfers_without_polling() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let key = new_key();
        let pin = public_key(key.verifying_key());
        let (cert, private) = tls::certificate(&key).unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/stream", tcp.local_addr().unwrap());
        let listener = tls::Listener::new(
            tcp,
            tls::server_config(cert.as_bytes(), private.as_bytes()).unwrap(),
        );
        let active_upstreams = Arc::new(AtomicUsize::new(0));
        let active_upstreams_app = active_upstreams.clone();
        struct DropCounter(Arc<AtomicUsize>);
        impl Drop for DropCounter {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let app = Router::new().route(
            "/stream",
            any(move || {
                let counter = active_upstreams_app.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    let guard = DropCounter(counter);
                    let stream = async_stream::stream! {
                        let _guard = guard;
                        // Yield distinct chunks to fill the 4-slot bounded pump channel and block
                        // the pump deterministically inside `tx.send(...)` (T3).
                        let chunk = axum::body::Bytes::from(vec![b'x'; 16 * 1024]);
                        for _ in 0..4096 {
                            yield Ok::<_, std::io::Error>(chunk.clone());
                            tokio::task::yield_now().await;
                        }
                    };
                    Response::builder()
                        .status(StatusCode::OK)
                        .header("content-type", "application/octet-stream")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }
            }),
        );
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let gateway = FileGateway::start().await.unwrap();

        async fn wait_for<F: Fn() -> bool>(cond: F) {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while !cond() {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("condition timed out");
        }

        // Wait deterministically until the pump's `tx.send(...)` future returns `Poll::Pending`
        // on the full 4-slot channel while the downstream response body stays unpolled (T3).
        async fn wait_pump_send_blocked(state: &GatewayState, before: usize) {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    let notified = state.pump_send_pending.notified();
                    if state.pump_send_pending_count.load(Ordering::SeqCst) > before {
                        break;
                    }
                    notified.await;
                }
            })
            .await
            .expect("pump must reach Poll::Pending on the full 4-slot channel (T3)");
        }

        // 1. Live release reclaims permit & tears down upstream while pump is blocked on full channel!
        let owner = gateway.owner();
        let local = gateway
            .register(&owner, grant(url.clone(), pin.clone()))
            .await
            .unwrap();
        let id_1 = local.strip_prefix(&gateway.base).unwrap().to_string();
        let pending_before_1 = gateway.state.pump_send_pending_count.load(Ordering::SeqCst);
        let req_1 = Request::builder()
            .method(Method::GET)
            .uri(format!("/files/{id_1}"))
            .body(Body::empty())
            .unwrap();
        let resp = serve_file(State(gateway.state.clone()), req_1).await;
        assert_eq!(resp.status(), StatusCode::OK);
        wait_pump_send_blocked(&gateway.state, pending_before_1).await;
        assert_eq!(gateway.state.slots.available_permits(), 31);
        assert_eq!(active_upstreams.load(Ordering::SeqCst), 1);
        // Keep `resp` alive and completely unpolled while releasing the ticket!
        gateway.release(&owner, &local);
        wait_for(|| {
            gateway.state.slots.available_permits() == 32
                && active_upstreams.load(Ordering::SeqCst) == 0
        })
        .await;
        // Polling the cancelled response later MUST fail rather than returning clean partial EOF.
        assert!(
            axum::body::to_bytes(resp.into_body(), 1024 * 1024)
                .await
                .is_err(),
            "released backpressured response must terminate with stream error when polled"
        );

        // 2. Owner retirement reclaims permit & tears down upstream while pump is blocked on full channel!
        let child = owner.child();
        let local_2 = gateway
            .register(&child, grant(url.clone(), pin.clone()))
            .await
            .unwrap();
        let id_2 = local_2.strip_prefix(&gateway.base).unwrap().to_string();
        let pending_before_2 = gateway.state.pump_send_pending_count.load(Ordering::SeqCst);
        let req_2 = Request::builder()
            .method(Method::GET)
            .uri(format!("/files/{id_2}"))
            .body(Body::empty())
            .unwrap();
        let resp_2 = serve_file(State(gateway.state.clone()), req_2).await;
        assert_eq!(resp_2.status(), StatusCode::OK);
        wait_pump_send_blocked(&gateway.state, pending_before_2).await;
        assert_eq!(gateway.state.slots.available_permits(), 31);
        assert_eq!(active_upstreams.load(Ordering::SeqCst), 1);
        child.retire();
        wait_for(|| {
            gateway.state.slots.available_permits() == 32
                && active_upstreams.load(Ordering::SeqCst) == 0
        })
        .await;
        assert!(
            axum::body::to_bytes(resp_2.into_body(), 1024 * 1024)
                .await
                .is_err(),
            "owner-retired backpressured response must terminate with stream error when polled"
        );

        gateway.stop().await;
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn expiry_cleanup_after_pump_completion_preserves_buffered_admitted_response() {
        let (url, key, server) = fixture().await;
        let gateway = FileGateway::start().await.unwrap();
        let owner = gateway.owner();
        let local = gateway
            .register(&owner, grant(url.clone(), key.clone()))
            .await
            .unwrap();
        let id = local.strip_prefix(&gateway.base).unwrap().to_string();

        // Invoke `serve_file` directly so the returned `Response<Body>` stays genuinely unpolled
        // while the spawned pump queues all data + EOF and exits (reclaiming its semaphore permit).
        let req = Request::builder()
            .method(Method::GET)
            .uri(format!("/files/{id}"))
            .header("range", "bytes=5-9")
            .body(Body::empty())
            .unwrap();
        let resp = serve_file(State(gateway.state.clone()), req).await;
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while gateway.state.slots.available_permits() < 32 {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("pump should finish queuing complete response and release its permit");

        // Expire the original ticket's grant, then trigger registration cleanup (`tickets.retain`).
        {
            let tickets = gateway.state.tickets.lock().unwrap();
            let slot = tickets.get(&id).unwrap();
            let mut guard = slot.grant.lock().unwrap();
            *guard = Arc::new(TicketGrant {
                endpoint: guard.endpoint.clone(),
                host_public_key: guard.host_public_key.clone(),
                expires: 0,
                prefix: guard.prefix,
                method: guard.method.clone(),
                headers: guard.headers.clone(),
            });
        }
        let _replacement = gateway
            .register(&owner, grant(url.clone(), key.clone()))
            .await
            .unwrap();
        assert!(
            gateway.state.tickets.lock().unwrap().contains_key(&id),
            "expired slot must remain retained until unpolled admitted response drains (B3)"
        );

        // Consuming the original admitted response MUST succeed with all buffered bytes (B3)!
        let body = axum::body::to_bytes(resp.into_body(), 1024)
            .await
            .expect("admitted buffered response must survive ticket expiry cleanup (B3)");
        assert_eq!(&body[..], b"56789");

        // Once the admitted response is consumed/dropped, subsequent registration cleanup evicts it.
        let _replacement_2 = gateway.register(&owner, grant(url, key)).await.unwrap();
        assert!(
            !gateway.state.tickets.lock().unwrap().contains_key(&id),
            "expired slot must be evicted once its admitted response drops"
        );

        gateway.stop().await;
        server.abort();
        let _ = server.await;
    }
}
