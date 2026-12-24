//! Pinned TLS 1.3 QUIC client and dedicated bounded-thread QUIC server over a nominated ICE path.
//!
//! Guarantees:
//! - Both endpoints disable fixed-bit greasing (`grease_quic_bit(false)`), disable 0-RTT, disable
//!   PMTUD (`mtu_discovery_config(None)`, fixed 1,200-byte MTU matching `may_fragment() == true`),
//!   enforce ALPN `h3`, and pin the Host P-256 certificate public key via `PeerPin`.
//! - During provisional ICE nomination, a genuine change in nominated `(local, remote)` tuple or
//!   pre-commit regression to `Negotiating` immediately aborts the stale attempt and restarts once
//!   a valid provisional nomination is available — with ALL handshake waits (including bridge
//!   attachment and path commitment) strictly bounded by the original `cfg.handshake_timeout` and
//!   cancellation token (`G1` / `G3`).
//! - Hub server sessions run on dedicated bounded OS threads (never Tokio's global blocking pool),
//!   gated by separate `active_sessions` and `handshake_slots` semaphores. Dropping `accept_server`
//!   signals immediate cancellation while worker-owned permits stay held until any blocked OS
//!   signing call returns and the worker thread exits.

use super::{
    ice::{AttachBridgeError, CommitPathError, EstablishedIcePath, IcePathState, PathTuple},
    socket::{IceAbstractUdpSocket, DEFAULT_OUTBOUND_DRAIN_TIMEOUT},
    P2pDiagnosticCode, P2pError, P2pServerLimits, P2pTransportConfig, SelectedPathInfo,
    P2P_H3_ALPN, P2P_SERVER_NAME,
};
use crate::tls::{is_identity_error, server_config_with_signing_key, PeerPin};
use core_api::host::auth::PublicKey;
use quinn::{
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
    ClientConfig as QuinnClientConfig, Connection, Endpoint, EndpointConfig,
    ServerConfig as QuinnServerConfig, TokioRuntime, TransportConfig, VarInt,
};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
    DigitallySignedStruct, Error as RustlsError, SignatureScheme,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

const GRACEFUL_CLOSE_IDLE_TIMEOUT: Duration = Duration::from_millis(200);
const WORKER_EXIT_WAIT_TIMEOUT: Duration = Duration::from_millis(400);

/// Wraps `PeerPin` to record exact certificate/signature rejections without string matching
/// against flattened QUIC `TransportError` messages.
#[derive(Debug, Clone)]
struct PinVerifier {
    inner: PeerPin,
    rejected: Arc<AtomicBool>,
}

impl PinVerifier {
    fn new(inner: PeerPin) -> (Self, Arc<AtomicBool>) {
        let rejected = Arc::new(AtomicBool::new(false));
        (
            Self {
                inner,
                rejected: rejected.clone(),
            },
            rejected,
        )
    }
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let res = self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        );
        if res.is_err() {
            self.rejected.store(true, Ordering::SeqCst);
        }
        res
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        let res = self.inner.verify_tls12_signature(message, cert, dss);
        if res.is_err() {
            self.rejected.store(true, Ordering::SeqCst);
        }
        res
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        let res = self.inner.verify_tls13_signature(message, cert, dss);
        if res.is_err() {
            self.rejected.store(true, Ordering::SeqCst);
        }
        res
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// Wraps a synchronous `rustls::sign::SigningKey` so a cancelled or expired QUIC server handshake
/// neither invokes the underlying signer nor transmits `CertificateVerify` / `Finished` over the
/// wire after a blocked OS signing call eventually returns.
#[derive(Debug)]
struct CancelCheckingSigningKey {
    inner: Arc<dyn rustls::sign::SigningKey>,
    cancel: CancellationToken,
    deadline: tokio::time::Instant,
}

#[derive(Debug)]
struct CancelCheckingSigner {
    inner: Box<dyn rustls::sign::Signer>,
    cancel: CancellationToken,
    deadline: tokio::time::Instant,
}

impl rustls::sign::SigningKey for CancelCheckingSigningKey {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn rustls::sign::Signer>> {
        Some(Box::new(CancelCheckingSigner {
            inner: self.inner.choose_scheme(offered)?,
            cancel: self.cancel.clone(),
            deadline: self.deadline,
        }))
    }

    fn algorithm(&self) -> rustls::SignatureAlgorithm {
        self.inner.algorithm()
    }

    fn public_key(&self) -> Option<rustls::pki_types::SubjectPublicKeyInfoDer<'_>> {
        self.inner.public_key()
    }
}

impl rustls::sign::Signer for CancelCheckingSigner {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, RustlsError> {
        if self.cancel.is_cancelled() || tokio::time::Instant::now() >= self.deadline {
            return Err(RustlsError::General(
                "QUIC server handshake cancelled or expired before signing".into(),
            ));
        }
        let sig = self.inner.sign(message)?;
        if self.cancel.is_cancelled() || tokio::time::Instant::now() >= self.deadline {
            return Err(RustlsError::General(
                "QUIC server handshake cancelled or expired during signing".into(),
            ));
        }
        Ok(sig)
    }

    fn scheme(&self) -> SignatureScheme {
        self.inner.scheme()
    }
}

/// Build a QUIC `EndpointConfig` with `grease_quic_bit(false)` on BOTH client and server so every
/// QUIC packet carries the fixed bit (`0x40`) required for RFC 7983 STUN demultiplexing.
pub fn build_endpoint_config() -> EndpointConfig {
    let mut cfg = EndpointConfig::default();
    cfg.grease_quic_bit(false);
    cfg
}

/// Build shared QUIC transport tuning: fixed 1,200-byte MTU with PMTUD disabled (honest for
/// standard UDP sockets without cross-platform DF enforcement), explicit flow-control windows,
/// keepalive, and idle timeout.
pub fn build_transport_config(cfg: &P2pTransportConfig) -> Result<Arc<TransportConfig>, P2pError> {
    let mut transport = TransportConfig::default();
    transport.initial_mtu(1200);
    transport.min_mtu(1200);
    transport.mtu_discovery_config(None);
    transport.max_concurrent_bidi_streams(VarInt::from_u32(cfg.max_concurrent_bidi_streams.max(1)));
    transport.max_concurrent_uni_streams(VarInt::from_u32(8));
    transport.stream_receive_window(VarInt::from_u32(cfg.stream_receive_window.max(64 * 1024)));
    transport.receive_window(VarInt::from_u32(cfg.receive_window.max(256 * 1024)));
    transport.send_window(cfg.send_window.max(256 * 1024));
    transport.keep_alive_interval(Some(cfg.keep_alive_interval));
    let idle = cfg.idle_timeout.try_into().map_err(|_| {
        P2pError::new(
            P2pDiagnosticCode::TransportHandshakeFailed,
            "invalid QUIC idle timeout",
        )
    })?;
    transport.max_idle_timeout(Some(idle));
    Ok(Arc::new(transport))
}

/// Build a pinned TLS 1.3 QUIC client config (ALPN `h3`, 0-RTT disabled, P-256 SPKI pin).
pub fn build_client_config(
    host_public_key: PublicKey,
    cfg: &P2pTransportConfig,
) -> Result<(QuinnClientConfig, PeerPin), P2pError> {
    let (client, pin, _) =
        build_client_config_with_rejection_flag(host_public_key, cfg, &[P2P_H3_ALPN])?;
    Ok((client, pin))
}

pub(crate) fn build_client_config_with_rejection_flag(
    host_public_key: PublicKey,
    cfg: &P2pTransportConfig,
    alpn: &[&[u8]],
) -> Result<(QuinnClientConfig, PeerPin, Arc<AtomicBool>), P2pError> {
    let pin = PeerPin::trusted(host_public_key).map_err(|err| {
        P2pError::identity_mismatch(format!("invalid pinned Host public key: {err}"))
    })?;
    let (verifier, rejected) = PinVerifier::new(pin.clone());
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .expect("TLS 1.3")
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(verifier))
    .with_no_client_auth();
    tls.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
    tls.enable_early_data = false;

    let quic_tls = QuicClientConfig::try_from(tls).map_err(|err| {
        P2pError::new(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("failed to construct QUIC TLS client config: {err}"),
        )
    })?;
    let mut client = QuinnClientConfig::new(Arc::new(quic_tls));
    client.transport_config(build_transport_config(cfg)?);
    Ok((client, pin, rejected))
}

/// Build a TLS 1.3 QUIC server config backed by a non-exportable `rustls::sign::SigningKey`
/// handle (ALPN `h3`, 0-RTT strictly disabled via `max_early_data_size = 0`).
pub fn build_server_config(
    cert_pem: &[u8],
    signing_key: Arc<dyn rustls::sign::SigningKey>,
    cfg: &P2pTransportConfig,
) -> Result<QuinnServerConfig, P2pError> {
    let mut tls = server_config_with_signing_key(cert_pem, signing_key).map_err(|err| {
        P2pError::new(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("invalid Host TLS certificate or signing key: {err}"),
        )
    })?;
    tls.alpn_protocols = vec![P2P_H3_ALPN.to_vec()];
    tls.max_early_data_size = 0;

    let quic_tls = QuicServerConfig::try_from(tls).map_err(|err| {
        P2pError::new(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("failed to construct QUIC TLS server config: {err}"),
        )
    })?;
    let mut server = QuinnServerConfig::with_crypto(Arc::new(quic_tls));
    server.transport_config(build_transport_config(cfg)?);
    Ok(server)
}

enum SessionOwnership {
    Client {
        endpoint: Endpoint,
        socket: Arc<IceAbstractUdpSocket>,
        ice_path: Box<EstablishedIcePath>,
    },
    Server {
        close_tx: Option<oneshot::Sender<(u64, &'static [u8])>>,
        driver_shutdown: CancellationToken,
        worker_done_rx: watch::Receiver<bool>,
    },
}

/// Established pinned QUIC session bound to one committed direct ICE path.
///
/// Graceful `close()` / `close_with_code()` transmits QUIC `CONNECTION_CLOSE`, bounds
/// `endpoint.wait_idle()`, drains queued outbound datagrams, and retires the ICE driver.
/// `Drop` performs non-blocking force-retirement without requiring an active Tokio runtime.
pub struct P2pQuicSession {
    connection: Connection,
    path_info: SelectedPathInfo,
    ownership: Option<SessionOwnership>,
}

impl std::fmt::Debug for P2pQuicSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("P2pQuicSession")
            .field("path_info", &self.path_info)
            .field("active", &self.ownership.is_some())
            .finish()
    }
}

impl P2pQuicSession {
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn path_info(&self) -> &SelectedPathInfo {
        &self.path_info
    }

    pub async fn close(self) {
        self.close_with_code(0, b"session_closed").await;
    }

    pub async fn close_with_code(mut self, code: u64, reason: &'static [u8]) {
        let Some(ownership) = self.ownership.take() else {
            return;
        };
        let var_code = VarInt::from_u64(code).unwrap_or(VarInt::MAX);
        match ownership {
            SessionOwnership::Client {
                endpoint,
                socket,
                ice_path,
            } => {
                self.connection.close(var_code, reason);
                endpoint.close(var_code, reason);
                let _ =
                    tokio::time::timeout(GRACEFUL_CLOSE_IDLE_TIMEOUT, endpoint.wait_idle()).await;
                socket.drain_and_close(DEFAULT_OUTBOUND_DRAIN_TIMEOUT).await;
                ice_path.close().await;
            }
            SessionOwnership::Server {
                mut close_tx,
                driver_shutdown,
                mut worker_done_rx,
            } => {
                if let Some(tx) = close_tx.take() {
                    let _ = tx.send((code, reason));
                }
                driver_shutdown.cancel();
                if !*worker_done_rx.borrow() {
                    let _ = tokio::time::timeout(WORKER_EXIT_WAIT_TIMEOUT, async {
                        while !*worker_done_rx.borrow() {
                            if worker_done_rx.changed().await.is_err() {
                                break;
                            }
                        }
                    })
                    .await;
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) async fn active_socket_count(&self) -> Option<usize> {
        match self.ownership.as_ref()? {
            SessionOwnership::Client { ice_path, .. } => Some(ice_path.active_socket_count().await),
            SessionOwnership::Server { .. } => None,
        }
    }
}

impl Drop for P2pQuicSession {
    fn drop(&mut self) {
        let Some(ownership) = self.ownership.take() else {
            return;
        };
        match ownership {
            SessionOwnership::Client {
                endpoint,
                socket,
                ice_path,
            } => {
                self.connection.close(0u32.into(), b"session_dropped");
                endpoint.close(0u32.into(), b"session_dropped");
                socket.force_close();
                ice_path.force_abort();
            }
            SessionOwnership::Server {
                mut close_tx,
                driver_shutdown,
                ..
            } => {
                self.connection.close(0u32.into(), b"session_dropped");
                if let Some(tx) = close_tx.take() {
                    let _ = tx.send((0, b"session_dropped"));
                }
                driver_shutdown.cancel();
            }
        }
    }
}

fn classify_client_handshake_error(
    err: &quinn::ConnectionError,
    rejected: &AtomicBool,
) -> P2pError {
    if rejected.load(Ordering::SeqCst) || is_identity_error(err) {
        return P2pError::identity_mismatch(format!("Host QUIC TLS identity rejected: {err}"));
    }
    if matches!(err, quinn::ConnectionError::TimedOut) {
        return P2pError::timeout(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("QUIC TLS handshake timed out: {err}"),
        );
    }
    P2pError::new(
        P2pDiagnosticCode::TransportHandshakeFailed,
        format!("QUIC TLS handshake failed: {err}"),
    )
}

enum PathWatchChange {
    NominationChanged(u64, PathTuple),
    RegressedToNegotiating,
    Lost(String),
}

async fn wait_for_nomination_change_or_loss(
    watch_rx: &mut watch::Receiver<IcePathState>,
    current_epoch: u64,
    current_tuple: PathTuple,
) -> PathWatchChange {
    loop {
        match watch_rx.borrow().clone() {
            IcePathState::Provisional { epoch, info } => {
                let next = PathTuple {
                    local_addr: info.local_addr,
                    remote_addr: info.remote_addr,
                };
                // Detect BOTH tuple shifts AND `A -> Negotiating -> A` epoch changes (`G1`).
                if epoch != current_epoch || next != current_tuple {
                    return PathWatchChange::NominationChanged(epoch, next);
                }
            }
            IcePathState::Committed(info) => {
                let next = PathTuple {
                    local_addr: info.local_addr,
                    remote_addr: info.remote_addr,
                };
                if next != current_tuple {
                    return PathWatchChange::NominationChanged(current_epoch, next);
                }
            }
            IcePathState::Negotiating => return PathWatchChange::RegressedToNegotiating,
            IcePathState::Lost(reason) => return PathWatchChange::Lost(reason),
        }
        if watch_rx.changed().await.is_err() {
            return PathWatchChange::Lost("ICE driver closed during handshake".into());
        }
    }
}

async fn wait_for_provisional_tuple(
    watch_rx: &mut watch::Receiver<IcePathState>,
    cancel: &CancellationToken,
    deadline: tokio::time::Instant,
    handshake_timeout: Duration,
    role_label: &str,
) -> Result<(u64, PathTuple), P2pError> {
    let wait_fut = async {
        loop {
            match watch_rx.borrow().clone() {
                IcePathState::Provisional { epoch, info } => {
                    return Ok((
                        epoch,
                        PathTuple {
                            local_addr: info.local_addr,
                            remote_addr: info.remote_addr,
                        },
                    ));
                }
                IcePathState::Committed(info) => {
                    return Ok((
                        0,
                        PathTuple {
                            local_addr: info.local_addr,
                            remote_addr: info.remote_addr,
                        },
                    ));
                }
                IcePathState::Lost(reason) => {
                    return Err(P2pError::connection_lost(
                        P2pDiagnosticCode::NoDirectPath,
                        reason,
                    ));
                }
                IcePathState::Negotiating => {}
            }
            if watch_rx.changed().await.is_err() {
                return Err(P2pError::connection_lost(
                    P2pDiagnosticCode::NoDirectPath,
                    "ICE driver closed while waiting for provisional nomination",
                ));
            }
        }
    };

    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(P2pError::cancelled(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("QUIC {role_label} handshake cancelled"),
        )),
        res = tokio::time::timeout_at(deadline, wait_fut) => match res {
            Ok(inner) => inner,
            Err(_) => Err(P2pError::timeout(
                P2pDiagnosticCode::TransportHandshakeFailed,
                format!(
                    "QUIC {role_label} handshake timed out after {}ms",
                    handshake_timeout.as_millis()
                ),
            )),
        }
    }
}

/// Dial a pinned TLS 1.3 QUIC connection as the native Client over a provisionally nominated ICE
/// path, retrying on provisional nomination shifts within `cfg.handshake_timeout` and committing
/// the path once TLS 1.3 succeeds.
pub async fn connect_client(
    ice_path: EstablishedIcePath,
    host_public_key: PublicKey,
    cfg: &P2pTransportConfig,
    cancel: CancellationToken,
) -> Result<P2pQuicSession, P2pError> {
    connect_client_with_alpn(ice_path, host_public_key, cfg, &[P2P_H3_ALPN], cancel).await
}

pub(crate) async fn connect_client_with_alpn(
    mut ice_path: EstablishedIcePath,
    host_public_key: PublicKey,
    cfg: &P2pTransportConfig,
    alpn: &[&[u8]],
    cancel: CancellationToken,
) -> Result<P2pQuicSession, P2pError> {
    let (client_cfg, pin, rejected) =
        match build_client_config_with_rejection_flag(host_public_key.clone(), cfg, alpn) {
            Ok(v) => v,
            Err(err) => {
                ice_path.close().await;
                return Err(err);
            }
        };

    let deadline = tokio::time::Instant::now() + cfg.handshake_timeout;
    let mut path_watch = ice_path.path_state_receiver();
    let mut attempt_epoch = ice_path.current_epoch();
    let mut attempt_tuple = ice_path.current_tuple();

    loop {
        if cancel.is_cancelled() {
            ice_path.close().await;
            return Err(P2pError::cancelled(
                P2pDiagnosticCode::TransportHandshakeFailed,
                "QUIC client handshake cancelled",
            ));
        }
        if tokio::time::Instant::now() >= deadline {
            ice_path.close().await;
            return Err(P2pError::timeout(
                P2pDiagnosticCode::TransportHandshakeFailed,
                format!(
                    "QUIC client handshake timed out after {}ms",
                    cfg.handshake_timeout.as_millis()
                ),
            ));
        }

        // Bound bridge attachment by the original handshake deadline & cancellation (`G3`).
        let attach_res = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                ice_path.close().await;
                return Err(P2pError::cancelled(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    "QUIC client handshake cancelled",
                ));
            }
            res = tokio::time::timeout_at(deadline, ice_path.attach_quic_bridge(attempt_tuple)) => match res {
                Ok(inner) => inner,
                Err(_) => {
                    ice_path.close().await;
                    return Err(P2pError::timeout(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        format!(
                            "QUIC client handshake timed out after {}ms",
                            cfg.handshake_timeout.as_millis()
                        ),
                    ));
                }
            }
        };
        let (socket, bridge_gen) = match attach_res {
            Ok(pair) => pair,
            Err(AttachBridgeError::NominationChanged { epoch, info }) => {
                attempt_epoch = epoch;
                attempt_tuple = PathTuple {
                    local_addr: info.local_addr,
                    remote_addr: info.remote_addr,
                };
                continue;
            }
            Err(AttachBridgeError::Negotiating) => {
                match wait_for_provisional_tuple(
                    &mut path_watch,
                    &cancel,
                    deadline,
                    cfg.handshake_timeout,
                    "client",
                )
                .await
                {
                    Ok((next_epoch, next_tuple)) => {
                        attempt_epoch = next_epoch;
                        attempt_tuple = next_tuple;
                        continue;
                    }
                    Err(err) => {
                        ice_path.close().await;
                        return Err(err);
                    }
                }
            }
            Err(AttachBridgeError::Failed(err)) => {
                ice_path.close().await;
                return Err(err);
            }
        };

        let endpoint = match Endpoint::new_with_abstract_socket(
            build_endpoint_config(),
            None,
            socket.clone(),
            Arc::new(TokioRuntime),
        ) {
            Ok(ep) => ep,
            Err(err) => {
                socket.force_close();
                ice_path.close().await;
                return Err(P2pError::new(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    format!("failed to create QUIC client endpoint: {err}"),
                ));
            }
        };

        let connecting = match endpoint.connect_with(
            client_cfg.clone(),
            attempt_tuple.remote_addr,
            P2P_SERVER_NAME,
        ) {
            Ok(connecting) => connecting,
            Err(err) => {
                endpoint.close(0u32.into(), b"connect_init_failed");
                socket.force_close();
                ice_path.close().await;
                return Err(P2pError::new(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    format!("failed to initiate QUIC connect: {err}"),
                ));
            }
        };

        enum AttemptOutcome {
            Connected(Connection),
            NominationChanged(u64, PathTuple),
            RegressedToNegotiating,
            Failed(P2pError),
        }

        let outcome = tokio::select! {
            biased;
            _ = cancel.cancelled() => AttemptOutcome::Failed(P2pError::cancelled(
                P2pDiagnosticCode::TransportHandshakeFailed,
                "QUIC client handshake cancelled",
            )),
            changed = wait_for_nomination_change_or_loss(&mut path_watch, attempt_epoch, attempt_tuple) => match changed {
                PathWatchChange::NominationChanged(next_epoch, next_tuple) => {
                    AttemptOutcome::NominationChanged(next_epoch, next_tuple)
                }
                PathWatchChange::RegressedToNegotiating => AttemptOutcome::RegressedToNegotiating,
                PathWatchChange::Lost(reason) => AttemptOutcome::Failed(P2pError::connection_lost(
                    P2pDiagnosticCode::NoDirectPath,
                    reason,
                )),
            },
            res = tokio::time::timeout_at(deadline, connecting) => match res {
                Ok(Ok(conn)) => AttemptOutcome::Connected(conn),
                Ok(Err(err)) => AttemptOutcome::Failed(classify_client_handshake_error(&err, &rejected)),
                Err(_) => AttemptOutcome::Failed(P2pError::timeout(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    format!(
                        "QUIC client handshake timed out after {}ms",
                        cfg.handshake_timeout.as_millis()
                    ),
                )),
            }
        };

        match outcome {
            AttemptOutcome::NominationChanged(next_epoch, next_tuple) => {
                endpoint.close(0u32.into(), b"ice_nomination_changed");
                socket.force_close();
                attempt_epoch = next_epoch;
                attempt_tuple = next_tuple;
                continue;
            }
            AttemptOutcome::RegressedToNegotiating => {
                endpoint.close(0u32.into(), b"ice_renegotiating");
                socket.force_close();
                match wait_for_provisional_tuple(
                    &mut path_watch,
                    &cancel,
                    deadline,
                    cfg.handshake_timeout,
                    "client",
                )
                .await
                {
                    Ok((next_epoch, next_tuple)) => {
                        attempt_epoch = next_epoch;
                        attempt_tuple = next_tuple;
                        continue;
                    }
                    Err(err) => {
                        ice_path.close().await;
                        return Err(err);
                    }
                }
            }
            AttemptOutcome::Failed(err) => {
                endpoint.close(0u32.into(), b"handshake_failed");
                socket.force_close();
                ice_path.close().await;
                return Err(err);
            }
            AttemptOutcome::Connected(connection) => {
                if rejected.load(Ordering::SeqCst) || pin.require_key(&host_public_key).is_err() {
                    connection.close(0u32.into(), b"identity_mismatch");
                    endpoint.close(0u32.into(), b"identity_mismatch");
                    socket.force_close();
                    ice_path.close().await;
                    return Err(P2pError::identity_mismatch("Host QUIC TLS pin mismatch"));
                }

                // Bound path commitment by the original handshake deadline & cancellation (`G3`)
                // and verify the live bridge generation (`G1`).
                let commit_res = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        connection.close(0u32.into(), b"handshake_cancelled");
                        endpoint.close(0u32.into(), b"handshake_cancelled");
                        socket.force_close();
                        ice_path.close().await;
                        return Err(P2pError::cancelled(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            "QUIC client handshake cancelled before path commitment",
                        ));
                    }
                    res = tokio::time::timeout_at(deadline, ice_path.commit_path(attempt_tuple, bridge_gen)) => match res {
                        Ok(inner) => inner,
                        Err(_) => {
                            connection.close(0u32.into(), b"handshake_timeout");
                            endpoint.close(0u32.into(), b"handshake_timeout");
                            socket.force_close();
                            ice_path.close().await;
                            return Err(P2pError::timeout(
                                P2pDiagnosticCode::TransportHandshakeFailed,
                                format!(
                                    "QUIC client handshake timed out after {}ms",
                                    cfg.handshake_timeout.as_millis()
                                ),
                            ));
                        }
                    }
                };

                match commit_res {
                    Ok(committed_info) => {
                        return Ok(P2pQuicSession {
                            connection,
                            path_info: committed_info,
                            ownership: Some(SessionOwnership::Client {
                                endpoint,
                                socket,
                                ice_path: Box::new(ice_path),
                            }),
                        });
                    }
                    Err(CommitPathError::NominationChanged { epoch, info })
                    | Err(CommitPathError::BridgeRetired { epoch, info }) => {
                        connection.close(0u32.into(), b"ice_nomination_changed");
                        endpoint.close(0u32.into(), b"ice_nomination_changed");
                        socket.force_close();
                        attempt_epoch = epoch;
                        attempt_tuple = PathTuple {
                            local_addr: info.local_addr,
                            remote_addr: info.remote_addr,
                        };
                        continue;
                    }
                    Err(CommitPathError::Negotiating) => {
                        connection.close(0u32.into(), b"ice_renegotiating");
                        endpoint.close(0u32.into(), b"ice_renegotiating");
                        socket.force_close();
                        match wait_for_provisional_tuple(
                            &mut path_watch,
                            &cancel,
                            deadline,
                            cfg.handshake_timeout,
                            "client",
                        )
                        .await
                        {
                            Ok((next_epoch, next_tuple)) => {
                                attempt_epoch = next_epoch;
                                attempt_tuple = next_tuple;
                                continue;
                            }
                            Err(err) => {
                                ice_path.close().await;
                                return Err(err);
                            }
                        }
                    }
                    Err(CommitPathError::Failed(err)) => {
                        connection.close(0u32.into(), b"commit_failed");
                        endpoint.close(0u32.into(), b"commit_failed");
                        socket.force_close();
                        ice_path.close().await;
                        return Err(err);
                    }
                }
            }
        }
    }
}

/// RAII handoff envelope from the dedicated server thread back to `accept_server`.
/// If dropped before `accept_server` converts it into a `P2pQuicSession` (e.g. caller dropped
/// `accept_server` right after `ready_tx.send(Ok(..))`), `Drop` immediately signals shutdown to
/// the dedicated thread so no session or permit is ever stranded.
pub(crate) struct ServerDriverReady {
    pub(crate) connection: Connection,
    pub(crate) path_info: SelectedPathInfo,
    pub(crate) close_tx: Option<oneshot::Sender<(u64, &'static [u8])>>,
    pub(crate) driver_shutdown: CancellationToken,
    pub(crate) worker_done_rx: watch::Receiver<bool>,
    pub(crate) disarmed: bool,
}

impl ServerDriverReady {
    fn into_session(mut self) -> P2pQuicSession {
        self.disarmed = true;
        P2pQuicSession {
            connection: self.connection.clone(),
            path_info: self.path_info.clone(),
            ownership: Some(SessionOwnership::Server {
                close_tx: self.close_tx.take(),
                driver_shutdown: self.driver_shutdown.clone(),
                worker_done_rx: self.worker_done_rx.clone(),
            }),
        }
    }
}

impl Drop for ServerDriverReady {
    fn drop(&mut self) {
        if !self.disarmed {
            self.connection.close(0u32.into(), b"handoff_dropped");
            if let Some(tx) = self.close_tx.take() {
                let _ = tx.send((0, b"handoff_dropped"));
            }
            self.driver_shutdown.cancel();
        }
    }
}

struct AcceptCancelGuard {
    internal_cancel: CancellationToken,
    driver_shutdown: CancellationToken,
    disarmed: bool,
}

impl AcceptCancelGuard {
    fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for AcceptCancelGuard {
    fn drop(&mut self) {
        if !self.disarmed {
            self.internal_cancel.cancel();
            self.driver_shutdown.cancel();
        }
    }
}

/// Accept one pinned TLS 1.3 QUIC connection on the Hub over a nominated ICE path.
///
/// Runs on a dedicated bounded OS thread (never Tokio's global blocking pool):
/// 1. Reserves `limits.active_sessions` BEFORE spawning the dedicated thread.
/// 2. Acquires `limits.handshake_slots` inside the worker BEFORE entering TLS handshake /
///    synchronous Host signing, releasing it once handshake settles while keeping `active_sessions`
///    until the dedicated thread exits.
/// 3. Dropping the `accept_server` future signals immediate cancellation so the caller returns
///    promptly, while worker-owned permits stay held until any blocked synchronous signing call
///    returns and the worker thread exits cleanly.
pub async fn accept_server(
    ice_path: EstablishedIcePath,
    cert_pem: &[u8],
    signing_key: Arc<dyn rustls::sign::SigningKey>,
    limits: &P2pServerLimits,
    cfg: &P2pTransportConfig,
    cancel: CancellationToken,
) -> Result<P2pQuicSession, P2pError> {
    let deadline = tokio::time::Instant::now() + cfg.handshake_timeout;
    let internal_cancel = CancellationToken::new();
    let driver_shutdown = CancellationToken::new();
    let guarded_signing_key: Arc<dyn rustls::sign::SigningKey> =
        Arc::new(CancelCheckingSigningKey {
            inner: signing_key,
            cancel: internal_cancel.clone(),
            deadline,
        });
    let server_cfg = match build_server_config(cert_pem, guarded_signing_key, cfg) {
        Ok(cfg) => cfg,
        Err(err) => {
            ice_path.close().await;
            return Err(err);
        }
    };

    let mut drop_guard = AcceptCancelGuard {
        internal_cancel: internal_cancel.clone(),
        driver_shutdown: driver_shutdown.clone(),
        disarmed: false,
    };

    // 1. Reserve active session capacity BEFORE creating the dedicated OS thread.
    let active_permit = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            ice_path.close().await;
            return Err(P2pError::cancelled(
                P2pDiagnosticCode::TransportHandshakeFailed,
                "QUIC server handshake cancelled before active-session admission",
            ));
        }
        res = tokio::time::timeout_at(deadline, limits.active_sessions.clone().acquire_owned()) => {
            match res {
                Ok(Ok(permit)) => permit,
                Ok(Err(_)) => {
                    ice_path.close().await;
                    return Err(P2pError::closed(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        "QUIC server active-session pool closed",
                    ));
                }
                Err(_) => {
                    ice_path.close().await;
                    return Err(P2pError::timeout(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        "QUIC server active-session capacity exhausted",
                    ));
                }
            }
        }
    };

    let (ready_tx, ready_rx) = oneshot::channel::<Result<ServerDriverReady, P2pError>>();
    let (close_tx, close_rx) = oneshot::channel::<(u64, &'static [u8])>();
    let (worker_done_tx, worker_done_rx) = watch::channel(false);

    let handshake_slots = limits.handshake_slots.clone();
    let worker_cancel = internal_cancel.clone();
    let worker_shutdown = driver_shutdown.clone();
    let worker_done_rx_for_ready = worker_done_rx.clone();
    let handshake_timeout = cfg.handshake_timeout;

    let spawn_res = std::thread::Builder::new()
        .name("p2p-quic-session".into())
        .spawn(move || {
            // `active_permit` stays owned by this dedicated OS thread until thread exit.
            let _active_permit = active_permit;
            run_dedicated_server_session(
                ice_path,
                server_cfg,
                handshake_slots,
                deadline,
                handshake_timeout,
                worker_cancel,
                worker_shutdown,
                ready_tx,
                close_tx,
                close_rx,
                worker_done_rx_for_ready,
            );
            let _ = worker_done_tx.send(true);
        });

    if let Err(err) = spawn_res {
        return Err(P2pError::new(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("failed to spawn dedicated P2P QUIC session thread: {err}"),
        ));
    }

    let ready = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            internal_cancel.cancel();
            driver_shutdown.cancel();
            Err(P2pError::cancelled(
                P2pDiagnosticCode::TransportHandshakeFailed,
                "QUIC server handshake cancelled",
            ))
        }
        res = tokio::time::timeout_at(deadline, ready_rx) => match res {
            Ok(Ok(inner)) => inner,
            Ok(Err(_)) => Err(P2pError::connection_lost(
                P2pDiagnosticCode::TransportHandshakeFailed,
                "QUIC server session worker terminated unexpectedly",
            )),
            Err(_) => {
                internal_cancel.cancel();
                driver_shutdown.cancel();
                Err(P2pError::timeout(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    format!(
                        "QUIC server handshake timed out after {}ms",
                        cfg.handshake_timeout.as_millis()
                    ),
                ))
            }
        }
    };

    match ready {
        Ok(driver_ready) => {
            drop_guard.disarm();
            Ok(driver_ready.into_session())
        }
        Err(err) => Err(err),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_dedicated_server_session(
    mut ice_path: EstablishedIcePath,
    server_cfg: QuinnServerConfig,
    handshake_slots: Arc<tokio::sync::Semaphore>,
    deadline: tokio::time::Instant,
    handshake_timeout: Duration,
    worker_cancel: CancellationToken,
    worker_shutdown: CancellationToken,
    ready_tx: oneshot::Sender<Result<ServerDriverReady, P2pError>>,
    close_tx: oneshot::Sender<(u64, &'static [u8])>,
    close_rx: oneshot::Receiver<(u64, &'static [u8])>,
    worker_done_rx: watch::Receiver<bool>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            ice_path.force_abort();
            let _ = ready_tx.send(Err(P2pError::new(
                P2pDiagnosticCode::TransportHandshakeFailed,
                format!("failed to build dedicated P2P QUIC runtime: {err}"),
            )));
            return;
        }
    };

    runtime.block_on(async move {
        if worker_cancel.is_cancelled() || tokio::time::Instant::now() >= deadline {
            ice_path.close().await;
            let _ = ready_tx.send(Err(P2pError::timeout(
                P2pDiagnosticCode::TransportHandshakeFailed,
                "QUIC server handshake expired before start",
            )));
            return;
        }

        // 2. Acquire handshake signing slot inside the worker before entering TLS handshake.
        let handshake_permit = tokio::select! {
            biased;
            _ = worker_cancel.cancelled() => {
                ice_path.close().await;
                let _ = ready_tx.send(Err(P2pError::cancelled(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    "QUIC server handshake cancelled before signing slot acquisition",
                )));
                return;
            }
            res = tokio::time::timeout_at(deadline, handshake_slots.acquire_owned()) => match res {
                Ok(Ok(permit)) => permit,
                Ok(Err(_)) => {
                    ice_path.close().await;
                    let _ = ready_tx.send(Err(P2pError::closed(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        "QUIC server handshake signing pool closed",
                    )));
                    return;
                }
                Err(_) => {
                    ice_path.close().await;
                    let _ = ready_tx.send(Err(P2pError::timeout(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        "QUIC server handshake signing pool busy",
                    )));
                    return;
                }
            }
        };
        let mut handshake_permit = Some(handshake_permit);

        let mut path_watch = ice_path.path_state_receiver();
        let mut attempt_epoch = ice_path.current_epoch();
        let mut attempt_tuple = ice_path.current_tuple();

        let established = loop {
            if worker_cancel.is_cancelled() || tokio::time::Instant::now() >= deadline {
                drop(handshake_permit.take());
                ice_path.close().await;
                let _ = ready_tx.send(Err(P2pError::timeout(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    "QUIC server handshake cancelled or expired",
                )));
                return;
            }

            // Bound bridge attachment by the original handshake deadline & cancellation (`G3`).
            let attach_res = tokio::select! {
                biased;
                _ = worker_cancel.cancelled() => {
                    drop(handshake_permit.take());
                    ice_path.close().await;
                    let _ = ready_tx.send(Err(P2pError::cancelled(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        "QUIC server handshake cancelled",
                    )));
                    return;
                }
                res = tokio::time::timeout_at(deadline, ice_path.attach_quic_bridge(attempt_tuple)) => match res {
                    Ok(inner) => inner,
                    Err(_) => {
                        drop(handshake_permit.take());
                        ice_path.close().await;
                        let _ = ready_tx.send(Err(P2pError::timeout(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            format!(
                                "QUIC server TLS handshake timed out after {}ms",
                                handshake_timeout.as_millis()
                            ),
                        )));
                        return;
                    }
                }
            };
            let (socket, bridge_gen) = match attach_res {
                Ok(pair) => pair,
                Err(AttachBridgeError::NominationChanged { epoch, info }) => {
                    attempt_epoch = epoch;
                    attempt_tuple = PathTuple {
                        local_addr: info.local_addr,
                        remote_addr: info.remote_addr,
                    };
                    continue;
                }
                Err(AttachBridgeError::Negotiating) => {
                    match wait_for_provisional_tuple(
                        &mut path_watch,
                        &worker_cancel,
                        deadline,
                        handshake_timeout,
                        "server",
                    )
                    .await
                    {
                        Ok((next_epoch, next_tuple)) => {
                            attempt_epoch = next_epoch;
                            attempt_tuple = next_tuple;
                            continue;
                        }
                        Err(err) => {
                            drop(handshake_permit.take());
                            ice_path.close().await;
                            let _ = ready_tx.send(Err(err));
                            return;
                        }
                    }
                }
                Err(AttachBridgeError::Failed(err)) => {
                    drop(handshake_permit.take());
                    ice_path.close().await;
                    let _ = ready_tx.send(Err(err));
                    return;
                }
            };

            let endpoint = match Endpoint::new_with_abstract_socket(
                build_endpoint_config(),
                Some(server_cfg.clone()),
                socket.clone(),
                Arc::new(TokioRuntime),
            ) {
                Ok(ep) => ep,
                Err(err) => {
                    socket.force_close();
                    drop(handshake_permit.take());
                    ice_path.close().await;
                    let _ = ready_tx.send(Err(P2pError::new(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        format!("failed to create QUIC server endpoint: {err}"),
                    )));
                    return;
                }
            };

            enum AcceptAttempt {
                Connected(Connection),
                NominationChanged(u64, PathTuple),
                RegressedToNegotiating,
                Failed(P2pError),
            }

            let attempt = tokio::select! {
                biased;
                _ = worker_cancel.cancelled() => AcceptAttempt::Failed(P2pError::cancelled(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    "QUIC server handshake cancelled",
                )),
                changed = wait_for_nomination_change_or_loss(&mut path_watch, attempt_epoch, attempt_tuple) => match changed {
                    PathWatchChange::NominationChanged(next_epoch, next_tuple) => {
                        AcceptAttempt::NominationChanged(next_epoch, next_tuple)
                    }
                    PathWatchChange::RegressedToNegotiating => AcceptAttempt::RegressedToNegotiating,
                    PathWatchChange::Lost(reason) => AcceptAttempt::Failed(P2pError::connection_lost(
                        P2pDiagnosticCode::NoDirectPath,
                        reason,
                    )),
                },
                res = tokio::time::timeout_at(deadline, async {
                    let incoming = endpoint.accept().await.ok_or_else(|| {
                        P2pError::closed(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            "QUIC server endpoint closed before incoming connection",
                        )
                    })?;
                    // Disable additional incoming connections once the intended session arrives.
                    endpoint.set_server_config(None);
                    let connecting = incoming.accept().map_err(|err| {
                        P2pError::new(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            format!("failed to accept incoming QUIC connection: {err}"),
                        )
                    })?;
                    connecting.await.map_err(|err| {
                        P2pError::new(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            format!("QUIC server TLS handshake failed: {err}"),
                        )
                    })
                }) => match res {
                    Ok(Ok(conn)) => AcceptAttempt::Connected(conn),
                    Ok(Err(err)) => AcceptAttempt::Failed(err),
                    Err(_) => AcceptAttempt::Failed(P2pError::timeout(
                        P2pDiagnosticCode::TransportHandshakeFailed,
                        format!(
                            "QUIC server TLS handshake timed out after {}ms",
                            handshake_timeout.as_millis()
                        ),
                    )),
                }
            };

            match attempt {
                AcceptAttempt::NominationChanged(next_epoch, next_tuple) => {
                    endpoint.set_server_config(None);
                    endpoint.close(0u32.into(), b"ice_nomination_changed");
                    socket.force_close();
                    attempt_epoch = next_epoch;
                    attempt_tuple = next_tuple;
                    continue;
                }
                AcceptAttempt::RegressedToNegotiating => {
                    endpoint.set_server_config(None);
                    endpoint.close(0u32.into(), b"ice_renegotiating");
                    socket.force_close();
                    match wait_for_provisional_tuple(
                        &mut path_watch,
                        &worker_cancel,
                        deadline,
                        handshake_timeout,
                        "server",
                    )
                    .await
                    {
                        Ok((next_epoch, next_tuple)) => {
                            attempt_epoch = next_epoch;
                            attempt_tuple = next_tuple;
                            continue;
                        }
                        Err(err) => {
                            drop(handshake_permit.take());
                            ice_path.close().await;
                            let _ = ready_tx.send(Err(err));
                            return;
                        }
                    }
                }
                AcceptAttempt::Failed(err) => {
                    endpoint.set_server_config(None);
                    endpoint.close(0u32.into(), b"handshake_failed");
                    socket.force_close();
                    drop(handshake_permit.take());
                    ice_path.close().await;
                    let _ = ready_tx.send(Err(err));
                    return;
                }
                AcceptAttempt::Connected(connection) => {
                    // Re-check cancellation and deadline after synchronous signing settles so
                    // late handshakes never enter application IO.
                    if worker_cancel.is_cancelled() || tokio::time::Instant::now() >= deadline {
                        connection.close(0u32.into(), b"handshake_expired");
                        endpoint.close(0u32.into(), b"handshake_expired");
                        socket.force_close();
                        drop(handshake_permit.take());
                        ice_path.close().await;
                        let _ = ready_tx.send(Err(P2pError::timeout(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            "QUIC server handshake cancelled or expired during signing",
                        )));
                        return;
                    }

                    // Bound path commitment by the original handshake deadline & cancellation (`G3`)
                    // and require the live bridge generation (`G1`).
                    let commit_res = tokio::select! {
                        biased;
                        _ = worker_cancel.cancelled() => {
                            connection.close(0u32.into(), b"handshake_cancelled");
                            endpoint.close(0u32.into(), b"handshake_cancelled");
                            socket.force_close();
                            drop(handshake_permit.take());
                            ice_path.close().await;
                            let _ = ready_tx.send(Err(P2pError::cancelled(
                                P2pDiagnosticCode::TransportHandshakeFailed,
                                "QUIC server handshake cancelled before path commitment",
                            )));
                            return;
                        }
                        res = tokio::time::timeout_at(deadline, ice_path.commit_path(attempt_tuple, bridge_gen)) => match res {
                            Ok(inner) => inner,
                            Err(_) => {
                                connection.close(0u32.into(), b"handshake_timeout");
                                endpoint.close(0u32.into(), b"handshake_timeout");
                                socket.force_close();
                                drop(handshake_permit.take());
                                ice_path.close().await;
                                let _ = ready_tx.send(Err(P2pError::timeout(
                                    P2pDiagnosticCode::TransportHandshakeFailed,
                                    format!(
                                        "QUIC server TLS handshake timed out after {}ms",
                                        handshake_timeout.as_millis()
                                    ),
                                )));
                                return;
                            }
                        }
                    };

                    match commit_res {
                        Ok(committed_info) => {
                            // Release signing slot once handshake & commitment settle; retain
                            // `_active_permit` for the full lifetime of the dedicated thread.
                            drop(handshake_permit.take());
                            break (connection, endpoint, socket, committed_info);
                        }
                        Err(CommitPathError::NominationChanged { epoch, info })
                        | Err(CommitPathError::BridgeRetired { epoch, info }) => {
                            connection.close(0u32.into(), b"ice_nomination_changed");
                            endpoint.close(0u32.into(), b"ice_nomination_changed");
                            socket.force_close();
                            attempt_epoch = epoch;
                            attempt_tuple = PathTuple {
                                local_addr: info.local_addr,
                                remote_addr: info.remote_addr,
                            };
                            continue;
                        }
                        Err(CommitPathError::Negotiating) => {
                            connection.close(0u32.into(), b"ice_renegotiating");
                            endpoint.close(0u32.into(), b"ice_renegotiating");
                            socket.force_close();
                            match wait_for_provisional_tuple(
                                &mut path_watch,
                                &worker_cancel,
                                deadline,
                                handshake_timeout,
                                "server",
                            )
                            .await
                            {
                                Ok((next_epoch, next_tuple)) => {
                                    attempt_epoch = next_epoch;
                                    attempt_tuple = next_tuple;
                                    continue;
                                }
                                Err(err) => {
                                    drop(handshake_permit.take());
                                    ice_path.close().await;
                                    let _ = ready_tx.send(Err(err));
                                    return;
                                }
                            }
                        }
                        Err(CommitPathError::Failed(err)) => {
                            connection.close(0u32.into(), b"commit_failed");
                            endpoint.close(0u32.into(), b"commit_failed");
                            socket.force_close();
                            drop(handshake_permit.take());
                            ice_path.close().await;
                            let _ = ready_tx.send(Err(err));
                            return;
                        }
                    }
                }
            }
        };

        let (connection, endpoint, socket, committed_info) = established;

        let ready = ServerDriverReady {
            connection: connection.clone(),
            path_info: committed_info,
            close_tx: Some(close_tx),
            driver_shutdown: worker_shutdown.clone(),
            worker_done_rx,
            disarmed: false,
        };
        if ready_tx.send(Ok(ready)).is_err() {
            connection.close(0u32.into(), b"caller_dropped");
            endpoint.close(0u32.into(), b"caller_dropped");
            let _ = tokio::time::timeout(GRACEFUL_CLOSE_IDLE_TIMEOUT, endpoint.wait_idle()).await;
            socket.drain_and_close(DEFAULT_OUTBOUND_DRAIN_TIMEOUT).await;
            ice_path.close().await;
            return;
        }

        // Keep this dedicated server session endpoint alive until the session owner closes/drops
        // it or the committed ICE path is lost. Do NOT race `connection.closed()` here to call
        // `endpoint.close()`, which would overwrite the peer's exact QUIC/H3 close reason (such
        // as `H3_NO_ERROR`) with `LocallyClosed` before upper layers read it.
        let mut close_rx = close_rx;
        let (close_code, close_reason): (u64, &[u8]) = tokio::select! {
            biased;
            res = &mut close_rx => res.unwrap_or((0, b"shutdown")),
            _ = worker_shutdown.cancelled() => (0, b"shutdown"),
            _ = wait_for_committed_path_loss(&mut path_watch) => (0, b"ice_path_lost"),
        };

        let var_code = VarInt::from_u64(close_code).unwrap_or(VarInt::MAX);
        connection.close(var_code, close_reason);
        endpoint.close(var_code, close_reason);
        let _ = tokio::time::timeout(GRACEFUL_CLOSE_IDLE_TIMEOUT, endpoint.wait_idle()).await;
        socket.drain_and_close(DEFAULT_OUTBOUND_DRAIN_TIMEOUT).await;
        ice_path.close().await;
    });
}

async fn wait_for_committed_path_loss(watch_rx: &mut watch::Receiver<IcePathState>) {
    loop {
        if matches!(*watch_rx.borrow(), IcePathState::Lost(_)) {
            return;
        }
        if watch_rx.changed().await.is_err() {
            return;
        }
    }
}
