//! Pure-P2P direct data-plane transport adapter (Sans-IO Full ICE + pinned QUIC TLS 1.3 + HTTP/3).
//!
//! Enforces zero cloud media relay:
//! - ICE allows only UDP `host`, `srflx`, and `prflx` candidates (`turn:`/`turns:`/`stuns:` and
//!   relay candidates are rejected fail-closed on both local configuration and remote signaling).
//! - Our own Tokio UDP/ICE driver owns candidate sockets, performs strict RFC 7983 STUN-vs-QUIC
//!   demultiplexing (requiring the QUIC fixed bit `0x40` for non-STUN packets), keeps candidate
//!   sockets alive through provisional nomination, and pins ingress/egress strictly to the single
//!   nominated tuple before retiring unused sockets upon QUIC handshake commitment.
//! - QUIC disables fixed-bit greasing (`grease_quic_bit(false)`), disables 0-RTT and PMTUD over
//!   standard UDP sockets (`initial_mtu = 1200`, `min_mtu = 1200`, `may_fragment = true`),
//!   enforces ALPN `h3`, pins the Host P-256 certificate public key via `crate::tls::PeerPin`,
//!   and isolates synchronous Host signing onto dedicated bounded server session OS threads.
//! - A first-party thin `h3::quic` adapter directly wraps `quinn` streams so client mid-read
//!   cancellation immediately sends `STOP_SENDING(H3_REQUEST_CANCELLED)` and server handlers
//!   observe both `SendStream::stopped()` and receive-side `RESET_STREAM` independently while
//!   awaiting upstream I/O.

pub(crate) mod h3_adapter;
pub mod http3;
pub mod ice;
pub mod quic;
pub mod socket;
pub mod stun;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::{fmt, net::SocketAddr, sync::Arc, time::Duration};
use tokio::sync::Semaphore;

pub const P2P_H3_ALPN: &[u8] = b"h3";
pub const P2P_SERVER_NAME: &str = "meow-host.local";
pub const DEFAULT_HANDSHAKE_SLOTS: usize = 8;
pub const DEFAULT_MAX_ACTIVE_SESSIONS: usize = 16;

/// Tracing filter directive to suppress third-party ICE `TRACE`/`DEBUG` logs.
///
/// `p2p_transport` enforces tracing suppression around all calls into `is` at runtime via
/// `tracing::dispatcher::with_default(&tracing::Dispatch::none(), ...)` (zero locks, zero callsite
/// rebuilds) so host `TRACE` subscribers cannot leak third-party credential events. Hosts may
/// additionally include this directive in their log configuration as defense-in-depth.
pub const ICE_DEPENDENCY_TRACING_FILTER: &str = "is=off,str0m_proto=off";

/// Structured user- and telemetry-facing diagnostic codes for pure-P2P data sessions.
/// Auth/lease/revocation errors remain distinct session errors and are never mapped here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum P2pDiagnosticCode {
    SignalingUnavailable,
    NoDirectPath,
    TransportHandshakeFailed,
    SourceUnavailable,
    InsufficientThroughput,
    UnsupportedMediaFormat,
}

impl P2pDiagnosticCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SignalingUnavailable => "SIGNALING_UNAVAILABLE",
            Self::NoDirectPath => "NO_DIRECT_PATH",
            Self::TransportHandshakeFailed => "TRANSPORT_HANDSHAKE_FAILED",
            Self::SourceUnavailable => "SOURCE_UNAVAILABLE",
            Self::InsufficientThroughput => "INSUFFICIENT_THROUGHPUT",
            Self::UnsupportedMediaFormat => "UNSUPPORTED_MEDIA_FORMAT",
        }
    }
}

impl fmt::Display for P2pDiagnosticCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Typed internal failure classification preserving protocol, cancellation, shutdown, and timeout
/// causes independently from the six public telemetry diagnostic codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P2pErrorKind {
    Signaling,
    NoDirectPath,
    HandshakeFailed,
    IdentityMismatch,
    Cancelled,
    Closed,
    ConnectionLost,
    ProtocolError,
    Timeout,
    SourceFailure,
}

#[derive(Debug, Clone)]
pub struct P2pError {
    pub code: P2pDiagnosticCode,
    pub kind: P2pErrorKind,
    pub message: String,
    pub identity_mismatch: bool,
}

impl P2pError {
    pub fn new(code: P2pDiagnosticCode, message: impl Into<String>) -> Self {
        let kind = match code {
            P2pDiagnosticCode::SignalingUnavailable => P2pErrorKind::Signaling,
            P2pDiagnosticCode::NoDirectPath => P2pErrorKind::NoDirectPath,
            P2pDiagnosticCode::TransportHandshakeFailed => P2pErrorKind::HandshakeFailed,
            P2pDiagnosticCode::SourceUnavailable => P2pErrorKind::SourceFailure,
            P2pDiagnosticCode::InsufficientThroughput => P2pErrorKind::Timeout,
            P2pDiagnosticCode::UnsupportedMediaFormat => P2pErrorKind::ProtocolError,
        };
        Self::with_kind(code, kind, message)
    }

    pub fn with_kind(
        code: P2pDiagnosticCode,
        kind: P2pErrorKind,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
            identity_mismatch: kind == P2pErrorKind::IdentityMismatch,
        }
    }

    pub fn identity_mismatch(message: impl Into<String>) -> Self {
        Self {
            code: P2pDiagnosticCode::TransportHandshakeFailed,
            kind: P2pErrorKind::IdentityMismatch,
            message: message.into(),
            identity_mismatch: true,
        }
    }

    pub fn cancelled(code: P2pDiagnosticCode, message: impl Into<String>) -> Self {
        Self::with_kind(code, P2pErrorKind::Cancelled, message)
    }

    pub fn closed(code: P2pDiagnosticCode, message: impl Into<String>) -> Self {
        Self::with_kind(code, P2pErrorKind::Closed, message)
    }

    pub fn connection_lost(code: P2pDiagnosticCode, message: impl Into<String>) -> Self {
        Self::with_kind(code, P2pErrorKind::ConnectionLost, message)
    }

    pub fn protocol_error(code: P2pDiagnosticCode, message: impl Into<String>) -> Self {
        Self::with_kind(code, P2pErrorKind::ProtocolError, message)
    }

    pub fn timeout(code: P2pDiagnosticCode, message: impl Into<String>) -> Self {
        Self::with_kind(code, P2pErrorKind::Timeout, message)
    }
}

impl fmt::Display for P2pError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({:?}): {}", self.code, self.kind, self.message)
    }
}

impl std::error::Error for P2pError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P2pRole {
    /// Native Client (ICE controlling, QUIC/HTTP3 client).
    Client,
    /// Home MeowCore Hub (ICE controlled, QUIC/HTTP3 server).
    Hub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IceCandidateKind {
    Host,
    Srflx,
    Prflx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IpFamily {
    Ipv4,
    Ipv6,
}

impl IpFamily {
    pub fn from_addr(addr: SocketAddr) -> Self {
        match addr {
            SocketAddr::V4(_) => Self::Ipv4,
            SocketAddr::V6(_) => Self::Ipv6,
        }
    }
}

/// ICE credentials with redacted `Debug` formatting so passwords never appear in logs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IceCredentials {
    pub ufrag: String,
    pub pwd: String,
}

impl fmt::Debug for IceCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IceCredentials")
            .field("ufrag", &"<redacted>")
            .field("pwd", &"<redacted>")
            .finish()
    }
}

/// Signaled ICE candidate with redacted `Debug` formatting so SDP addresses and `ufrag` values
/// never appear in debug logs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IceCandidateSignal {
    pub candidate: String,
    pub kind: IceCandidateKind,
    pub ip_family: IpFamily,
}

impl fmt::Debug for IceCandidateSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IceCandidateSignal")
            .field("candidate", &"<redacted>")
            .field("kind", &self.kind)
            .field("ip_family", &self.ip_family)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct P2pIceConfig {
    /// STUN server URLs (`stun:host[:port]` only; `turn:`/`turns:`/`stuns:` and credentials rejected).
    pub stun_urls: Vec<String>,
    /// Maximum wall-clock duration to establish a nominated direct candidate pair.
    pub connect_timeout: Duration,
    /// Aggregate maximum wall-clock duration for STUN server DNS resolution and `srflx` gathering.
    pub stun_gather_timeout: Duration,
    /// Initial STUN connectivity-check retransmission timeout (`is::IceAgent::set_initial_stun_rto`).
    /// Doubles per retry up to `stun_max_rto`.
    pub stun_initial_rto: Duration,
    /// Maximum STUN RTO and steady-state keepalive probe cadence (`is::IceAgent::set_max_stun_rto`).
    pub stun_max_rto: Duration,
    /// Maximum unanswered STUN retransmits before failing a candidate pair
    /// (`is::IceAgent::set_max_stun_retransmits`).
    ///
    /// Note: `is 0.12.1` additionally retains a pair for 15s after the last received peer Binding
    /// Request (`RECENT_BINDING_REQUEST`); active data-plane loss is also bounded by QUIC
    /// `idle_timeout`.
    pub stun_max_retransmits: usize,
    /// Enable IPv4 UDP candidates.
    pub allow_ipv4: bool,
    /// Enable IPv6 UDP candidates.
    pub allow_ipv6: bool,
    /// Include loopback interfaces (`127.0.0.1` / `::1`); disabled by default for production,
    /// enabled explicitly in loopback verification tests.
    pub include_loopback: bool,
    /// Aggregate limit on local candidates (`host` + `srflx`) per negotiation.
    pub max_local_candidates: usize,
    /// Aggregate limit on signaled remote candidates per negotiation.
    pub max_remote_candidates: usize,
    /// Maximum candidate pairs tracked across both signaled and dynamically discovered pairs.
    pub max_candidate_pairs: usize,
    /// Aggregate limit on dynamically discovered authenticated `prflx` endpoints.
    pub max_dynamic_candidates: usize,
}

impl Default for P2pIceConfig {
    fn default() -> Self {
        Self {
            stun_urls: Vec::new(),
            connect_timeout: Duration::from_secs(10),
            stun_gather_timeout: Duration::from_secs(3),
            stun_initial_rto: Duration::from_millis(250),
            stun_max_rto: Duration::from_secs(3),
            stun_max_retransmits: 9,
            allow_ipv4: true,
            allow_ipv6: true,
            include_loopback: false,
            max_local_candidates: 32,
            max_remote_candidates: 64,
            max_candidate_pairs: 256,
            max_dynamic_candidates: 64,
        }
    }
}

/// Separate admission bounds for synchronous server signing vs established P2P server sessions.
#[derive(Debug, Clone)]
pub struct P2pServerLimits {
    /// Concurrent synchronous TLS handshake / signing workers permitted.
    pub handshake_slots: Arc<Semaphore>,
    /// Concurrent active dedicated server session threads permitted.
    pub active_sessions: Arc<Semaphore>,
}

impl P2pServerLimits {
    pub fn new(handshake_slots: usize, max_active_sessions: usize) -> Self {
        Self {
            handshake_slots: Arc::new(Semaphore::new(handshake_slots.max(1))),
            active_sessions: Arc::new(Semaphore::new(max_active_sessions.max(1))),
        }
    }
}

impl Default for P2pServerLimits {
    fn default() -> Self {
        Self::new(DEFAULT_HANDSHAKE_SLOTS, DEFAULT_MAX_ACTIVE_SESSIONS)
    }
}

#[derive(Debug, Clone)]
pub struct P2pTransportConfig {
    pub ice: P2pIceConfig,
    /// Maximum duration allowed for pinned QUIC TLS 1.3 handshake (including provisional restarts).
    pub handshake_timeout: Duration,
    /// QUIC idle timeout before closing an inactive session.
    pub idle_timeout: Duration,
    /// QUIC keepalive interval.
    pub keep_alive_interval: Duration,
    /// Maximum concurrent HTTP/3 request streams per P2P session.
    pub max_concurrent_bidi_streams: u32,
    /// Per-stream receive flow-control window (bytes).
    pub stream_receive_window: u32,
    /// Connection-wide receive flow-control window (bytes).
    pub receive_window: u32,
    /// Connection-wide send window (bytes).
    pub send_window: u64,
    /// Maximum time allowed for HTTP/3 connection initialization (`SETTINGS` exchange setup).
    pub http3_init_timeout: Duration,
    /// Maximum time allowed for request/response header resolution before aborting the stream.
    pub http3_header_timeout: Duration,
    /// Maximum cooperative drain window during HTTP/3 server shutdown before forced task abort.
    pub http3_shutdown_timeout: Duration,
    /// Maximum HTTP/3 header section size in bytes (`SETTINGS_MAX_FIELD_SECTION_SIZE`).
    pub http3_max_field_section_size: u64,
}

impl Default for P2pTransportConfig {
    fn default() -> Self {
        Self {
            ice: P2pIceConfig::default(),
            handshake_timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(30),
            keep_alive_interval: Duration::from_secs(5),
            max_concurrent_bidi_streams: 64,
            stream_receive_window: 2 * 1024 * 1024,
            receive_window: 8 * 1024 * 1024,
            send_window: 8 * 1024 * 1024,
            http3_init_timeout: Duration::from_secs(5),
            http3_header_timeout: Duration::from_secs(10),
            http3_shutdown_timeout: Duration::from_secs(3),
            http3_max_field_section_size: 16 * 1024,
        }
    }
}

/// Honest metadata describing the selected direct UDP tuple.
///
/// Note: Sans-IO ICE reports the backing local socket address (`local.base()`) on nomination.
/// `local_kind` therefore reflects the backing local socket (`Host`), while `local_reflexive_addr`
/// records any server-reflexive mapping discovered on that same socket base without overclaiming
/// which candidate the remote peer originally paired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedPathInfo {
    pub local_addr: SocketAddr,
    pub remote_addr: SocketAddr,
    pub local_kind: IceCandidateKind,
    pub remote_kind: IceCandidateKind,
    pub local_reflexive_addr: Option<SocketAddr>,
    pub ip_family: IpFamily,
}
