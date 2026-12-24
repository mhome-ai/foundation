use super::*;
use crate::p2p_transport::{
    http3::{serve_http3_with_config, P2pHttp3ResponseWriter},
    P2pServerLimits, P2P_SERVER_NAME,
};
use axum::{
    body::Body,
    http::{Method, Request, Response, StatusCode},
    response::IntoResponse,
};
use core_api::client_identity::AuthenticatedClient;
use futures_util::StreamExt;

/// A pending answer owns its ICE sockets. The authenticated control-plane
/// handler must check membership, limit offers and supply the current target
/// from Host state *before* calling this function. Return the answer to that
/// caller and run serve concurrently. Drop on failed delivery or cancellation.
pub async fn answer(
    tenant_id: &str,
    client: &AuthenticatedClient,
    expected: &ContentTarget,
    offer: ContentSignal,
    cfg: &P2pTransportConfig,
    limits: &P2pServerLimits,
) -> Result<(ContentSignal, PendingHost), P2pError> {
    // Only trusted ingress can supply a verified App client. Neither the offer
    // nor the data-plane request can select or replace the connection owner.
    if client.app_client_id.is_none() || client.validate_for(tenant_id, &expected.space_id).is_err()
    {
        return Err(P2pError::new(
            Code::SignalingUnavailable,
            "registered App client required",
        ));
    }
    offer.check(Direction::Offer, expected, &offer.channel_id)?;
    // Bound sockets while gathering and waiting for nomination, before the
    // QUIC driver takes ownership of its own handshake/active permits.
    let admission = limits
        .handshake_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            P2pError::new(
                Code::SignalingUnavailable,
                "content negotiation capacity exhausted",
            )
        })?;
    let mut peer = IcePeer::new(P2pRole::Hub, cfg.ice.clone()).await?;
    let id = offer.channel_id.clone();
    let credentials = offer.install(&peer)?;
    let reply = gather(&mut peer, Direction::Answer, expected.clone(), id).await?;
    Ok((
        reply,
        PendingHost {
            client: Arc::new(client.clone()),
            peer,
            credentials,
            cfg: cfg.clone(),
            limits: limits.clone(),
            admission,
        },
    ))
}

pub struct PendingHost {
    client: Arc<AuthenticatedClient>,
    peer: IcePeer,
    credentials: IceCredentials,
    cfg: P2pTransportConfig,
    limits: P2pServerLimits,
    admission: tokio::sync::OwnedSemaphorePermit,
}

impl PendingHost {
    /// The supplied handler must enforce the same per-resource grants as the
    /// LAN content routes and match each grant against the authenticated client.
    /// Never route the general application router here.
    /// Tie shutdown to caller, Space and Hub generation revocation.
    pub async fn serve<F, Fut>(
        self,
        cert_pem: &[u8],
        signing_key: Arc<dyn rustls::sign::SigningKey>,
        shutdown: CancellationToken,
        handle: F,
    ) -> Result<(), P2pError>
    where
        F: Fn(Arc<AuthenticatedClient>, Request<Body>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Response<Body>> + Send + 'static,
    {
        let path = self
            .peer
            .connect(self.credentials, shutdown.clone())
            .await?;
        drop(self.admission);
        let session = quic::accept_server(
            path,
            cert_pem,
            signing_key,
            &self.limits,
            &self.cfg,
            shutdown.clone(),
        )
        .await?;
        let client = self.client;
        let handle = Arc::new(move |request| handle(client.clone(), request));
        serve_http3_with_config(
            session,
            self.cfg.max_concurrent_bidi_streams as usize,
            &self.cfg,
            shutdown,
            move |req, writer, cancel| {
                let handle = handle.clone();
                async move {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => (),
                        _ = serve_read(req, writer, handle) => (),
                    }
                }
            },
        )
        .await
    }
}

async fn serve_read<F, Fut>(
    req: Request<()>,
    mut writer: P2pHttp3ResponseWriter,
    handle: Arc<F>,
) -> Result<(), P2pError>
where
    F: Fn(Request<Body>) -> Fut,
    Fut: Future<Output = Response<Body>>,
{
    let head = req.method() == Method::HEAD;
    let mut response = if let Some(request) = read_request(req) {
        handle(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    };
    // An origin redirect is never a new authorized destination.
    if response.status().is_redirection() && response.status() != StatusCode::NOT_MODIFIED {
        response = StatusCode::BAD_GATEWAY.into_response();
    }
    let (mut parts, body) = response.into_parts();
    let upstream = std::mem::take(&mut parts.headers);
    for &name in crate::content_headers::RESPONSE_HEADERS {
        if let Some(value) = upstream.get(name) {
            parts.headers.insert(name, value.clone());
        }
    }
    writer.send_head(Response::from_parts(parts, ())).await?;
    if !head {
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let Ok(chunk) = chunk else {
                writer.abort(h3::error::Code::H3_INTERNAL_ERROR);
                return Ok(());
            };
            writer.send_chunk(chunk).await?;
        }
    }
    writer.finish().await
}

pub(super) fn read_request(req: Request<()>) -> Option<Request<Body>> {
    let uri = req.uri();
    if !matches!(*req.method(), Method::GET | Method::HEAD)
        || uri.scheme_str() != Some("https")
        || uri.authority()?.as_str() != P2P_SERVER_NAME
        || uri.query().is_some()
        || !super::allowed_path(uri.path())
    {
        return None;
    }
    let mut request = Request::builder().method(req.method()).uri(uri.path());
    for name in super::REQUEST_HEADERS {
        let mut values = req.headers().get_all(*name).iter();
        if let Some(value) = values.next() {
            if values.next().is_some() {
                return None;
            }
            request = request.header(*name, value);
        }
    }
    request.body(Body::empty()).ok()
}
