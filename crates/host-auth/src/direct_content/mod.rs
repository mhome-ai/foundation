//! One authenticated Host connection, many independently authorized reads.
//! The embedding native runtime owns the account/Client lifetime and exchanges the
//! offer over its authenticated control connection. No account credentials, per-file grants
//! or public URLs are issued by this layer.
use crate::p2p_transport::{
    http3::P2pHttp3Client, ice::IcePeer, quic, IceCredentials, P2pDiagnosticCode as Code, P2pError,
    P2pRole, P2pTransportConfig,
};
use core_api::host::auth::PublicKey;
use serde::{Deserialize, Serialize};
use std::{fmt, future::Future, sync::Arc};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

mod server;
pub use server::{answer, PendingHost};
#[cfg(test)]
mod tests;

/// Authenticated native control calls. Never send grants or media in these messages.
pub const GET_TARGET: &str = "/app/hub/content/get";
pub const CONNECT_TARGET: &str = "/app/hub/content/connect";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentBinding {
    pub target: ContentTarget,
    pub host_public_key: PublicKey,
}

/// Same direct-only discovery services as the App's WebRTC stack. STUN
/// discovers a UDP address. It does not carry file data or enable relay.
pub fn transport_config() -> P2pTransportConfig {
    let mut cfg = P2pTransportConfig::default();
    cfg.ice.stun_urls = vec![
        "stun:stun.l.google.com:19302".into(),
        "stun:stun.cloudflare.com:3478".into(),
    ];
    cfg
}

/// Space and generation must come from the live, authorized Host binding.
/// Neither side infers the caller's identity from the signaling payload.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentTarget {
    pub space_id: String,
    pub hub_id: String,
    pub hub_generation: String,
}

impl ContentTarget {
    fn validate(&self) -> Result<(), P2pError> {
        for field in [&self.space_id, &self.hub_id, &self.hub_generation] {
            if field.is_empty()
                || field.len() > 128
                || field.trim() != field
                || field.chars().any(char::is_control)
            {
                return Err(invalid_signal());
            }
        }
        if !self
            .hub_generation
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        {
            return Err(invalid_signal());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Direction {
    Offer,
    Answer,
}

/// Exchange all gathered candidates in one round trip. Responses must match
/// both the channel ID and the live target. The control-plane caller owns
/// authentication and duplicate request handling.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentSignal {
    direction: Direction,
    target: ContentTarget,
    channel_id: String,
    ufrag: String,
    pwd: String,
    candidates: Vec<String>,
}

impl fmt::Debug for ContentSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContentSignal")
            .field("candidate_count", &self.candidates.len())
            .finish_non_exhaustive()
    }
}

fn invalid_signal() -> P2pError {
    P2pError::protocol_error(
        Code::SignalingUnavailable,
        "invalid or stale content signal",
    )
}

impl ContentSignal {
    fn check(
        &self,
        direction: Direction,
        expected: &ContentTarget,
        channel_id: &str,
    ) -> Result<(), P2pError> {
        expected.validate()?;
        if self.direction != direction
            || self.target != *expected
            || self.channel_id != channel_id
            || channel_id.len() != 43
            || !channel_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || self.ufrag.len() != 8
            || self.pwd.len() != 24
            || !self
                .ufrag
                .bytes()
                .chain(self.pwd.bytes())
                .all(|b| b.is_ascii_alphanumeric())
            || !(1..=32).contains(&self.candidates.len())
            || self.candidates.iter().any(|s| {
                s.is_empty()
                    || s.len() > 1024
                    || !s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            })
        {
            return Err(invalid_signal());
        }
        Ok(())
    }

    fn install(self, peer: &IcePeer) -> Result<IceCredentials, P2pError> {
        for candidate in self.candidates {
            // The transport enforces direct UDP only. Do not expose SDP in errors.
            peer.add_remote_candidate(&candidate)
                .map_err(|_| invalid_signal())?;
        }
        Ok(IceCredentials {
            ufrag: self.ufrag,
            pwd: self.pwd,
        })
    }
}

async fn gather(
    peer: &mut IcePeer,
    direction: Direction,
    target: ContentTarget,
    channel_id: String,
) -> Result<ContentSignal, P2pError> {
    let credentials = peer.local_credentials().await;
    peer.gather_candidates()?;
    let mut candidates = Vec::new();
    while let Some(local) = peer.next_local_candidate().await? {
        candidates.push(local.candidate);
    }
    if candidates.is_empty() {
        return Err(P2pError::new(
            Code::NoDirectPath,
            "no direct content candidates",
        ));
    }
    let signal = ContentSignal {
        direction,
        target,
        channel_id,
        ufrag: credentials.ufrag,
        pwd: credentials.pwd,
        candidates,
    };
    signal.check(direction, &signal.target, &signal.channel_id)?;
    Ok(signal)
}

/// Local is the existing pinned LAN gateway. A direct path alone confers
/// no rights to read a resource. A cloud route is never selected here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadRoute {
    Local,
    P2p,
    /// No read was attempted. Only the resource Facade can authorize an alternative.
    NoDirectPath,
}

/// One instance per owner, authenticated target and network epoch. Clone for
/// concurrent requests. A failed attempt is shared too; the connection manager
/// explicitly retires the epoch before trying again. No implicit read retries.
#[derive(Clone)]
pub struct ContentChannel(Arc<Channel>);

struct Channel {
    owner_id: String,
    target: ContentTarget,
    pin: PublicKey,
    cancel: CancellationToken,
    client: OnceCell<Result<P2pHttp3Client, P2pError>>,
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl ContentChannel {
    pub(crate) fn new(
        owner_id: String,
        cancel: CancellationToken,
        target: ContentTarget,
        trusted_host_key: PublicKey,
    ) -> Result<Self, P2pError> {
        target.validate()?;
        crate::tls::PeerPin::trusted(trusted_host_key.clone())
            .map_err(|_| P2pError::identity_mismatch("invalid content host identity"))?;
        Ok(Self(Arc::new(Channel {
            owner_id,
            target,
            pin: trusted_host_key,
            cancel,
            client: OnceCell::new(),
        })))
    }

    pub(crate) fn retire(&self) {
        self.0.cancel.cancel();
    }

    /// Prefer a live LAN connection for this exact authenticated binding.
    /// Pass None when off LAN or when explicitly requesting P2P. A stale
    /// generation or conflicting Host key must be resolved by the runtime
    /// before any negotiation. Do not use a WebView-supplied LAN hint.
    pub async fn select_read_route<F, Fut>(
        &self,
        active_lan: Option<(&ContentTarget, &PublicKey)>,
        cfg: &P2pTransportConfig,
        exchange: F,
    ) -> Result<ReadRoute, P2pError>
    where
        F: FnOnce(ContentSignal) -> Fut,
        Fut: Future<Output = Result<ContentSignal, P2pError>>,
    {
        if self.0.cancel.is_cancelled() {
            return Err(closed());
        }
        if let Some((active, key)) = active_lan {
            if *active != self.0.target || *key != self.0.pin {
                return Err(P2pError::identity_mismatch("active LAN binding changed"));
            }
            return Ok(ReadRoute::Local);
        }
        use crate::p2p_transport::P2pErrorKind;
        match self.connect(cfg, exchange).await {
            Ok(()) => Ok(ReadRoute::P2p),
            Err(err)
                if err.code == Code::NoDirectPath
                    && !err.identity_mismatch
                    && !self.0.cancel.is_cancelled()
                    && matches!(err.kind, P2pErrorKind::NoDirectPath | P2pErrorKind::Timeout) =>
            {
                Ok(ReadRoute::NoDirectPath)
            }
            Err(err) => Err(err),
        }
    }

    /// The caller supplies authenticated signaling, never an address or Host
    /// identity from an untrusted offer. The first waiter owns negotiation.
    async fn connect<F, Fut>(&self, cfg: &P2pTransportConfig, exchange: F) -> Result<(), P2pError>
    where
        F: FnOnce(ContentSignal) -> Fut,
        Fut: Future<Output = Result<ContentSignal, P2pError>>,
    {
        let state = &self.0;
        let attempt = state.client.get_or_init(|| async {
            let mut peer = IcePeer::new(P2pRole::Client, cfg.ice.clone()).await?;
            let id = crate::signatures::random_id();
            let offer = gather(
                &mut peer,
                Direction::Offer,
                state.target.clone(),
                id.clone(),
            )
            .await?;
            let reply = tokio::time::timeout(cfg.ice.connect_timeout, exchange(offer))
                .await
                .map_err(|_| {
                    P2pError::timeout(Code::SignalingUnavailable, "content signal timeout")
                })?
                .map_err(|err| {
                    // A signal failure has no authority to report the outcome
                    // of local connectivity checks that never took place.
                    if err.code == Code::NoDirectPath {
                        P2pError::new(Code::SignalingUnavailable, "content signal rejected")
                    } else {
                        err
                    }
                })?;
            reply.check(Direction::Answer, &state.target, &id)?;
            let credentials = reply.install(&peer)?;
            let path = peer.connect(credentials, state.cancel.clone()).await?;
            let quic =
                quic::connect_client(path, state.pin.clone(), cfg, state.cancel.clone()).await?;
            let client = P2pHttp3Client::connect_with_config(quic, cfg).await?;
            let connection = client
                .session()
                .expect("connected HTTP/3 client")
                .connection()
                .clone();
            let cancel = state.cancel.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = cancel.cancelled() => connection.close(0u32.into(), b"content_retired"),
                    _ = connection.closed() => cancel.cancel(),
                }
            });
            Ok(client)
        });
        tokio::select! {
            biased;
            _ = state.cancel.cancelled() => Err(closed()),
            _ = attempt => self.client().map(|_| ()),
        }
    }

    pub fn is_ready(&self) -> bool {
        self.client().is_ok()
    }

    pub(crate) fn matches(&self, owner_id: &str, target: &ContentTarget, key: &PublicKey) -> bool {
        self.0.owner_id == owner_id
            && self.0.target == *target
            && self.0.pin == *key
            && !self.0.cancel.is_cancelled()
    }

    pub(crate) fn target(&self) -> &ContentTarget {
        &self.0.target
    }

    pub(crate) fn ticket_lifetime(&self) -> CancellationToken {
        self.0.cancel.child_token()
    }

    pub(crate) fn same_channel(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn client(&self) -> Result<&P2pHttp3Client, P2pError> {
        if self.0.cancel.is_cancelled() {
            return Err(closed());
        }
        let client = self
            .0
            .client
            .get()
            .ok_or_else(closed)?
            .as_ref()
            .map_err(Clone::clone)?;
        if client
            .session()
            .is_none_or(|s| s.connection().close_reason().is_some())
        {
            return Err(closed());
        }
        Ok(client)
    }
}

fn closed() -> P2pError {
    P2pError::closed(Code::NoDirectPath, "content channel unavailable")
}

// Only the Host's two exact read routes are admitted in this phase. No
// caller-supplied authority, prefix, storage mutation or arbitrary URL.
pub(crate) fn allowed_path(path: &str) -> bool {
    if let Some(id) = path.strip_prefix(core_api::ARTIFACT_PROXY_PATH_PREFIX) {
        return !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    }
    if let Some(grant) = path.strip_prefix(core_api::ARTIFACT_CONTENT_PATH_PREFIX) {
        return !grant.is_empty()
            && grant.len() <= 8192
            && grant.split('.').all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            });
    }
    false
}

pub(crate) const REQUEST_HEADERS: &[&str] = &[
    "authorization",
    "range",
    "if-range",
    "if-match",
    "if-none-match",
];
