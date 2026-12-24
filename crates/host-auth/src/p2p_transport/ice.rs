//! Sans-IO Full ICE (`is 0.12.1`) peer and owned Tokio UDP driver with strict zero-relay policy.
//!
//! Architectural guarantees:
//! - **Zero relay**: rejects `turn:`/`turns:`/`stuns:` URLs, credentials, TCP candidates, and
//!   `CandidateKind::Relayed` fail-closed on both local gathering and remote signaling.
//! - **100% OS CSPRNG wire randomness (`ring::rand::SystemRandom`)**: generates local `ufrag`/`pwd`,
//!   controlling tie-breaker, STUN gathering transaction IDs, AND wire-level ICE connectivity-check
//!   transaction IDs from OS CSPRNG. Outgoing ICE Binding Requests from `is::IceAgent` are
//!   re-stamped with fresh CSPRNG `wire_tid`s and re-signed with HMAC-SHA1 + CRC32 fingerprint,
//!   while incoming ICE Binding Responses are tuple-correlated against `(wire_tid, local_addr,
//!   remote_addr)`, HMAC-authenticated, replay-rejected, and reverse-translated back to `is`'s
//!   internal `TransId` (`D2` / `G1`).
//! - **Runtime log redaction (`G5`)**: wraps every call into `is` in `tracing::subscriber::NoSubscriber`
//!   so third-party `TRACE`/`DEBUG` logs cannot emit ICE credentials regardless of host log sinks.
//! - **RFC 7983 demultiplexing & nominated-tuple enforcement**: classifies incoming datagrams
//!   strictly (`is_rfc7983_stun` vs positive `has_quic_fixed_bit`) and delivers QUIC datagrams ONLY
//!   when `(local_addr, from_addr)` matches the active pinned nominated tuple.
//! - **Provisional nomination -> QUIC commitment lifecycle (`B11` / `G1`)**: pre-commit ICE state
//!   regressions (`Checking` / `Disconnected`) invalidate provisional eligibility, retire any stale
//!   provisional bridge, and keep signaling open so delayed trickle candidates can recover; once
//!   QUIC TLS 1.3 succeeds, `commit_path()` invalidates unused candidates, retires unused sockets,
//!   closes signaling, and treats any subsequent nomination change or state regression as fatal.
//! - **Aggregate resource bounds & non-blocking scheduling (`B10` / `G2` / `P2`)**: reserves terminal
//!   queue capacity for `Overflow`/`GatheringComplete`, counts `host` + `srflx` against
//!   `max_local_candidates`, stages early remote candidates until credentials are installed,
//!   authenticates STUN before charging `max_dynamic_candidates` / `max_candidate_pairs`, runs STUN
//!   DNS concurrently under one aggregate `stun_gather_timeout`, sends UDP non-blockingly, and
//!   services overdue ICE timers before draining sustained UDP media traffic.

use super::{
    socket::{IceAbstractUdpSocket, INBOUND_QUEUE_CAPACITY, MAX_DATAGRAM_BYTES},
    stun::{
        build_binding_request, csprng_bytes, has_quic_fixed_bit, is_rfc7983_stun,
        parse_binding_success_response, validate_stun_urls, StunServerSpec, STUN_MAGIC_COOKIE,
    },
    IceCandidateKind, IceCandidateSignal, IceCredentials, IpFamily, P2pDiagnosticCode, P2pError,
    P2pIceConfig, P2pRole, SelectedPathInfo,
};
use bytes::Bytes;
use is::{
    stun::{StunMessage, StunPacket, TransId},
    Candidate, CandidateKind, IceAgent, IceAgentEvent, IceConnectionState, IceCreds, Protocol,
    Sha1HmacProvider,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::{
    net::UdpSocket,
    sync::{mpsc, oneshot, watch},
    task::{JoinHandle, JoinSet},
};
use tokio_util::sync::CancellationToken;

const MAX_CANDIDATE_SDP_BYTES: usize = 1024;
const LOCAL_CANDIDATE_QUEUE_CAPACITY: usize = 128;
const INCOMING_UDP_QUEUE_CAPACITY: usize = 512;
const MAX_STUN_RESOLVED_ADDRS_PER_SERVER: usize = 4;
const MAX_ACTIVE_STUN_TRANSACTIONS: usize = 64;
const MAX_EARLY_STUN_REQUESTS: usize = 32;
const MAX_TRACKED_PAIR_ATTEMPTS: usize = 256;
const MAX_ICE_PENDING_CHECKS: usize = 512;
const MAX_TRANSMITS_PER_TICK: usize = 128;
const OUTBOUND_STUN_QUEUE_CAPACITY: usize = 256;
const MAX_UDP_PACKETS_PER_TURN: usize = 16;
const STUN_RETRY_BACKOFF_MS: [u64; 3] = [250, 500, 1000];
const ICE_ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// Suppress third-party `is` tracing without registering a new subscriber or taking the global
/// `tracing-core` callsite write lock (`P3`).
#[inline]
fn silence_ice_tracing<R>(f: impl FnOnce() -> R) -> R {
    let dispatch = tracing::Dispatch::none();
    tracing::dispatcher::with_default(&dispatch, f)
}

/// RFC 8445 §5.7.2 candidate-pair priority matching `is::pair::CandidatePair::calculate_prio`.
#[inline]
fn rfc8445_pair_prio(controlling: bool, local_prio: u32, remote_prio: u32) -> u64 {
    let (g, d) = if controlling {
        (local_prio as u64, remote_prio as u64)
    } else {
        (remote_prio as u64, local_prio as u64)
    };
    (g.min(d) << 32) + 2 * g.max(d) + u64::from(g > d)
}

#[derive(Debug)]
struct RingSha1HmacProvider;

impl Sha1HmacProvider for RingSha1HmacProvider {
    fn sha1_hmac(&self, key: &[u8], payloads: &[&[u8]]) -> [u8; 20] {
        let hmac_key = ring::hmac::Key::new(ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key);
        let mut ctx = ring::hmac::Context::with_key(&hmac_key);
        for slice in payloads {
            ctx.update(slice);
        }
        let tag = ctx.sign();
        let mut out = [0u8; 20];
        out.copy_from_slice(tag.as_ref());
        out
    }
}

static RING_SHA1_HMAC: RingSha1HmacProvider = RingSha1HmacProvider;

/// Construct an `is::stun::TransId` from 12 OS-CSPRNG bytes using a zero-allocation 20-byte
/// STUN Binding Indication header (`0x0011`, length 0, magic cookie, `bytes`).
pub(crate) fn trans_id_from_bytes(bytes: [u8; 12]) -> TransId {
    let mut hdr = [0u8; 20];
    hdr[0..2].copy_from_slice(&0x0011u16.to_be_bytes());
    hdr[4..8].copy_from_slice(&STUN_MAGIC_COOKIE);
    hdr[8..20].copy_from_slice(&bytes);
    silence_ice_tracing(|| StunMessage::parse(&hdr))
        .expect("static Binding Indication header is always valid")
        .trans_id()
}

/// Re-stamp an outgoing `is::IceAgent` STUN Binding Request with a fresh OS-CSPRNG `wire_tid`
/// and recompute its RFC 5389 `MESSAGE-INTEGRITY` + `FINGERPRINT` (`D2`).
/// Returns `(rewritten_bytes, internal_trans_id)` on success.
pub(crate) fn rewrite_outgoing_binding_request(
    raw_stun: &[u8],
    remote_password: &[u8],
    wire_tid: [u8; 12],
) -> Option<(Vec<u8>, TransId)> {
    silence_ice_tracing(|| {
        let msg = StunMessage::parse(raw_stun).ok()?;
        if !msg.is_binding_request() {
            return None;
        }
        let username = msg.username()?;
        let prio = msg.prio()?;
        let (controlling, tie_breaker) = if let Some(tb) = msg.ice_controlling() {
            (true, tb)
        } else if let Some(tb) = msg.ice_controlled() {
            (false, tb)
        } else {
            return None;
        };
        let internal_tid = msg.trans_id();
        let wire_trans_id = trans_id_from_bytes(wire_tid);
        let rewritten = StunMessage::binding_request(
            username,
            wire_trans_id,
            controlling,
            tie_breaker,
            prio,
            msg.use_candidate(),
        );
        let mut buf = vec![0u8; 512];
        let n = rewritten
            .to_bytes(Some(remote_password), &mut buf, |k, p| {
                RING_SHA1_HMAC.sha1_hmac(k, p)
            })
            .ok()?;
        buf.truncate(n);
        Some((buf, internal_tid))
    })
}

/// Translate an authenticated incoming STUN Binding Success/487 Response from its wire CSPRNG
/// transaction ID back to `is::IceAgent`'s internal `TransId`, re-encoding `XOR-MAPPED-ADDRESS`
/// (critical for IPv6 addresses XOR'd with the 96-bit transaction ID) and recomputing HMAC + CRC32.
pub(crate) fn translate_incoming_binding_response(
    wire_msg: &StunMessage<'_>,
    internal_tid: TransId,
    remote_password: &[u8],
) -> Option<Vec<u8>> {
    silence_ice_tracing(|| {
        let rebuilt = if wire_msg.is_successful_binding_response() {
            let mapped = wire_msg.mapped_address()?;
            StunMessage::binding_reply(internal_tid, mapped)
        } else if wire_msg.is_failed_binding_response() {
            let (code, _) = wire_msg.error_code()?;
            if code != 487 {
                return None;
            }
            StunMessage::binding_role_conflict_reply(internal_tid)
        } else {
            return None;
        };
        let mut buf = vec![0u8; 512];
        let n = rebuilt
            .to_bytes(Some(remote_password), &mut buf, |k, p| {
                RING_SHA1_HMAC.sha1_hmac(k, p)
            })
            .ok()?;
        buf.truncate(n);
        Some(buf)
    })
}

fn random_ice_token<const N: usize>() -> Result<String, P2pError> {
    let raw = csprng_bytes::<N>()?;
    let mut s = String::with_capacity(N);
    for b in raw {
        s.push(ICE_ALPHABET[(b as usize) % ICE_ALPHABET.len()] as char);
    }
    Ok(s)
}

pub(crate) fn generate_csprng_ice_credentials() -> Result<IceCredentials, P2pError> {
    Ok(IceCredentials {
        ufrag: random_ice_token::<8>()?,
        pwd: random_ice_token::<24>()?,
    })
}

pub(crate) fn generate_csprng_tie_breaker() -> Result<u64, P2pError> {
    Ok(u64::from_be_bytes(csprng_bytes::<8>()?))
}

/// Exact local+remote UDP tuple for an ICE candidate pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PathTuple {
    pub(crate) local_addr: SocketAddr,
    pub(crate) remote_addr: SocketAddr,
}

/// Observable lifecycle state of a negotiated ICE path.
///
/// `Provisional` carries a monotonic `epoch` so an `A -> Negotiating -> A` regression/recovery
/// sequence never collapses silently into an identical watch value (`G1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IcePathState {
    Negotiating,
    Provisional { epoch: u64, info: SelectedPathInfo },
    Committed(SelectedPathInfo),
    Lost(String),
}

/// Events emitted on the bounded local candidate stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalCandidateEvent {
    Candidate(IceCandidateSignal),
    GatheringComplete,
    Overflow,
}

fn map_direct_candidate_kind(kind: CandidateKind) -> Result<IceCandidateKind, P2pError> {
    match kind {
        CandidateKind::Host => Ok(IceCandidateKind::Host),
        CandidateKind::ServerReflexive => Ok(IceCandidateKind::Srflx),
        CandidateKind::PeerReflexive => Ok(IceCandidateKind::Prflx),
        CandidateKind::Relayed => Err(P2pError::new(
            P2pDiagnosticCode::NoDirectPath,
            "relay ICE candidate rejected by zero-relay policy",
        )),
    }
}

fn parse_and_validate_remote_candidate(
    candidate_sdp: &str,
    allow_ipv4: bool,
    allow_ipv6: bool,
) -> Result<(Candidate, IceCandidateKind, IpFamily), P2pError> {
    let trimmed = candidate_sdp.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_CANDIDATE_SDP_BYTES {
        return Err(P2pError::new(
            P2pDiagnosticCode::SignalingUnavailable,
            "invalid remote ICE candidate length",
        ));
    }
    let normalized = if trimmed.starts_with("candidate:") {
        trimmed.to_string()
    } else {
        format!("candidate:{trimmed}")
    };
    let parsed =
        silence_ice_tracing(|| Candidate::from_sdp_string(&normalized)).map_err(|err| {
            P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                format!("invalid remote ICE candidate: {err}"),
            )
        })?;
    if parsed.proto() != Protocol::Udp {
        return Err(P2pError::new(
            P2pDiagnosticCode::NoDirectPath,
            format!("non-UDP ICE candidate rejected: {}", parsed.proto()),
        ));
    }
    let kind = map_direct_candidate_kind(parsed.kind())?;
    if candidate_component_id(&parsed) != Some(1) {
        return Err(P2pError::new(
            P2pDiagnosticCode::NoDirectPath,
            "non-component-1 ICE candidate rejected",
        ));
    }
    if !is_valid_peer_addr(parsed.addr()) {
        return Err(P2pError::new(
            P2pDiagnosticCode::NoDirectPath,
            format!("unusable remote ICE candidate address: {}", parsed.addr()),
        ));
    }
    let family = IpFamily::from_addr(parsed.addr());
    if (family == IpFamily::Ipv4 && !allow_ipv4) || (family == IpFamily::Ipv6 && !allow_ipv6) {
        return Err(P2pError::new(
            P2pDiagnosticCode::NoDirectPath,
            format!("remote ICE candidate IP family {family:?} is disabled"),
        ));
    }
    Ok((parsed, kind, family))
}

fn candidate_component_id(candidate: &Candidate) -> Option<u16> {
    candidate
        .to_sdp_string()
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn is_valid_peer_addr(addr: SocketAddr) -> bool {
    addr.port() != 0 && !addr.ip().to_canonical().is_unspecified()
}

fn is_usable_local_ip(ip: IpAddr, config: &P2pIceConfig) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            if !config.allow_ipv4 {
                return false;
            }
            if v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast() || v4.is_link_local() {
                return false;
            }
            if v4.is_loopback() {
                return config.include_loopback;
            }
            true
        }
        IpAddr::V6(v6) => {
            if !config.allow_ipv6 {
                return false;
            }
            if v6.is_unspecified() || v6.is_multicast() || v6.is_unicast_link_local() {
                return false;
            }
            if v6.is_loopback() {
                return config.include_loopback;
            }
            true
        }
    }
}

fn discover_local_bind_ips(config: &P2pIceConfig) -> Result<Vec<IpAddr>, P2pError> {
    let ifaces = if_addrs::get_if_addrs().map_err(|err| {
        P2pError::new(
            P2pDiagnosticCode::NoDirectPath,
            format!("failed to enumerate local network interfaces: {err}"),
        )
    })?;
    let mut seen = HashSet::new();
    let mut ips = Vec::new();
    for iface in ifaces {
        let ip = iface.ip();
        if is_usable_local_ip(ip, config) && seen.insert(ip) {
            ips.push(ip);
            if ips.len() >= config.max_local_candidates.max(1) {
                break;
            }
        }
    }
    if ips.is_empty() && config.include_loopback {
        if config.allow_ipv4 {
            ips.push(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        }
        if config.allow_ipv6 && ips.len() < config.max_local_candidates.max(1) {
            ips.push(IpAddr::V6(std::net::Ipv6Addr::LOCALHOST));
        }
    }
    if ips.is_empty() {
        return Err(P2pError::new(
            P2pDiagnosticCode::NoDirectPath,
            "no eligible local UDP interfaces available for ICE",
        ));
    }
    Ok(ips)
}

struct ActiveQuicBridge {
    gen: u64,
    tuple: PathTuple,
    inbound_tx: mpsc::Sender<Bytes>,
    inbound_drops: Arc<AtomicUsize>,
    revoke: CancellationToken,
}

impl Drop for ActiveQuicBridge {
    fn drop(&mut self) {
        self.revoke.cancel();
    }
}

/// Matches `is-0.12.1`'s `RECENT_BINDING_REQUEST = 15s` keepalive window (`pair.rs:12`).
const RECENT_BINDING_REQUEST_WINDOW: Duration = Duration::from_secs(15);

#[derive(Debug, Clone)]
struct AdmittedPair {
    prio: u64,
    seq: u64,
    local_prio: u32,
    remote_prio: u32,
    total_attempts: usize,
    binding_attempts: VecDeque<([u8; 12], bool)>,
    last_attempt_at: Option<Instant>,
    last_remote_req_at: Option<Instant>,
}

impl AdmittedPair {
    fn record_attempt(&mut self, wire_tid: [u8; 12], now: Instant) {
        self.total_attempts = self.total_attempts.saturating_add(1);
        if self.binding_attempts.len() >= MAX_TRACKED_PAIR_ATTEMPTS {
            self.binding_attempts.pop_front();
        }
        self.binding_attempts.push_back((wire_tid, false));
        self.last_attempt_at = Some(now);
    }

    fn record_response(&mut self, wire_tid: [u8; 12]) {
        if let Some((_, answered)) = self
            .binding_attempts
            .iter_mut()
            .rev()
            .find(|(tid, _)| *tid == wire_tid)
        {
            *answered = true;
        }
    }

    fn trailing_unanswered(&self) -> usize {
        self.binding_attempts
            .iter()
            .rev()
            .take_while(|(_, answered)| !*answered)
            .count()
    }

    fn is_still_possible(&self, now: Instant, cfg: &P2pIceConfig) -> bool {
        if let Some(t) = self.last_remote_req_at {
            if now.saturating_duration_since(t) < RECENT_BINDING_REQUEST_WINDOW {
                return true;
            }
        }
        let max_retrans = cfg.stun_max_retransmits.max(1);
        if self.total_attempts < max_retrans || self.trailing_unanswered() < max_retrans {
            return true;
        }
        let Some(last) = self.last_attempt_at else {
            return true;
        };
        let initial_rto = cfg.stun_initial_rto.max(Duration::from_millis(10));
        let max_rto = cfg.stun_max_rto.max(initial_rto);
        let retrans = (max_retrans - 1).min(max_retrans);
        let rto_ms = initial_rto
            .as_millis()
            .checked_shl(retrans as u32)
            .unwrap_or(u128::MAX)
            .min(max_rto.as_millis());
        let cutoff = last + Duration::from_millis(rto_ms.min(u64::MAX as u128) as u64);
        now < cutoff
    }
}

struct StunTransaction {
    generation: u64,
    txn_id: [u8; 12],
    local_addr: SocketAddr,
    server_addr: SocketAddr,
    attempts_sent: usize,
    next_send_at: Instant,
    deadline: Instant,
}

struct IcePendingCheck {
    internal_tid: TransId,
    local_addr: SocketAddr,
    remote_addr: SocketAddr,
    sent_at: Instant,
}

#[derive(Debug)]
pub(crate) enum AttachBridgeError {
    NominationChanged { epoch: u64, info: SelectedPathInfo },
    Negotiating,
    Failed(P2pError),
}

type AttachBridgeResult = Result<
    (
        Arc<UdpSocket>,
        mpsc::Receiver<Bytes>,
        Arc<AtomicUsize>,
        u64,
        CancellationToken,
    ),
    AttachBridgeError,
>;

enum DriverCommand {
    Gather,
    AddRemoteCandidate {
        candidate: Candidate,
    },
    StartConnect {
        remote: IceCredentials,
    },
    AttachBridge {
        tuple: PathTuple,
        reply: oneshot::Sender<AttachBridgeResult>,
    },
    CommitPath {
        tuple: PathTuple,
        bridge_gen: u64,
        reply: oneshot::Sender<Result<SelectedPathInfo, CommitPathError>>,
    },
    #[cfg(test)]
    ActiveSocketCount {
        reply: oneshot::Sender<usize>,
    },
    #[cfg(test)]
    DynamicRemoteCount {
        reply: oneshot::Sender<usize>,
    },
    #[cfg(test)]
    InvalidateLocalCandidateForTest {
        local_addr: SocketAddr,
        reply: oneshot::Sender<()>,
    },
    #[cfg(test)]
    InvalidateRemoteCandidateForTest {
        remote_addr: SocketAddr,
        reply: oneshot::Sender<()>,
    },
}

#[derive(Debug)]
pub(crate) enum CommitPathError {
    NominationChanged { epoch: u64, info: SelectedPathInfo },
    BridgeRetired { epoch: u64, info: SelectedPathInfo },
    Negotiating,
    Failed(P2pError),
}

struct SocketReadersGuard {
    handles: HashMap<SocketAddr, JoinHandle<()>>,
}

impl SocketReadersGuard {
    fn new() -> Self {
        Self {
            handles: HashMap::new(),
        }
    }

    fn insert(&mut self, addr: SocketAddr, handle: JoinHandle<()>) {
        if let Some(prev) = self.handles.insert(addr, handle) {
            prev.abort();
        }
    }

    fn abort_except(&mut self, keep: SocketAddr) {
        let to_remove: Vec<SocketAddr> = self
            .handles
            .keys()
            .copied()
            .filter(|addr| *addr != keep)
            .collect();
        for addr in to_remove {
            if let Some(handle) = self.handles.remove(&addr) {
                handle.abort();
            }
        }
    }
}

impl Drop for SocketReadersGuard {
    fn drop(&mut self) {
        for (_, handle) in self.handles.drain() {
            handle.abort();
        }
    }
}

struct TaskAbortGuard(Option<JoinHandle<()>>);

impl TaskAbortGuard {
    fn new(handle: JoinHandle<()>) -> Self {
        Self(Some(handle))
    }

    fn abort(&mut self) {
        if let Some(h) = self.0.take() {
            h.abort();
        }
    }
}

impl Drop for TaskAbortGuard {
    fn drop(&mut self) {
        self.abort();
    }
}

/// Single continuous RAII owner for the ICE driver task and all its sockets.
/// Safe to drop from any thread or without an ambient Tokio runtime.
struct IceDriverOwner {
    shutdown: CancellationToken,
    cmd_tx: mpsc::UnboundedSender<DriverCommand>,
    path_state_rx: watch::Receiver<IcePathState>,
    signaling_open: Arc<AtomicBool>,
    driver_handle: Mutex<Option<JoinHandle<()>>>,
    done_rx: watch::Receiver<bool>,
}

impl IceDriverOwner {
    async fn close(&self) {
        self.signaling_open.store(false, Ordering::SeqCst);
        self.shutdown.cancel();
        let mut done = self.done_rx.clone();
        if !*done.borrow() {
            let _ = tokio::time::timeout(Duration::from_millis(300), async {
                while !*done.borrow() {
                    if done.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await;
        }
        let handle = self
            .driver_handle
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            if !handle.is_finished() {
                handle.abort();
            }
            let _ = handle.await;
        }
    }

    fn force_abort(&self) {
        self.signaling_open.store(false, Ordering::SeqCst);
        self.shutdown.cancel();
        if let Ok(mut guard) = self.driver_handle.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
    }
}

impl Drop for IceDriverOwner {
    fn drop(&mut self) {
        self.force_abort();
    }
}

/// Cloneable handle for injecting remote Trickle ICE candidates concurrently while checks run.
/// Automatically closes when ICE path commitment or teardown completes.
#[derive(Clone)]
pub struct IceSignalingHandle {
    cmd_tx: mpsc::UnboundedSender<DriverCommand>,
    signaling_open: Arc<AtomicBool>,
    allow_ipv4: bool,
    allow_ipv6: bool,
    remote_count: Arc<AtomicUsize>,
    max_remote_candidates: usize,
}

impl IceSignalingHandle {
    /// Validate and enqueue a remote Trickle ICE candidate.
    /// Rejects malformed strings, TCP/relay candidates, disabled IP families, closed signaling,
    /// and aggregate candidate budget overflow fail-closed.
    pub fn add_remote_candidate(&self, candidate_sdp: &str) -> Result<(), P2pError> {
        if !self.signaling_open.load(Ordering::SeqCst) {
            return Err(P2pError::closed(
                P2pDiagnosticCode::SignalingUnavailable,
                "ICE signaling handle is closed",
            ));
        }
        let (candidate, _, _) =
            parse_and_validate_remote_candidate(candidate_sdp, self.allow_ipv4, self.allow_ipv6)?;

        let prev = self.remote_count.fetch_add(1, Ordering::SeqCst);
        if prev >= self.max_remote_candidates {
            self.remote_count.fetch_sub(1, Ordering::SeqCst);
            return Err(P2pError::new(
                P2pDiagnosticCode::NoDirectPath,
                format!(
                    "remote ICE candidate budget exceeded (max {})",
                    self.max_remote_candidates
                ),
            ));
        }

        if self
            .cmd_tx
            .send(DriverCommand::AddRemoteCandidate { candidate })
            .is_err()
        {
            self.remote_count.fetch_sub(1, Ordering::SeqCst);
            return Err(P2pError::closed(
                P2pDiagnosticCode::SignalingUnavailable,
                "ICE driver terminated before accepting remote candidate",
            ));
        }
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.signaling_open.load(Ordering::SeqCst)
    }
}

/// Active ICE gathering and connectivity-check peer.
pub struct IcePeer {
    local_creds: IceCredentials,
    config: P2pIceConfig,
    owner: Arc<IceDriverOwner>,
    signaling: IceSignalingHandle,
    local_candidates: mpsc::Receiver<LocalCandidateEvent>,
    local_cand_overflowed: Arc<AtomicBool>,
    gather_started: AtomicBool,
}

/// Nominated direct ICE path ready to back a pinned QUIC connection.
///
/// All internal components are private so callers cannot substitute unvalidated sockets or
/// bypass nominated-tuple enforcement. Dropping `EstablishedIcePath` deterministically tears down
/// the owned ICE driver and all candidate sockets without requiring an ambient Tokio runtime.
pub struct EstablishedIcePath {
    owner: Arc<IceDriverOwner>,
    signaling: IceSignalingHandle,
    epoch: u64,
    info: SelectedPathInfo,
}

impl EstablishedIcePath {
    pub fn info(&self) -> &SelectedPathInfo {
        &self.info
    }

    /// Borrow a cloneable remote Trickle ICE signaling handle while path commitment is provisional.
    pub fn signaling_handle(&self) -> IceSignalingHandle {
        self.signaling.clone()
    }

    pub(crate) fn path_state_receiver(&self) -> watch::Receiver<IcePathState> {
        self.owner.path_state_rx.clone()
    }

    pub(crate) fn current_epoch(&self) -> u64 {
        self.epoch
    }

    pub(crate) fn current_tuple(&self) -> PathTuple {
        PathTuple {
            local_addr: self.info.local_addr,
            remote_addr: self.info.remote_addr,
        }
    }

    pub(crate) async fn attach_quic_bridge(
        &self,
        tuple: PathTuple,
    ) -> Result<(Arc<IceAbstractUdpSocket>, u64), AttachBridgeError> {
        let (tx, rx) = oneshot::channel();
        self.owner
            .cmd_tx
            .send(DriverCommand::AttachBridge { tuple, reply: tx })
            .map_err(|_| {
                AttachBridgeError::Failed(P2pError::closed(
                    P2pDiagnosticCode::NoDirectPath,
                    "ICE driver closed before QUIC bridge attachment",
                ))
            })?;
        let (udp_socket, inbound_rx, inbound_drops, bridge_gen, bridge_revoke) =
            rx.await.map_err(|_| {
                AttachBridgeError::Failed(P2pError::closed(
                    P2pDiagnosticCode::NoDirectPath,
                    "ICE driver dropped before replying to QUIC bridge attachment",
                ))
            })??;
        Ok((
            IceAbstractUdpSocket::start_udp(
                udp_socket,
                tuple.local_addr,
                tuple.remote_addr,
                inbound_rx,
                inbound_drops,
                bridge_revoke,
            ),
            bridge_gen,
        ))
    }

    pub(crate) async fn commit_path(
        &mut self,
        tuple: PathTuple,
        bridge_gen: u64,
    ) -> Result<SelectedPathInfo, CommitPathError> {
        let (tx, rx) = oneshot::channel();
        if self
            .owner
            .cmd_tx
            .send(DriverCommand::CommitPath {
                tuple,
                bridge_gen,
                reply: tx,
            })
            .is_err()
        {
            return Err(CommitPathError::Failed(P2pError::closed(
                P2pDiagnosticCode::NoDirectPath,
                "ICE driver closed before path commitment",
            )));
        }
        let info = rx.await.map_err(|_| {
            CommitPathError::Failed(P2pError::closed(
                P2pDiagnosticCode::NoDirectPath,
                "ICE driver dropped before committing path",
            ))
        })??;
        self.info = info.clone();
        Ok(info)
    }

    #[cfg(test)]
    pub(crate) async fn active_socket_count(&self) -> usize {
        let (tx, rx) = oneshot::channel();
        if self
            .owner
            .cmd_tx
            .send(DriverCommand::ActiveSocketCount { reply: tx })
            .is_err()
        {
            return 0;
        }
        rx.await.unwrap_or(0)
    }

    #[cfg(test)]
    pub(crate) async fn dynamic_remote_count(&self) -> usize {
        let (tx, rx) = oneshot::channel();
        if self
            .owner
            .cmd_tx
            .send(DriverCommand::DynamicRemoteCount { reply: tx })
            .is_err()
        {
            return 0;
        }
        rx.await.unwrap_or(0)
    }

    #[cfg(test)]
    pub(crate) async fn invalidate_local_candidate_for_test(&self, local_addr: SocketAddr) {
        let (tx, rx) = oneshot::channel();
        if self
            .owner
            .cmd_tx
            .send(DriverCommand::InvalidateLocalCandidateForTest {
                local_addr,
                reply: tx,
            })
            .is_ok()
        {
            let _ = rx.await;
        }
    }

    #[cfg(test)]
    pub(crate) async fn invalidate_remote_candidate_for_test(&self, remote_addr: SocketAddr) {
        let (tx, rx) = oneshot::channel();
        if self
            .owner
            .cmd_tx
            .send(DriverCommand::InvalidateRemoteCandidateForTest {
                remote_addr,
                reply: tx,
            })
            .is_ok()
        {
            let _ = rx.await;
        }
    }

    #[cfg(test)]
    pub(crate) async fn wait_driver_finished(&self) -> bool {
        let mut done = self.owner.done_rx.clone();
        if *done.borrow() {
            return true;
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            while !*done.borrow() {
                if done.changed().await.is_err() {
                    break;
                }
            }
        })
        .await
        .is_ok()
    }

    pub async fn close(&self) {
        self.owner.close().await;
    }

    pub(crate) fn force_abort(&self) {
        self.owner.force_abort();
    }
}

impl IcePeer {
    pub async fn new(role: P2pRole, config: P2pIceConfig) -> Result<Self, P2pError> {
        let stun_specs = validate_stun_urls(&config.stun_urls)?;
        if !config.allow_ipv4 && !config.allow_ipv6 {
            return Err(P2pError::new(
                P2pDiagnosticCode::NoDirectPath,
                "at least one of IPv4 or IPv6 UDP must be enabled",
            ));
        }
        let bind_ips = discover_local_bind_ips(&config)?;
        Self::new_with_bind_ips(
            role,
            config,
            stun_specs,
            bind_ips,
            LOCAL_CANDIDATE_QUEUE_CAPACITY,
        )
        .await
    }

    #[cfg(test)]
    pub(crate) async fn new_for_test_bind_ips(
        role: P2pRole,
        config: P2pIceConfig,
        bind_ips: Vec<IpAddr>,
    ) -> Result<Self, P2pError> {
        Self::new_for_test_bind_ips_with_queue_cap(
            role,
            config,
            bind_ips,
            LOCAL_CANDIDATE_QUEUE_CAPACITY,
        )
        .await
    }

    #[cfg(test)]
    pub(crate) async fn new_for_test_bind_ips_with_queue_cap(
        role: P2pRole,
        config: P2pIceConfig,
        bind_ips: Vec<IpAddr>,
        local_queue_cap: usize,
    ) -> Result<Self, P2pError> {
        let stun_specs = validate_stun_urls(&config.stun_urls)?;
        if !config.allow_ipv4 && !config.allow_ipv6 {
            return Err(P2pError::new(
                P2pDiagnosticCode::NoDirectPath,
                "at least one of IPv4 or IPv6 UDP must be enabled",
            ));
        }
        Self::new_with_bind_ips(role, config, stun_specs, bind_ips, local_queue_cap.max(2)).await
    }

    async fn new_with_bind_ips(
        role: P2pRole,
        config: P2pIceConfig,
        stun_specs: Vec<StunServerSpec>,
        bind_ips: Vec<IpAddr>,
        local_queue_cap: usize,
    ) -> Result<Self, P2pError> {
        let local_creds = generate_csprng_ice_credentials()?;
        let tie_breaker = generate_csprng_tie_breaker()?;

        let mut sockets: HashMap<SocketAddr, Arc<UdpSocket>> = HashMap::new();
        let mut ordered_local_addrs = Vec::new();
        for ip in bind_ips
            .into_iter()
            .take(config.max_local_candidates.max(1))
        {
            match UdpSocket::bind(SocketAddr::new(ip, 0)).await {
                Ok(sock) => {
                    let local_addr = sock.local_addr().map_err(|err| {
                        P2pError::new(
                            P2pDiagnosticCode::NoDirectPath,
                            format!("failed to read bound UDP socket address: {err}"),
                        )
                    })?;
                    sockets.insert(local_addr, Arc::new(sock));
                    ordered_local_addrs.push(local_addr);
                }
                Err(_) => continue,
            }
        }
        if sockets.is_empty() {
            return Err(P2pError::new(
                P2pDiagnosticCode::NoDirectPath,
                "failed to bind any local UDP socket for ICE",
            ));
        }

        let is_creds = IceCreds {
            ufrag: local_creds.ufrag.clone(),
            pass: local_creds.pwd.clone(),
        };
        let initial_rto = config.stun_initial_rto.max(Duration::from_millis(10));
        let max_rto = config.stun_max_rto.max(initial_rto);
        let max_retransmits = config.stun_max_retransmits.max(1);
        let agent = silence_ice_tracing(|| {
            let mut agent = IceAgent::with_hmac(is_creds, &RING_SHA1_HMAC);
            agent.set_controlling(role == P2pRole::Client);
            agent.set_control_tie_breaker(tie_breaker);
            agent.set_max_candidate_pairs(config.max_candidate_pairs.max(1));
            agent.set_initial_stun_rto(initial_rto);
            agent.set_max_stun_rto(max_rto);
            agent.set_max_stun_retransmits(max_retransmits);
            agent
        });

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        // Enforce capacity >= 2 so 1 slot is always reserved for terminal events (`B10`).
        let (local_cand_tx, local_cand_rx) = mpsc::channel(local_queue_cap.max(2));
        let local_cand_overflowed = Arc::new(AtomicBool::new(false));
        let (path_state_tx, path_state_rx) = watch::channel(IcePathState::Negotiating);
        let (done_tx, done_rx) = watch::channel(false);
        let shutdown = CancellationToken::new();
        let signaling_open = Arc::new(AtomicBool::new(true));

        let driver_shutdown = shutdown.clone();
        let driver_sig_open = signaling_open.clone();
        let driver_config = config.clone();
        let driver_local_creds = local_creds.clone();
        let driver_overflow = local_cand_overflowed.clone();
        let driver_handle = tokio::spawn(run_ice_driver(
            agent,
            driver_local_creds,
            driver_config,
            stun_specs,
            sockets,
            ordered_local_addrs,
            cmd_rx,
            local_cand_tx,
            driver_overflow,
            path_state_tx,
            driver_sig_open,
            driver_shutdown,
            done_tx,
        ));

        let owner = Arc::new(IceDriverOwner {
            shutdown,
            cmd_tx: cmd_tx.clone(),
            path_state_rx,
            signaling_open: signaling_open.clone(),
            driver_handle: Mutex::new(Some(driver_handle)),
            done_rx,
        });

        let signaling = IceSignalingHandle {
            cmd_tx,
            signaling_open,
            allow_ipv4: config.allow_ipv4,
            allow_ipv6: config.allow_ipv6,
            remote_count: Arc::new(AtomicUsize::new(0)),
            max_remote_candidates: config.max_remote_candidates.max(1),
        };

        Ok(Self {
            local_creds,
            config,
            owner,
            signaling,
            local_candidates: local_cand_rx,
            local_cand_overflowed,
            gather_started: AtomicBool::new(false),
        })
    }

    pub async fn local_credentials(&self) -> IceCredentials {
        self.local_creds.clone()
    }

    /// Obtain a cloneable remote Trickle ICE handle usable concurrently while `connect()` runs.
    pub fn signaling_handle(&self) -> IceSignalingHandle {
        self.signaling.clone()
    }

    pub fn gather_candidates(&self) -> Result<(), P2pError> {
        if self.gather_started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        self.owner.cmd_tx.send(DriverCommand::Gather).map_err(|_| {
            P2pError::closed(
                P2pDiagnosticCode::NoDirectPath,
                "ICE driver closed before gathering started",
            )
        })
    }

    /// Take the bounded Trickle ICE local candidate receiver.
    /// Emits `Candidate(signal)`, `GatheringComplete`, or `Overflow` (never silent drops).
    pub fn take_local_candidate_receiver(&mut self) -> mpsc::Receiver<LocalCandidateEvent> {
        let (_, empty_rx) = mpsc::channel(2);
        std::mem::replace(&mut self.local_candidates, empty_rx)
    }

    /// Receive the next gathered local candidate; returns `Err` explicitly if the bounded
    /// local-candidate queue overflowed instead of silently losing candidates.
    pub async fn next_local_candidate(&mut self) -> Result<Option<IceCandidateSignal>, P2pError> {
        match self.local_candidates.recv().await {
            Some(LocalCandidateEvent::Candidate(signal)) => Ok(Some(signal)),
            Some(LocalCandidateEvent::GatheringComplete) => Ok(None),
            Some(LocalCandidateEvent::Overflow) => Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "local ICE candidate queue overflowed",
            )),
            None => {
                if self.local_cand_overflowed.load(Ordering::SeqCst) {
                    Err(P2pError::new(
                        P2pDiagnosticCode::SignalingUnavailable,
                        "local ICE candidate queue overflowed",
                    ))
                } else {
                    Ok(None)
                }
            }
        }
    }

    /// Validate and inject a remote Trickle ICE candidate.
    pub fn add_remote_candidate(&self, candidate_sdp: &str) -> Result<(), P2pError> {
        self.signaling.add_remote_candidate(candidate_sdp)
    }

    /// Run ICE connectivity checks and wait for a provisionally nominated direct path.
    ///
    /// Note: callers that wish to trickle remote candidates concurrently while `connect()` is in
    /// progress should clone `self.signaling_handle()` before calling `connect()`. Dropping the
    /// returned future deterministically tears down the owned ICE driver and sockets.
    pub async fn connect(
        self,
        remote: IceCredentials,
        cancel: CancellationToken,
    ) -> Result<EstablishedIcePath, P2pError> {
        if remote.ufrag.trim().is_empty() || remote.pwd.trim().is_empty() {
            self.owner.close().await;
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "remote ICE credentials must not be empty",
            ));
        }

        if self
            .owner
            .cmd_tx
            .send(DriverCommand::StartConnect { remote })
            .is_err()
        {
            self.owner.close().await;
            return Err(P2pError::closed(
                P2pDiagnosticCode::NoDirectPath,
                "ICE driver closed before connectivity checks started",
            ));
        }

        let mut watch_rx = self.owner.path_state_rx.clone();
        let timeout_duration = self.config.connect_timeout;

        let wait_fut = async {
            loop {
                match watch_rx.borrow().clone() {
                    IcePathState::Provisional { epoch, info } => {
                        return Ok((epoch, info));
                    }
                    IcePathState::Committed(info) => {
                        return Ok((0, info));
                    }
                    IcePathState::Lost(reason) => {
                        return Err(P2pError::new(P2pDiagnosticCode::NoDirectPath, reason));
                    }
                    IcePathState::Negotiating => {}
                }
                if watch_rx.changed().await.is_err() {
                    return Err(P2pError::closed(
                        P2pDiagnosticCode::NoDirectPath,
                        "ICE driver terminated before nominating a path",
                    ));
                }
            }
        };

        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(P2pError::cancelled(
                P2pDiagnosticCode::SignalingUnavailable,
                "ICE negotiation cancelled",
            )),
            res = tokio::time::timeout(timeout_duration, wait_fut) => match res {
                Ok(inner) => inner,
                Err(_) => Err(P2pError::timeout(
                    P2pDiagnosticCode::NoDirectPath,
                    format!(
                        "no direct ICE path established within {}ms",
                        timeout_duration.as_millis()
                    ),
                )),
            }
        };

        match result {
            Ok((epoch, info)) => Ok(EstablishedIcePath {
                owner: self.owner,
                signaling: self.signaling,
                epoch,
                info,
            }),
            Err(err) => {
                self.owner.close().await;
                Err(err)
            }
        }
    }

    pub async fn close(&self) {
        self.owner.close().await;
    }

    #[cfg(test)]
    pub(crate) async fn wait_driver_finished(&self) -> bool {
        let mut done = self.owner.done_rx.clone();
        if *done.borrow() {
            return true;
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            while !*done.borrow() {
                if done.changed().await.is_err() {
                    break;
                }
            }
        })
        .await
        .is_ok()
    }
}

struct DriverState {
    agent: IceAgent,
    local_creds: IceCredentials,
    remote_creds: Option<IceCredentials>,
    config: P2pIceConfig,
    stun_specs: Vec<StunServerSpec>,
    sockets: HashMap<SocketAddr, Arc<UdpSocket>>,
    ordered_local_addrs: Vec<SocketAddr>,
    known_local_addrs: HashSet<SocketAddr>,
    local_candidate_count: usize,
    socket_readers: SocketReadersGuard,
    local_cand_tx: mpsc::Sender<LocalCandidateEvent>,
    local_cand_overflowed: Arc<AtomicBool>,
    local_cand_terminal_sent: bool,
    path_state_tx: watch::Sender<IcePathState>,
    signaling_open: Arc<AtomicBool>,
    generation: u64,
    gathering_active: bool,
    gathering_finished: bool,
    gathering_deadline: Option<Instant>,
    dns_task: Option<TaskAbortGuard>,
    dns_pending: bool,
    stun_out_tx: mpsc::Sender<(Arc<UdpSocket>, Vec<u8>, SocketAddr)>,
    _stun_out_task: TaskAbortGuard,
    seen_stun_servers: HashSet<SocketAddr>,
    stun_txns: HashMap<[u8; 12], StunTransaction>,
    ice_pending_checks: HashMap<[u8; 12], IcePendingCheck>,
    local_reflexive_map: HashMap<SocketAddr, SocketAddr>,
    pending_remote_candidates: Vec<Candidate>,
    pending_early_stun_reqs: VecDeque<(SocketAddr, SocketAddr, Bytes)>,
    known_remote_addrs: HashSet<SocketAddr>,
    dynamic_remote_addrs: HashSet<SocketAddr>,
    dynamic_local_addrs: HashSet<SocketAddr>,
    last_controlling: bool,
    pair_seq: u64,
    admitted_pairs: HashMap<PathTuple, AdmittedPair>,
    remote_kind_map: HashMap<SocketAddr, IceCandidateKind>,
    ice_state: IceConnectionState,
    latest_nomination: Option<PathTuple>,
    provisional_epoch: u64,
    published_provisional: Option<(u64, PathTuple)>,
    bridge_gen_seq: u64,
    committed: Option<PathTuple>,
    active_bridge: Option<ActiveQuicBridge>,
    path_lost: bool,
    connect_started: bool,
}

impl DriverState {
    /// Emit a local candidate event while guaranteeing the final slot in `local_cand_tx` is
    /// reserved exclusively for a terminal event (`Overflow` or `GatheringComplete`) (`B10`).
    fn emit_local_event(&mut self, ev: LocalCandidateEvent) {
        if self.local_cand_terminal_sent {
            return;
        }
        match ev {
            LocalCandidateEvent::Candidate(signal) => {
                // Keep >= 1 slot free for a terminal event (`Overflow` / `GatheringComplete`).
                if self.local_cand_tx.capacity() <= 1 {
                    self.local_cand_overflowed.store(true, Ordering::SeqCst);
                    self.local_cand_terminal_sent = true;
                    let _ = self.local_cand_tx.try_send(LocalCandidateEvent::Overflow);
                    return;
                }
                if let Err(mpsc::error::TrySendError::Full(_)) = self
                    .local_cand_tx
                    .try_send(LocalCandidateEvent::Candidate(signal))
                {
                    self.local_cand_overflowed.store(true, Ordering::SeqCst);
                    self.local_cand_terminal_sent = true;
                }
            }
            LocalCandidateEvent::GatheringComplete => {
                self.local_cand_terminal_sent = true;
                let _ = self
                    .local_cand_tx
                    .try_send(LocalCandidateEvent::GatheringComplete);
            }
            LocalCandidateEvent::Overflow => {
                self.local_cand_overflowed.store(true, Ordering::SeqCst);
                self.local_cand_terminal_sent = true;
                let _ = self.local_cand_tx.try_send(LocalCandidateEvent::Overflow);
            }
        }
    }

    fn build_selected_info(&self, tuple: PathTuple) -> SelectedPathInfo {
        let remote_kind = self
            .remote_kind_map
            .get(&tuple.remote_addr)
            .copied()
            .unwrap_or_else(|| {
                silence_ice_tracing(|| {
                    self.agent
                        .remote_candidates()
                        .find(|c| c.addr() == tuple.remote_addr)
                        .and_then(|c| map_direct_candidate_kind(c.kind()).ok())
                        .unwrap_or(IceCandidateKind::Prflx)
                })
            });
        SelectedPathInfo {
            local_addr: tuple.local_addr,
            remote_addr: tuple.remote_addr,
            // `NominatedSend.source` is always `local.base()`, the bound local host socket.
            local_kind: IceCandidateKind::Host,
            remote_kind,
            local_reflexive_addr: self.local_reflexive_map.get(&tuple.local_addr).copied(),
            ip_family: IpFamily::from_addr(tuple.local_addr),
        }
    }

    fn retire_active_bridge(&mut self) {
        if let Some(bridge) = self.active_bridge.take() {
            bridge.revoke.cancel();
        }
    }

    fn upsert_admitted_pair(&mut self, tuple: PathTuple, local_prio: u32, remote_prio: u32) {
        let controlling = silence_ice_tracing(|| self.agent.controlling());
        self.last_controlling = controlling;
        let prio = rfc8445_pair_prio(controlling, local_prio, remote_prio);
        if let Some(existing) = self.admitted_pairs.get_mut(&tuple) {
            if prio > existing.prio {
                existing.prio = prio;
                existing.local_prio = local_prio;
                existing.remote_prio = remote_prio;
            }
            return;
        }
        self.pair_seq = self.pair_seq.saturating_add(1);
        self.admitted_pairs.insert(
            tuple,
            AdmittedPair {
                prio,
                seq: self.pair_seq,
                local_prio,
                remote_prio,
                total_attempts: 0,
                binding_attempts: VecDeque::new(),
                last_attempt_at: None,
                last_remote_req_at: None,
            },
        );
    }

    /// Trim `admitted_pairs` identically to `is::IceAgent::form_pairs` (descending RFC 8445 pair
    /// priority, stable order retaining earlier ties and evicting the lowest-priority / newest
    /// overflow pair first) (`G2`).
    fn trim_admitted_pairs(&mut self) {
        let max_pairs = self.config.max_candidate_pairs.max(1);
        while self.admitted_pairs.len() > max_pairs {
            let Some((&victim, _)) = self
                .admitted_pairs
                .iter()
                .min_by(|(_, a), (_, b)| a.prio.cmp(&b.prio).then_with(|| b.seq.cmp(&a.seq)))
            else {
                break;
            };
            self.admitted_pairs.remove(&victim);
        }
    }

    fn resync_admitted_pairs_on_role_flip(&mut self) {
        let controlling = silence_ice_tracing(|| self.agent.controlling());
        if controlling == self.last_controlling {
            return;
        }
        self.last_controlling = controlling;
        for entry in self.admitted_pairs.values_mut() {
            entry.prio = rfc8445_pair_prio(controlling, entry.local_prio, entry.remote_prio);
        }
    }

    /// Synchronize `admitted_pairs` against `is::IceAgent`'s actual surviving checklist pairs and
    /// pair-expiry state (`G2`):
    /// - Recomputes pair priorities if a 487 role flip occurred.
    /// - Drops any pair whose remote candidate no longer has a viable pair in `is` (covering
    ///   `handle_timeout` pair expiry, `form_pairs` priority eviction, and invalidation).
    /// - Drops any pair whose local base was invalidated or whose per-tuple retry budget expired.
    fn sync_admitted_pairs_with_agent(&mut self, now: Instant) {
        self.resync_admitted_pairs_on_role_flip();
        let (live_local_bases, live_remote_addrs): (HashSet<SocketAddr>, HashSet<SocketAddr>) =
            silence_ice_tracing(|| {
                let locals = self.agent.local_candidates().map(|c| c.local()).collect();
                let remotes = self
                    .agent
                    .remote_candidates()
                    .filter(|rc| {
                        self.agent
                            .find_pair_for_equivalent_remote_candidate(rc)
                            .is_some()
                    })
                    .map(|rc| rc.addr())
                    .collect();
                (locals, remotes)
            });
        let cfg = &self.config;
        self.admitted_pairs.retain(|tuple, entry| {
            live_local_bases.contains(&tuple.local_addr)
                && live_remote_addrs.contains(&tuple.remote_addr)
                && entry.is_still_possible(now, cfg)
        });
    }

    fn record_local_candidate_pairs(&mut self, added: &Candidate) {
        let local_base = added.local();
        let local_prio = added.prio();
        let is_v4 = added.addr().is_ipv4();
        let live_remotes: Vec<(SocketAddr, u32)> = silence_ice_tracing(|| {
            self.agent
                .remote_candidates()
                .filter(|rc| {
                    rc.addr().is_ipv4() == is_v4
                        && self
                            .agent
                            .find_pair_for_equivalent_remote_candidate(rc)
                            .is_some()
                })
                .map(|rc| (rc.addr(), rc.prio()))
                .collect()
        });
        for (remote_addr, remote_prio) in live_remotes {
            self.upsert_admitted_pair(
                PathTuple {
                    local_addr: local_base,
                    remote_addr,
                },
                local_prio,
                remote_prio,
            );
        }
        self.trim_admitted_pairs();
        self.sync_admitted_pairs_with_agent(Instant::now());
    }

    fn publish_provisional_if_ready(&mut self) {
        if self.path_lost || self.committed.is_some() {
            return;
        }
        if !self.ice_state.is_connected() {
            return;
        }
        let Some(tuple) = self.latest_nomination else {
            return;
        };
        if !self.sockets.contains_key(&tuple.local_addr) {
            return;
        }
        if self
            .published_provisional
            .is_some_and(|(_, prev)| prev == tuple)
        {
            return;
        }
        self.provisional_epoch = self.provisional_epoch.saturating_add(1);
        let epoch = self.provisional_epoch;
        self.published_provisional = Some((epoch, tuple));
        let info = self.build_selected_info(tuple);
        let _ = self
            .path_state_tx
            .send(IcePathState::Provisional { epoch, info });
    }

    fn mark_path_lost(&mut self, reason: impl Into<String>) {
        if self.path_lost {
            return;
        }
        self.path_lost = true;
        self.signaling_open.store(false, Ordering::SeqCst);
        self.published_provisional = None;
        self.retire_active_bridge();
        if let Some(ref mut dns) = self.dns_task {
            dns.abort();
        }
        self.dns_pending = false;
        let _ = self.path_state_tx.send(IcePathState::Lost(reason.into()));
    }

    fn prune_ice_pending_checks(&mut self, now: Instant) {
        let ttl = silence_ice_tracing(|| self.agent.ice_timeout()).max(Duration::from_secs(30));
        self.ice_pending_checks
            .retain(|_, check| now.saturating_duration_since(check.sent_at) <= ttl);
        while self.ice_pending_checks.len() >= MAX_ICE_PENDING_CHECKS {
            let Some((&oldest_key, _)) = self
                .ice_pending_checks
                .iter()
                .min_by_key(|(_, check)| check.sent_at)
            else {
                break;
            };
            self.ice_pending_checks.remove(&oldest_key);
        }
    }

    fn drive_agent(&mut self) {
        while let Some(event) = silence_ice_tracing(|| self.agent.poll_event()) {
            match event {
                IceAgentEvent::IceRestart(_) => {}
                IceAgentEvent::DiscoveredRecv { .. } => {}
                IceAgentEvent::IceConnectionStateChange(next_state) => {
                    self.ice_state = next_state;
                    if self.committed.is_some() {
                        if !next_state.is_connected() {
                            self.mark_path_lost(format!(
                                "committed ICE path lost (state regressed to {next_state:?})"
                            ));
                        }
                    } else if next_state.is_connected() {
                        self.publish_provisional_if_ready();
                    } else {
                        // Pre-commit regression to `Checking` or `Disconnected` (`B11` / `G1`):
                        // keep signaling open so delayed trickle candidates can recover, while
                        // immediately invalidating provisional nomination and revoking both
                        // directions of any stale provisional QUIC bridge.
                        self.latest_nomination = None;
                        self.published_provisional = None;
                        self.retire_active_bridge();
                        let _ = self.path_state_tx.send(IcePathState::Negotiating);
                    }
                }
                IceAgentEvent::NominatedSend {
                    proto,
                    source,
                    destination,
                } => {
                    if proto != Protocol::Udp || !self.sockets.contains_key(&source) {
                        continue;
                    }
                    let tuple = PathTuple {
                        local_addr: source,
                        remote_addr: destination,
                    };
                    if let Some(committed) = self.committed {
                        if tuple != committed {
                            self.mark_path_lost(
                                "ICE nomination changed after path commitment; renegotiation required",
                            );
                        }
                        // Same-tuple update (e.g. prflx metadata) keeps committed path intact.
                        continue;
                    }
                    // Revoke both directions of any provisional bridge attached to a superseded
                    // tuple (`G1`).
                    if self
                        .active_bridge
                        .as_ref()
                        .is_some_and(|bridge| bridge.tuple != tuple)
                    {
                        self.retire_active_bridge();
                    }
                    self.latest_nomination = Some(tuple);
                    self.publish_provisional_if_ready();
                }
            }
        }

        let now = Instant::now();
        let mut sent = 0usize;
        while sent < MAX_TRANSMITS_PER_TICK {
            let Some(tx) = silence_ice_tracing(|| self.agent.poll_transmit()) else {
                break;
            };
            sent += 1;
            if tx.proto != Protocol::Udp {
                continue;
            }
            let Some(sock) = self.sockets.get(&tx.source).cloned() else {
                continue;
            };

            // Re-stamp outgoing ICE STUN Binding Requests with OS CSPRNG transaction IDs (`D2`)
            // and record exact `(wire_tid, local_addr, remote_addr)` for response correlation (`G1`).
            let outbound: Vec<u8> = if let Some(ref remote) = self.remote_creds {
                let is_binding_req = tx.contents.len() >= 20
                    && (tx.contents[0] & 0xC0) == 0x00
                    && u16::from_be_bytes([tx.contents[0], tx.contents[1]]) == 0x0001;
                if is_binding_req {
                    let mut chosen_tid = None;
                    for _ in 0..8 {
                        if let Ok(candidate_tid) = csprng_bytes::<12>() {
                            if !self.ice_pending_checks.contains_key(&candidate_tid)
                                && !self.stun_txns.contains_key(&candidate_tid)
                            {
                                chosen_tid = Some(candidate_tid);
                                break;
                            }
                        }
                    }
                    let Some(wire_tid) = chosen_tid else {
                        continue;
                    };
                    let Some((rewritten, internal_tid)) = rewrite_outgoing_binding_request(
                        &tx.contents,
                        remote.pwd.as_bytes(),
                        wire_tid,
                    ) else {
                        continue;
                    };
                    self.prune_ice_pending_checks(now);
                    self.ice_pending_checks.insert(
                        wire_tid,
                        IcePendingCheck {
                            internal_tid,
                            local_addr: tx.source,
                            remote_addr: tx.destination,
                            sent_at: now,
                        },
                    );
                    if let Some(entry) = self.admitted_pairs.get_mut(&PathTuple {
                        local_addr: tx.source,
                        remote_addr: tx.destination,
                    }) {
                        entry.record_attempt(wire_tid, now);
                    }
                    rewritten
                } else {
                    tx.contents.to_vec()
                }
            } else {
                tx.contents.to_vec()
            };

            // Enqueue onto the bounded non-blocking STUN/ICE writer so the ICE driver loop never
            // stalls on socket writes (`P2`) and cold Tokio sockets never drop packet #1 on
            // unprimed `try_send_to` readiness.
            let _ = self.stun_out_tx.try_send((sock, outbound, tx.destination));
        }
    }

    fn start_gathering(&mut self, dns_tx: mpsc::Sender<Vec<SocketAddr>>) {
        if self.gathering_active || self.gathering_finished {
            return;
        }
        self.gathering_active = true;

        // 1. Register and emit local host candidates on every bound UDP socket within the
        //    aggregate `max_local_candidates` budget (`G2`).
        let local_addrs = self.ordered_local_addrs.clone();
        let max_local = self.config.max_local_candidates.max(1);
        for local_addr in &local_addrs {
            if self.local_candidate_count >= max_local {
                break;
            }
            if let Ok(cand) = silence_ice_tracing(|| Candidate::host(*local_addr, Protocol::Udp)) {
                if let Some(added) =
                    silence_ice_tracing(|| self.agent.add_local_candidate(cand).cloned())
                {
                    self.local_candidate_count += 1;
                    self.known_local_addrs.insert(added.addr());
                    self.record_local_candidate_pairs(&added);
                    self.emit_local_event(LocalCandidateEvent::Candidate(IceCandidateSignal {
                        candidate: added.to_sdp_string(),
                        kind: IceCandidateKind::Host,
                        ip_family: IpFamily::from_addr(added.addr()),
                    }));
                }
            }
        }

        if self.stun_specs.is_empty() || self.local_candidate_count >= max_local {
            self.finish_gathering();
            return;
        }

        // 2. Resolve all STUN servers concurrently in an auxiliary task under ONE aggregate
        //    `stun_gather_timeout` deadline so slow DNS never stalls ICE checks or timers (`P2`).
        let deadline = Instant::now() + self.config.stun_gather_timeout;
        self.gathering_deadline = Some(deadline);
        self.dns_pending = true;

        let specs = self.stun_specs.clone();
        let allow_ipv4 = self.config.allow_ipv4;
        let allow_ipv6 = self.config.allow_ipv6;
        let tokio_deadline = tokio::time::Instant::from_std(deadline);
        let handle = tokio::spawn(async move {
            let mut lookups = JoinSet::new();
            for spec in specs {
                lookups.spawn(async move {
                    let Ok(Ok(resolved)) = tokio::time::timeout_at(
                        tokio_deadline,
                        tokio::net::lookup_host(spec.lookup_target()),
                    )
                    .await
                    else {
                        return Vec::new();
                    };
                    let mut out = Vec::new();
                    for addr in resolved {
                        let family_ok = match addr {
                            SocketAddr::V4(_) => allow_ipv4,
                            SocketAddr::V6(_) => allow_ipv6,
                        };
                        if !family_ok {
                            continue;
                        }
                        if !out.contains(&addr) {
                            out.push(addr);
                            if out.len() >= MAX_STUN_RESOLVED_ADDRS_PER_SERVER {
                                break;
                            }
                        }
                    }
                    out
                });
            }
            let _ = tokio::time::timeout_at(tokio_deadline, async {
                while let Some(res) = lookups.join_next().await {
                    if let Ok(addrs) = res {
                        if !addrs.is_empty() && dns_tx.send(addrs).await.is_err() {
                            break;
                        }
                    }
                }
            })
            .await;
            lookups.abort_all();
        });
        self.dns_task = Some(TaskAbortGuard::new(handle));
    }

    fn handle_resolved_stun_addrs(&mut self, addrs: Vec<SocketAddr>) {
        if !self.gathering_active || self.gathering_finished {
            return;
        }
        let now = Instant::now();
        let deadline = self
            .gathering_deadline
            .unwrap_or(now + self.config.stun_gather_timeout);
        if now >= deadline {
            self.finish_gathering();
            return;
        }
        let local_addrs = self.ordered_local_addrs.clone();
        'outer: for stun_addr in addrs {
            if !self.seen_stun_servers.insert(stun_addr) {
                continue;
            }
            for local_addr in &local_addrs {
                if local_addr.is_ipv4() != stun_addr.is_ipv4() {
                    continue;
                }
                if self.stun_txns.len() >= MAX_ACTIVE_STUN_TRANSACTIONS {
                    break 'outer;
                }
                let Ok(txn_id) = csprng_bytes::<12>() else {
                    break 'outer;
                };
                if let Some(sock) = self.sockets.get(local_addr).cloned() {
                    let pkt = build_binding_request(txn_id).to_vec();
                    let _ = self.stun_out_tx.try_send((sock, pkt, stun_addr));
                    self.stun_txns.insert(
                        txn_id,
                        StunTransaction {
                            generation: self.generation,
                            txn_id,
                            local_addr: *local_addr,
                            server_addr: stun_addr,
                            attempts_sent: 1,
                            next_send_at: now + Duration::from_millis(STUN_RETRY_BACKOFF_MS[0]),
                            deadline,
                        },
                    );
                }
            }
        }
    }

    fn finish_gathering(&mut self) {
        if self.gathering_finished {
            return;
        }
        self.gathering_active = false;
        self.gathering_finished = true;
        self.gathering_deadline = None;
        self.dns_pending = false;
        if let Some(ref mut dns) = self.dns_task {
            dns.abort();
        }
        self.stun_txns.clear();
        self.emit_local_event(LocalCandidateEvent::GatheringComplete);
    }

    fn tick_stun_transactions(&mut self, now: Instant) {
        if self.gathering_active
            && self
                .gathering_deadline
                .is_some_and(|deadline| now >= deadline)
        {
            self.finish_gathering();
            return;
        }
        if self.stun_txns.is_empty() {
            if self.gathering_active && !self.dns_pending {
                self.finish_gathering();
            }
            return;
        }
        let mut expired = Vec::new();
        let mut resends = Vec::new();
        for (txn_id, txn) in &mut self.stun_txns {
            if now >= txn.deadline {
                expired.push(*txn_id);
                continue;
            }
            if now >= txn.next_send_at {
                if txn.attempts_sent < STUN_RETRY_BACKOFF_MS.len() {
                    let backoff_ms = STUN_RETRY_BACKOFF_MS[txn.attempts_sent];
                    txn.attempts_sent += 1;
                    txn.next_send_at = now + Duration::from_millis(backoff_ms);
                    resends.push((txn.local_addr, txn.server_addr, txn.txn_id));
                } else {
                    txn.next_send_at = txn.deadline;
                }
            }
        }
        for id in expired {
            self.stun_txns.remove(&id);
        }
        for (local_addr, server_addr, txn_id) in resends {
            if let Some(sock) = self.sockets.get(&local_addr).cloned() {
                let pkt = build_binding_request(txn_id).to_vec();
                let _ = self.stun_out_tx.try_send((sock, pkt, server_addr));
            }
        }
        if self.stun_txns.is_empty() && self.gathering_active && !self.dns_pending {
            self.finish_gathering();
        }
    }

    fn next_stun_wakeup(&self) -> Option<Instant> {
        let txn_wake = self
            .stun_txns
            .values()
            .map(|t| t.next_send_at.min(t.deadline))
            .min();
        match (txn_wake, self.gathering_deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    fn tick_timers(&mut self, now: Instant) {
        self.tick_stun_transactions(now);
        self.prune_ice_pending_checks(now);
        silence_ice_tracing(|| self.agent.handle_timeout(now));
        self.sync_admitted_pairs_with_agent(now);
        self.drive_agent();
    }

    fn handle_stun_gathering_response(
        &mut self,
        local_addr: SocketAddr,
        from_addr: SocketAddr,
        payload: &[u8],
    ) -> bool {
        if payload.len() < 20 {
            return false;
        }
        let mut txn_id = [0u8; 12];
        txn_id.copy_from_slice(&payload[8..20]);
        let matches = self.stun_txns.get(&txn_id).is_some_and(|txn| {
            txn.generation == self.generation
                && txn.local_addr == local_addr
                && txn.server_addr == from_addr
        });
        if !matches {
            return false;
        }
        let Some(mapped) = parse_binding_success_response(payload, &txn_id) else {
            return true;
        };
        self.stun_txns.remove(&txn_id);

        let max_local = self.config.max_local_candidates.max(1);
        if mapped.is_ipv4() == local_addr.is_ipv4() && self.local_candidate_count < max_local {
            if let Ok(srflx) = silence_ice_tracing(|| {
                Candidate::server_reflexive(mapped, local_addr, Protocol::Udp)
            }) {
                // `is` deduplicates redundant reflexive candidates sharing the exact host address
                // and base (`agent.rs:661-687`), returning `None` in that case.
                if let Some(added) =
                    silence_ice_tracing(|| self.agent.add_local_candidate(srflx).cloned())
                {
                    self.local_candidate_count += 1;
                    self.known_local_addrs.insert(added.addr());
                    self.local_reflexive_map.insert(local_addr, added.addr());
                    self.record_local_candidate_pairs(&added);
                    self.emit_local_event(LocalCandidateEvent::Candidate(IceCandidateSignal {
                        candidate: added.to_sdp_string(),
                        kind: IceCandidateKind::Srflx,
                        ip_family: IpFamily::from_addr(added.addr()),
                    }));
                }
            }
        }

        if self.gathering_active
            && ((self.stun_txns.is_empty() && !self.dns_pending)
                || self.local_candidate_count >= max_local)
        {
            self.finish_gathering();
        }
        true
    }

    fn admit_remote_candidate(&mut self, candidate: Candidate) {
        if self.admit_remote_candidate_inner(candidate) {
            let now = Instant::now();
            silence_ice_tracing(|| self.agent.handle_timeout(now));
            self.drive_agent();
        }
    }

    fn admit_remote_candidate_inner(&mut self, candidate: Candidate) -> bool {
        if !self.signaling_open.load(Ordering::SeqCst) || self.committed.is_some() {
            return false;
        }
        let Some(ref remote_creds) = self.remote_creds else {
            // Stage early trickle candidates until remote credentials are installed so `is`
            // always enforces `ufrag` / generation matching (`G2`).
            self.pending_remote_candidates.push(candidate);
            return false;
        };
        if let Some(ufrag) = candidate.ufrag() {
            if ufrag != remote_creds.ufrag {
                return false;
            }
        }
        let Ok(kind) = map_direct_candidate_kind(candidate.kind()) else {
            return false;
        };
        if candidate.proto() != Protocol::Udp
            || candidate_component_id(&candidate) != Some(1)
            || !is_valid_peer_addr(candidate.addr())
        {
            return false;
        }

        // `is::IceAgent::add_remote_candidate` ignores an equivalent non-discarded candidate that
        // already belongs to a viable pair without modifying its priority (`agent.rs:773-788`).
        // Mirror that exact rule BEFORE recording so duplicate higher-priority re-signals cannot
        // skew admission priorities away from `is` (`G2`).
        let already_in_viable_pair = silence_ice_tracing(|| {
            self.agent
                .find_pair_for_equivalent_remote_candidate(&candidate)
                .is_some()
        });
        if already_in_viable_pair {
            return false;
        }

        let remote_addr = candidate.addr();
        let remote_kind = candidate.kind();
        let fallback_remote_prio = candidate.prio();
        silence_ice_tracing(|| self.agent.add_remote_candidate(candidate.clone()));

        let accepted_in_agent = silence_ice_tracing(|| {
            self.agent
                .remote_candidates()
                .any(|rc| rc.addr() == remote_addr && rc.kind() == remote_kind)
        });
        if !accepted_in_agent {
            return false;
        }

        self.known_remote_addrs.insert(remote_addr);
        self.dynamic_remote_addrs.remove(&remote_addr);
        self.remote_kind_map.insert(remote_addr, kind);

        let now = Instant::now();
        let live_pair_prio = silence_ice_tracing(|| {
            self.agent
                .find_pair_for_equivalent_remote_candidate(&candidate)
                .map(|pair| pair.prio())
        });
        if let Some(target_pair_prio) = live_pair_prio {
            let controlling = silence_ice_tracing(|| self.agent.controlling());
            let local_cands: Vec<(SocketAddr, u32, bool)> = silence_ice_tracing(|| {
                self.agent
                    .local_candidates()
                    .map(|c| (c.local(), c.prio(), c.addr().is_ipv4()))
                    .collect()
            });
            // Recover the exact remote priority `is` actually used (including when re-enabling
            // a previously discarded candidate whose original priority is preserved by `is`).
            let actual_remote_prio = silence_ice_tracing(|| {
                self.agent
                    .remote_candidates()
                    .filter(|rc| {
                        rc.addr() == remote_addr
                            && rc.kind() == remote_kind
                            && rc.proto() == Protocol::Udp
                    })
                    .find(|rc| {
                        local_cands.iter().any(|&(_, lp, is_v4)| {
                            is_v4 == remote_addr.is_ipv4()
                                && rfc8445_pair_prio(controlling, lp, rc.prio()) == target_pair_prio
                        })
                    })
                    .map(|rc| rc.prio())
            })
            .unwrap_or(fallback_remote_prio);

            for (local_base, local_prio, is_v4) in local_cands {
                if is_v4 == remote_addr.is_ipv4() {
                    self.upsert_admitted_pair(
                        PathTuple {
                            local_addr: local_base,
                            remote_addr,
                        },
                        local_prio,
                        actual_remote_prio,
                    );
                }
            }
            self.trim_admitted_pairs();
        }
        self.sync_admitted_pairs_with_agent(now);
        true
    }

    fn handle_udp_packet(&mut self, local_addr: SocketAddr, from_addr: SocketAddr, payload: Bytes) {
        if self.path_lost {
            return;
        }
        // Strict RFC 7983 classification:
        // 1. STUN (top two bits `00` + magic cookie `0x2112A442`)
        if is_rfc7983_stun(&payload) {
            if self.handle_stun_gathering_response(local_addr, from_addr, &payload) {
                self.drive_agent();
                return;
            }

            let Ok(wire_msg) = silence_ice_tracing(|| StunMessage::parse(&payload)) else {
                return;
            };
            let now = Instant::now();

            if wire_msg.is_binding_request() {
                // Authenticate incoming STUN Binding Request BEFORE admitting dynamic candidates
                // or dynamic candidate pairs (`G2`).
                let Some((target_ufrag, sender_ufrag)) = wire_msg.split_username() else {
                    return;
                };
                if target_ufrag != self.local_creds.ufrag {
                    return;
                }
                if let Some(ref remote) = self.remote_creds {
                    if sender_ufrag != remote.ufrag {
                        return;
                    }
                }
                if !wire_msg.verify(self.local_creds.pwd.as_bytes(), |k, p| {
                    RING_SHA1_HMAC.sha1_hmac(k, p)
                }) {
                    return;
                }
                // Defer authenticated pre-credential requests in a bounded driver-owned queue
                // rather than feeding `is`'s uncapped `stun_server_queue` before `StartConnect`
                // installs remote credentials and admits staged candidates (`G2`).
                if self.remote_creds.is_none() {
                    if self.pending_early_stun_reqs.len() < MAX_EARLY_STUN_REQUESTS {
                        self.pending_early_stun_reqs
                            .push_back((local_addr, from_addr, payload));
                    }
                    return;
                }

                let pair_tuple = PathTuple {
                    local_addr,
                    remote_addr: from_addr,
                };
                // Sync against expired/retired pairs in `is` BEFORE enforcing checklist capacity
                // so a newly vacant slot can admit a replacement pair (`G2`).
                self.sync_admitted_pairs_with_agent(now);
                // Enforce one consistent priority-trimmed checklist admission policy across
                // signaled, pruned, and dynamically discovered `prflx` pairs (`G2`).
                if let Some(existing) = self.admitted_pairs.get_mut(&pair_tuple) {
                    existing.last_remote_req_at = Some(now);
                } else {
                    let max_pairs = self.config.max_candidate_pairs.max(1);
                    if self.admitted_pairs.len() >= max_pairs {
                        return;
                    }
                    let is_new_remote = !self.known_remote_addrs.contains(&from_addr)
                        && !self.dynamic_remote_addrs.contains(&from_addr);
                    let max_dynamic = self.config.max_dynamic_candidates.max(1);
                    if is_new_remote
                        && self.dynamic_remote_addrs.len() + self.dynamic_local_addrs.len()
                            >= max_dynamic
                    {
                        return;
                    }
                    let Some(local_prio) = silence_ice_tracing(|| {
                        self.agent
                            .local_candidates()
                            .filter(|c| c.local() == local_addr)
                            .map(|c| c.prio())
                            .max()
                    }) else {
                        return;
                    };
                    let remote_prio = silence_ice_tracing(|| {
                        self.agent
                            .remote_candidates()
                            .filter(|rc| rc.addr() == from_addr)
                            .map(|rc| rc.prio())
                            .max()
                    })
                    .unwrap_or_else(|| wire_msg.prio().unwrap_or(0));
                    if is_new_remote {
                        self.dynamic_remote_addrs.insert(from_addr);
                        self.remote_kind_map
                            .entry(from_addr)
                            .or_insert(IceCandidateKind::Prflx);
                    }
                    self.upsert_admitted_pair(pair_tuple, local_prio, remote_prio);
                    if let Some(entry) = self.admitted_pairs.get_mut(&pair_tuple) {
                        entry.last_remote_req_at = Some(now);
                    }
                }

                let pkt = StunPacket {
                    proto: Protocol::Udp,
                    source: from_addr,
                    destination: local_addr,
                    message: wire_msg,
                };
                silence_ice_tracing(|| self.agent.handle_packet(now, pkt));
                self.sync_admitted_pairs_with_agent(now);
                self.drive_agent();
                return;
            }

            if wire_msg.is_successful_binding_response() || wire_msg.is_failed_binding_response() {
                let Some(remote_pwd) = self.remote_creds.as_ref().map(|c| c.pwd.clone()) else {
                    return;
                };
                let mut wire_tid = [0u8; 12];
                wire_tid.copy_from_slice(&payload[8..20]);
                // Enforce exact `(wire_tid, local_addr, from_addr)` tuple correlation (`G1`).
                let matches_tuple = self.ice_pending_checks.get(&wire_tid).is_some_and(|check| {
                    check.local_addr == local_addr && check.remote_addr == from_addr
                });
                if !matches_tuple {
                    return;
                }
                // Verify HMAC BEFORE consuming `wire_tid` so forged responses cannot invalidate
                // legitimate in-flight checks.
                if !wire_msg.verify(remote_pwd.as_bytes(), |k, p| RING_SHA1_HMAC.sha1_hmac(k, p)) {
                    return;
                }
                let Some(check) = self.ice_pending_checks.remove(&wire_tid) else {
                    return;
                };

                // Bound dynamically discovered local `prflx` addresses (`is/src/agent.rs:1965`) (`G2`).
                if wire_msg.is_successful_binding_response() {
                    if let Some(mapped) = wire_msg.mapped_address() {
                        if !self.known_local_addrs.contains(&mapped)
                            && !self.dynamic_local_addrs.contains(&mapped)
                        {
                            let max_dynamic = self.config.max_dynamic_candidates.max(1);
                            if self.dynamic_remote_addrs.len() + self.dynamic_local_addrs.len()
                                >= max_dynamic
                            {
                                return;
                            }
                            self.dynamic_local_addrs.insert(mapped);
                        }
                    }
                }

                // Reverse-translate CSPRNG `wire_tid` back to `is`'s internal `TransId` (`D2`).
                let Some(translated_bytes) = translate_incoming_binding_response(
                    &wire_msg,
                    check.internal_tid,
                    remote_pwd.as_bytes(),
                ) else {
                    return;
                };
                let Ok(internal_msg) =
                    silence_ice_tracing(|| StunMessage::parse(&translated_bytes))
                else {
                    return;
                };
                let pkt = StunPacket {
                    proto: Protocol::Udp,
                    source: from_addr,
                    destination: local_addr,
                    message: internal_msg,
                };
                let is_success_resp = wire_msg.is_successful_binding_response();
                silence_ice_tracing(|| self.agent.handle_packet(now, pkt));
                if is_success_resp {
                    if let Some(entry) = self.admitted_pairs.get_mut(&PathTuple {
                        local_addr,
                        remote_addr: from_addr,
                    }) {
                        entry.record_response(wire_tid);
                    }
                }
                self.sync_admitted_pairs_with_agent(now);
                self.drive_agent();
                return;
            }
            return;
        }

        // 2. Non-STUN traffic: positively require the QUIC fixed bit (`0x40`) AND exact
        //    pinned nominated `(local_addr, from_addr)` tuple match.
        if !has_quic_fixed_bit(&payload) {
            return;
        }
        if let Some(bridge) = &self.active_bridge {
            if bridge.tuple.local_addr == local_addr && bridge.tuple.remote_addr == from_addr {
                if let Err(err) = bridge.inbound_tx.try_send(payload) {
                    if matches!(err, mpsc::error::TrySendError::Full(_)) {
                        bridge.inbound_drops.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    fn handle_command(&mut self, cmd: DriverCommand, dns_tx: &mpsc::Sender<Vec<SocketAddr>>) {
        match cmd {
            DriverCommand::Gather => {
                self.start_gathering(dns_tx.clone());
                self.drive_agent();
            }
            DriverCommand::AddRemoteCandidate { candidate } => {
                self.admit_remote_candidate(candidate);
            }
            DriverCommand::StartConnect { remote } => {
                self.connect_started = true;
                self.remote_creds = Some(remote.clone());
                silence_ice_tracing(|| {
                    self.agent.set_remote_credentials(IceCreds {
                        ufrag: remote.ufrag,
                        pass: remote.pwd,
                    });
                });
                let staged = std::mem::take(&mut self.pending_remote_candidates);
                for cand in staged {
                    let _ = self.admit_remote_candidate_inner(cand);
                }
                // Replay any authenticated pre-credential STUN Binding Requests through the same
                // `admitted_pairs` capacity-enforcing path AFTER staged candidates are admitted (`G2`).
                let early_reqs = std::mem::take(&mut self.pending_early_stun_reqs);
                for (local_addr, from_addr, payload) in early_reqs {
                    self.handle_udp_packet(local_addr, from_addr, payload);
                }
                let now = Instant::now();
                silence_ice_tracing(|| self.agent.handle_timeout(now));
                self.sync_admitted_pairs_with_agent(now);
                self.drive_agent();
            }
            DriverCommand::AttachBridge { tuple, reply } => {
                if self.path_lost {
                    let _ = reply.send(Err(AttachBridgeError::Failed(P2pError::closed(
                        P2pDiagnosticCode::NoDirectPath,
                        "ICE path already lost",
                    ))));
                    return;
                }
                if let Some(committed) = self.committed {
                    if committed != tuple {
                        let _ = reply.send(Err(AttachBridgeError::Failed(P2pError::new(
                            P2pDiagnosticCode::NoDirectPath,
                            "requested QUIC bridge tuple does not match committed ICE path",
                        ))));
                        return;
                    }
                } else {
                    // Pre-commit attachment requires active connectivity AND matching latest
                    // provisional nomination (`G1`).
                    if !self.ice_state.is_connected() {
                        let _ = reply.send(Err(AttachBridgeError::Negotiating));
                        return;
                    }
                    match self.latest_nomination {
                        Some(current) if current == tuple => {}
                        Some(current) => {
                            let info = self.build_selected_info(current);
                            let _ = reply.send(Err(AttachBridgeError::NominationChanged {
                                epoch: self.provisional_epoch,
                                info,
                            }));
                            return;
                        }
                        None => {
                            let _ = reply.send(Err(AttachBridgeError::Negotiating));
                            return;
                        }
                    }
                }
                let Some(sock) = self.sockets.get(&tuple.local_addr).cloned() else {
                    let _ = reply.send(Err(AttachBridgeError::Failed(P2pError::new(
                        P2pDiagnosticCode::NoDirectPath,
                        "local socket for nominated ICE tuple is no longer active",
                    ))));
                    return;
                };
                self.retire_active_bridge();
                self.bridge_gen_seq = self.bridge_gen_seq.saturating_add(1);
                let bridge_gen = self.bridge_gen_seq;
                let revoke = CancellationToken::new();
                let (inbound_tx, inbound_rx) = mpsc::channel(INBOUND_QUEUE_CAPACITY);
                let inbound_drops = Arc::new(AtomicUsize::new(0));
                self.active_bridge = Some(ActiveQuicBridge {
                    gen: bridge_gen,
                    tuple,
                    inbound_tx,
                    inbound_drops: inbound_drops.clone(),
                    revoke: revoke.clone(),
                });
                let _ = reply.send(Ok((sock, inbound_rx, inbound_drops, bridge_gen, revoke)));
            }
            DriverCommand::CommitPath {
                tuple,
                bridge_gen,
                reply,
            } => {
                if self.path_lost {
                    let _ = reply.send(Err(CommitPathError::Failed(P2pError::closed(
                        P2pDiagnosticCode::NoDirectPath,
                        "ICE path lost before commitment",
                    ))));
                    return;
                }
                if !self.ice_state.is_connected() {
                    // Pre-commit regression right after TLS succeeds is retriable within the
                    // caller's original handshake deadline (`G1`).
                    let _ = reply.send(Err(CommitPathError::Negotiating));
                    return;
                }
                match self.latest_nomination {
                    None => {
                        let _ = reply.send(Err(CommitPathError::Negotiating));
                        return;
                    }
                    Some(current) if current != tuple => {
                        let info = self.build_selected_info(current);
                        let _ = reply.send(Err(CommitPathError::NominationChanged {
                            epoch: self.provisional_epoch,
                            info,
                        }));
                        return;
                    }
                    Some(_) => {}
                }
                // Verify the caller holds the CURRENT live bridge generation (prevents committing
                // a retired bridge after an `A -> Negotiating -> A` round-trip) (`G1`).
                let live_bridge_matches = self
                    .active_bridge
                    .as_ref()
                    .is_some_and(|bridge| bridge.gen == bridge_gen && bridge.tuple == tuple);
                if !live_bridge_matches {
                    let info = self.build_selected_info(tuple);
                    let _ = reply.send(Err(CommitPathError::BridgeRetired {
                        epoch: self.provisional_epoch,
                        info,
                    }));
                    return;
                }

                // Invalidate all unused local candidate bases before retiring their sockets.
                let unused_candidates: Vec<Candidate> = silence_ice_tracing(|| {
                    self.agent
                        .local_candidates()
                        .filter(|c| c.local() != tuple.local_addr)
                        .collect()
                });
                for cand in unused_candidates {
                    silence_ice_tracing(|| {
                        let _ = self.agent.invalidate_candidate(&cand);
                    });
                }
                self.admitted_pairs
                    .retain(|pair, _| pair.local_addr == tuple.local_addr);

                self.sockets.retain(|addr, _| *addr == tuple.local_addr);
                self.socket_readers.abort_except(tuple.local_addr);
                self.finish_gathering();
                self.signaling_open.store(false, Ordering::SeqCst);
                self.committed = Some(tuple);

                let info = self.build_selected_info(tuple);
                let _ = self
                    .path_state_tx
                    .send(IcePathState::Committed(info.clone()));
                let _ = reply.send(Ok(info));
                self.drive_agent();
            }
            #[cfg(test)]
            DriverCommand::ActiveSocketCount { reply } => {
                let _ = reply.send(self.sockets.len());
            }
            #[cfg(test)]
            DriverCommand::DynamicRemoteCount { reply } => {
                let _ = reply.send(self.dynamic_remote_addrs.len());
            }
            #[cfg(test)]
            DriverCommand::InvalidateLocalCandidateForTest { local_addr, reply } => {
                let matching: Vec<Candidate> = silence_ice_tracing(|| {
                    self.agent
                        .local_candidates()
                        .filter(|c| c.local() == local_addr)
                        .collect()
                });
                for cand in matching {
                    silence_ice_tracing(|| {
                        let _ = self.agent.invalidate_candidate(&cand);
                    });
                }
                self.admitted_pairs
                    .retain(|pair, _| pair.local_addr != local_addr);
                let now = Instant::now();
                silence_ice_tracing(|| self.agent.handle_timeout(now));
                self.drive_agent();
                let _ = reply.send(());
            }
            #[cfg(test)]
            DriverCommand::InvalidateRemoteCandidateForTest { remote_addr, reply } => {
                let matching: Vec<Candidate> = silence_ice_tracing(|| {
                    self.agent
                        .remote_candidates()
                        .filter(|c| c.addr() == remote_addr)
                        .collect()
                });
                for cand in matching {
                    silence_ice_tracing(|| {
                        let _ = self.agent.invalidate_candidate(&cand);
                    });
                }
                self.admitted_pairs
                    .retain(|pair, _| pair.remote_addr != remote_addr);
                let now = Instant::now();
                silence_ice_tracing(|| self.agent.handle_timeout(now));
                self.drive_agent();
                let _ = reply.send(());
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_ice_driver(
    mut agent: IceAgent,
    local_creds: IceCredentials,
    config: P2pIceConfig,
    stun_specs: Vec<StunServerSpec>,
    sockets: HashMap<SocketAddr, Arc<UdpSocket>>,
    ordered_local_addrs: Vec<SocketAddr>,
    mut cmd_rx: mpsc::UnboundedReceiver<DriverCommand>,
    local_cand_tx: mpsc::Sender<LocalCandidateEvent>,
    local_cand_overflowed: Arc<AtomicBool>,
    path_state_tx: watch::Sender<IcePathState>,
    signaling_open: Arc<AtomicBool>,
    shutdown: CancellationToken,
    done_tx: watch::Sender<bool>,
) {
    let (udp_tx, mut udp_rx) =
        mpsc::channel::<(SocketAddr, SocketAddr, Bytes)>(INCOMING_UDP_QUEUE_CAPACITY);
    let mut socket_readers = SocketReadersGuard::new();
    for (&local_addr, sock) in &sockets {
        let sock = sock.clone();
        let udp_tx = udp_tx.clone();
        let reader_stop = shutdown.clone();
        let handle = tokio::spawn(async move {
            let mut buf = vec![0u8; MAX_DATAGRAM_BYTES];
            loop {
                let recv = tokio::select! {
                    biased;
                    _ = reader_stop.cancelled() => break,
                    res = sock.recv_from(&mut buf) => res,
                };
                match recv {
                    Ok((0, _)) => continue,
                    Ok((n, peer)) => {
                        let pkt = Bytes::copy_from_slice(&buf[..n]);
                        if matches!(
                            udp_tx.try_send((local_addr, peer, pkt)),
                            Err(mpsc::error::TrySendError::Closed(_))
                        ) {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        socket_readers.insert(local_addr, handle);
    }
    drop(udp_tx);

    // Prime Sans-IO agent timers before entering the main event loop.
    let now = Instant::now();
    silence_ice_tracing(|| agent.handle_timeout(now));

    let (dns_tx, mut dns_rx) = mpsc::channel::<Vec<SocketAddr>>(32);
    let mut dns_sender: Option<mpsc::Sender<Vec<SocketAddr>>> = Some(dns_tx);

    let (stun_out_tx, mut stun_out_rx) =
        mpsc::channel::<(Arc<UdpSocket>, Vec<u8>, SocketAddr)>(OUTBOUND_STUN_QUEUE_CAPACITY);
    let out_stop = shutdown.clone();
    let stun_out_task = TaskAbortGuard::new(tokio::spawn(async move {
        loop {
            let item = tokio::select! {
                biased;
                _ = out_stop.cancelled() => break,
                next = stun_out_rx.recv() => next,
            };
            let Some((sock, pkt, dest)) = item else {
                break;
            };
            let _ = tokio::select! {
                biased;
                _ = out_stop.cancelled() => break,
                res = sock.send_to(&pkt, dest) => res,
            };
        }
    }));

    let initial_controlling = silence_ice_tracing(|| agent.controlling());
    let mut state = DriverState {
        agent,
        local_creds,
        remote_creds: None,
        config,
        stun_specs,
        sockets,
        ordered_local_addrs,
        known_local_addrs: HashSet::new(),
        local_candidate_count: 0,
        socket_readers,
        local_cand_tx,
        local_cand_overflowed,
        local_cand_terminal_sent: false,
        path_state_tx,
        signaling_open,
        generation: 1,
        gathering_active: false,
        gathering_finished: false,
        gathering_deadline: None,
        dns_task: None,
        dns_pending: false,
        stun_out_tx,
        _stun_out_task: stun_out_task,
        seen_stun_servers: HashSet::new(),
        stun_txns: HashMap::new(),
        ice_pending_checks: HashMap::new(),
        local_reflexive_map: HashMap::new(),
        pending_remote_candidates: Vec::new(),
        pending_early_stun_reqs: VecDeque::new(),
        known_remote_addrs: HashSet::new(),
        dynamic_remote_addrs: HashSet::new(),
        dynamic_local_addrs: HashSet::new(),
        last_controlling: initial_controlling,
        pair_seq: 0,
        admitted_pairs: HashMap::new(),
        remote_kind_map: HashMap::new(),
        ice_state: IceConnectionState::New,
        latest_nomination: None,
        provisional_epoch: 0,
        published_provisional: None,
        bridge_gen_seq: 0,
        committed: None,
        active_bridge: None,
        path_lost: false,
        connect_started: false,
    };
    state.drive_agent();

    loop {
        // Compute next wake and immediately service overdue timers BEFORE draining sustained UDP
        // media traffic so STUN keepalives and ICE timeouts can never be starved (`P2`).
        let compute_next_wake = |st: &mut DriverState| {
            let next_agent_wake = silence_ice_tracing(|| st.agent.poll_timeout());
            let next_stun_wake = st.next_stun_wakeup();
            match (next_agent_wake, next_stun_wake) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            }
        };

        let mut next_wake = compute_next_wake(&mut state);
        let loop_now = Instant::now();
        if next_wake.is_some_and(|deadline| loop_now >= deadline) {
            state.tick_timers(loop_now);
            next_wake = compute_next_wake(&mut state);
        }

        let sleep_fut = async move {
            match next_wake {
                Some(deadline) => {
                    let dur = deadline.saturating_duration_since(Instant::now());
                    tokio::time::sleep(dur).await;
                }
                None => std::future::pending::<()>().await,
            }
        };

        let dns_active = state.dns_pending;
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            cmd = cmd_rx.recv() => match cmd {
                Some(cmd) => {
                    let is_gather = matches!(cmd, DriverCommand::Gather);
                    if let Some(ref tx) = dns_sender {
                        state.handle_command(cmd, tx);
                    } else {
                        let (dead_tx, _) = mpsc::channel(1);
                        state.handle_command(cmd, &dead_tx);
                    }
                    // Drop our driver-side clone after `Gather` hands off its clone to the DNS
                    // helper so `dns_rx.recv()` observes `None` as soon as all DNS lookups finish!
                    if is_gather {
                        dns_sender.take();
                    }
                }
                None => break,
            },
            // Prioritize timer ticks above sustained UDP bursts (`P2`).
            _ = sleep_fut => {
                let tick_now = Instant::now();
                state.tick_timers(tick_now);
            }
            dns_res = dns_rx.recv(), if dns_active => match dns_res {
                Some(addrs) => {
                    state.handle_resolved_stun_addrs(addrs);
                    state.drive_agent();
                }
                None => {
                    state.dns_pending = false;
                    if state.stun_txns.is_empty() && state.gathering_active {
                        state.finish_gathering();
                    }
                }
            },
            pkt = udp_rx.recv() => match pkt {
                Some((local_addr, from_addr, payload)) => {
                    state.handle_udp_packet(local_addr, from_addr, payload);
                    // Process up to a bounded batch before looping back to re-check timers/commands.
                    let mut processed = 1usize;
                    while processed < MAX_UDP_PACKETS_PER_TURN {
                        match udp_rx.try_recv() {
                            Ok((la, fa, pl)) => {
                                state.handle_udp_packet(la, fa, pl);
                                processed += 1;
                            }
                            Err(_) => break,
                        }
                    }
                }
                None => break,
            }
        }
    }

    state.signaling_open.store(false, Ordering::SeqCst);
    state.retire_active_bridge();
    drop(state);
    let _ = done_tx.send(true);
}
