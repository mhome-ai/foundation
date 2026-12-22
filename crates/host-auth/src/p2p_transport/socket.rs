//! Bounded `quinn::AsyncUdpSocket` bridge pinned to one exact nominated UDP `(local, remote)` tuple.
//!
//! Enforces:
//! - Strict egress tuple validation (`transmit.destination == peer_addr`) and positive QUIC
//!   fixed-bit check (`has_quic_fixed_bit` & `!is_rfc7983_stun`).
//! - Bounded outbound permits (`OUTBOUND_QUEUE_CAPACITY`) and bounded inbound queue
//!   (`INBOUND_QUEUE_CAPACITY`).
//! - Two-phase shutdown: bounded graceful draining of already-queued outbound datagrams (including
//!   Quinn's `CONNECTION_CLOSE` frames) followed by force-cancellation interrupting any stalled
//!   outbound `send_to`.
//! - Honest `may_fragment() == true` reporting because ordinary cross-platform UDP sockets do not
//!   guarantee DF enforcement; paired with disabled PMTUD and 1,200-byte fixed MTU in `quic.rs`.

use super::stun::{has_quic_fixed_bit, is_rfc7983_stun};
use bytes::Bytes;
use quinn::{
    udp::{RecvMeta, Transmit},
    AsyncUdpSocket, UdpPoller,
};
use std::{
    fmt,
    future::Future,
    io::{self, IoSliceMut},
    net::SocketAddr,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    net::UdpSocket,
    sync::{mpsc, watch, OwnedSemaphorePermit, Semaphore},
    task::JoinHandle,
};
use tokio_util::sync::{CancellationToken, PollSemaphore};

/// Maximum single UDP datagram payload bridged between ICE and QUIC.
pub const MAX_DATAGRAM_BYTES: usize = 16_384;
/// Bounded in-flight outbound datagram queue capacity per session.
pub const OUTBOUND_QUEUE_CAPACITY: usize = 256;
/// Bounded in-flight inbound datagram queue capacity per session.
pub const INBOUND_QUEUE_CAPACITY: usize = 256;
/// Default bounded drain duration for flushing queued outbound datagrams during graceful close.
pub const DEFAULT_OUTBOUND_DRAIN_TIMEOUT: Duration = Duration::from_millis(120);

/// Abstract outbound datagram sink (production uses `tokio::net::UdpSocket`; tests may inject
/// stalled or inspecting sinks to verify backpressure and forced shutdown).
pub(crate) trait OutboundDatagramSink: Send + Sync + 'static {
    fn send_datagram<'a>(
        &'a self,
        payload: &'a [u8],
        target: SocketAddr,
    ) -> Pin<Box<dyn Future<Output = io::Result<usize>> + Send + 'a>>;
}

impl OutboundDatagramSink for UdpSocket {
    fn send_datagram<'a>(
        &'a self,
        payload: &'a [u8],
        target: SocketAddr,
    ) -> Pin<Box<dyn Future<Output = io::Result<usize>> + Send + 'a>> {
        Box::pin(async move { self.send_to(payload, target).await })
    }
}

struct OutboundDatagram {
    payload: Bytes,
    _permit: OwnedSemaphorePermit,
}

/// Bridges one pinned `(local_addr, peer_addr)` UDP path into `quinn::Endpoint::new_with_abstract_socket`.
pub struct IceAbstractUdpSocket {
    local_addr: SocketAddr,
    peer_addr: SocketAddr,
    outbound_slots: Arc<Semaphore>,
    outbound_tx: Mutex<Option<mpsc::UnboundedSender<OutboundDatagram>>>,
    inbound_rx: Mutex<mpsc::Receiver<Bytes>>,
    inbound_drops: Arc<AtomicUsize>,
    accepting_writes: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    force_shutdown: CancellationToken,
    pump_done_rx: watch::Receiver<bool>,
    pump_handle: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for IceAbstractUdpSocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IceAbstractUdpSocket")
            .field("local_addr", &self.local_addr)
            .field("peer_addr", &self.peer_addr)
            .field("closed", &self.closed.load(Ordering::Relaxed))
            .field(
                "outbound_available",
                &self.outbound_slots.available_permits(),
            )
            .field("inbound_drops", &self.inbound_drops.load(Ordering::Relaxed))
            .finish()
    }
}

impl IceAbstractUdpSocket {
    /// Start the bounded outbound pump backed by a real pinned `tokio::net::UdpSocket` and attach
    /// the bounded inbound receiver fed exclusively by the ICE driver for `(local_addr, peer_addr)`.
    /// Cancelling `bridge_revoke` immediately revokes both inbound and outbound directions (`G1`).
    pub(crate) fn start_udp(
        udp_socket: Arc<UdpSocket>,
        local_addr: SocketAddr,
        peer_addr: SocketAddr,
        inbound_rx: mpsc::Receiver<Bytes>,
        inbound_drops: Arc<AtomicUsize>,
        bridge_revoke: CancellationToken,
    ) -> Arc<Self> {
        Self::start_with_sink(
            udp_socket,
            local_addr,
            peer_addr,
            inbound_rx,
            inbound_drops,
            OUTBOUND_QUEUE_CAPACITY,
            bridge_revoke,
        )
    }

    pub(crate) fn start_with_sink(
        sink: Arc<dyn OutboundDatagramSink>,
        local_addr: SocketAddr,
        peer_addr: SocketAddr,
        inbound_rx: mpsc::Receiver<Bytes>,
        inbound_drops: Arc<AtomicUsize>,
        outbound_capacity: usize,
        bridge_revoke: CancellationToken,
    ) -> Arc<Self> {
        let outbound_slots = Arc::new(Semaphore::new(outbound_capacity.max(1)));
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<OutboundDatagram>();
        let accepting_writes = Arc::new(AtomicBool::new(true));
        let closed = Arc::new(AtomicBool::new(false));
        let force_shutdown = bridge_revoke.child_token();
        let (pump_done_tx, pump_done_rx) = watch::channel(false);

        let pump_force = force_shutdown.clone();
        let pump_closed = closed.clone();
        let pump_accepting = accepting_writes.clone();
        let pump_slots = outbound_slots.clone();
        let pump_handle = tokio::spawn(async move {
            loop {
                let next = tokio::select! {
                    biased;
                    _ = pump_force.cancelled() => None,
                    item = outbound_rx.recv() => item,
                };
                let Some(datagram) = next else {
                    break;
                };
                // Interrupt even a stalled outbound send when forced retirement or driver bridge
                // revocation fires (`G1`).
                let send_res = tokio::select! {
                    biased;
                    _ = pump_force.cancelled() => break,
                    res = sink.send_datagram(&datagram.payload, peer_addr) => res,
                };
                drop(datagram._permit);
                if send_res.is_err() {
                    pump_force.cancel();
                    break;
                }
            }
            pump_accepting.store(false, Ordering::SeqCst);
            pump_closed.store(true, Ordering::SeqCst);
            pump_slots.close();
            let _ = pump_done_tx.send(true);
        });

        Arc::new(Self {
            local_addr,
            peer_addr,
            outbound_slots,
            outbound_tx: Mutex::new(Some(outbound_tx)),
            inbound_rx: Mutex::new(inbound_rx),
            inbound_drops,
            accepting_writes,
            closed,
            force_shutdown,
            pump_done_rx,
            pump_handle: Mutex::new(Some(pump_handle)),
        })
    }

    pub fn peer_addr(&self) -> SocketAddr {
        self.peer_addr
    }

    pub fn inbound_drops(&self) -> usize {
        self.inbound_drops.load(Ordering::Relaxed)
    }

    pub fn is_pump_finished(&self) -> bool {
        *self.pump_done_rx.borrow()
    }

    /// Graceful two-phase retirement:
    /// 1. Stop admitting new outbound datagrams and close the sender queue so the outbound pump
    ///    flushes already-queued packets (such as Quinn's `CONNECTION_CLOSE` frame).
    /// 2. Wait up to `drain_timeout` for the pump to complete; if it has not finished (e.g. due
    ///    to a stalled UDP send), trigger `force_shutdown` to interrupt the send immediately and
    ///    wait for pump exit.
    pub async fn drain_and_close(&self, drain_timeout: Duration) {
        self.accepting_writes.store(false, Ordering::SeqCst);
        self.closed.store(true, Ordering::SeqCst);
        self.outbound_slots.close();
        if let Ok(mut tx) = self.outbound_tx.lock() {
            tx.take();
        }

        let mut done_rx = self.pump_done_rx.clone();
        if !*done_rx.borrow() {
            let drained = tokio::time::timeout(drain_timeout, async {
                while !*done_rx.borrow() {
                    if done_rx.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await
            .is_ok();
            if !drained {
                self.force_shutdown.cancel();
            }
        }

        // Retain abort ownership across the await so cancelling `drain_and_close` never detaches
        // the outbound pump task (`B12`).
        struct PumpAbortGuard<'a> {
            force_shutdown: &'a CancellationToken,
            handle: Option<JoinHandle<()>>,
        }
        impl Drop for PumpAbortGuard<'_> {
            fn drop(&mut self) {
                if let Some(handle) = self.handle.take() {
                    self.force_shutdown.cancel();
                    handle.abort();
                }
            }
        }

        let mut guard = PumpAbortGuard {
            force_shutdown: &self.force_shutdown,
            handle: self
                .pump_handle
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take(),
        };
        if let Some(handle) = guard.handle.as_mut() {
            if tokio::time::timeout(Duration::from_millis(200), handle)
                .await
                .is_ok()
            {
                guard.handle = None;
            } else {
                self.force_shutdown.cancel();
                if let Some(h) = guard.handle.take() {
                    h.abort();
                    let _ = h.await;
                }
            }
        }
    }

    /// Non-blocking immediate force retirement safe to invoke from `Drop` without an active runtime.
    pub fn force_close(&self) {
        self.accepting_writes.store(false, Ordering::SeqCst);
        self.closed.store(true, Ordering::SeqCst);
        self.outbound_slots.close();
        self.force_shutdown.cancel();
        if let Ok(mut tx) = self.outbound_tx.lock() {
            tx.take();
        }
        if let Ok(mut handle) = self.pump_handle.lock() {
            if let Some(h) = handle.take() {
                h.abort();
            }
        }
    }
}

impl Drop for IceAbstractUdpSocket {
    fn drop(&mut self) {
        self.force_close();
    }
}

struct IceUdpPoller {
    poller: PollSemaphore,
    accepting_writes: Arc<AtomicBool>,
    force_shutdown: CancellationToken,
}

impl fmt::Debug for IceUdpPoller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IceUdpPoller")
            .field(
                "accepting_writes",
                &self.accepting_writes.load(Ordering::Relaxed),
            )
            .finish()
    }
}

impl UdpPoller for IceUdpPoller {
    fn poll_writable(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if !self.accepting_writes.load(Ordering::SeqCst) || self.force_shutdown.is_cancelled() {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ICE abstract UDP socket closed",
            )));
        }
        match self.poller.poll_acquire(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(permit)) => {
                drop(permit);
                Poll::Ready(Ok(()))
            }
            Poll::Ready(None) => Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ICE abstract UDP socket closed",
            ))),
        }
    }
}

impl AsyncUdpSocket for IceAbstractUdpSocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(IceUdpPoller {
            poller: PollSemaphore::new(self.outbound_slots.clone()),
            accepting_writes: self.accepting_writes.clone(),
            force_shutdown: self.force_shutdown.clone(),
        })
    }

    fn try_send(&self, transmit: &Transmit) -> io::Result<()> {
        if !self.accepting_writes.load(Ordering::SeqCst) || self.force_shutdown.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ICE abstract UDP socket closed",
            ));
        }
        if transmit.destination != self.peer_addr {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "QUIC egress destination does not match pinned nominated ICE peer",
            ));
        }
        if transmit.contents.len() > MAX_DATAGRAM_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "QUIC datagram exceeds ICE abstract UDP socket maximum",
            ));
        }
        // Defense in depth: only forward QUIC packets with fixed bit set and disjoint from STUN.
        if !has_quic_fixed_bit(transmit.contents) || is_rfc7983_stun(transmit.contents) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "outbound QUIC datagram violates RFC 7983 fixed-bit demux invariant",
            ));
        }
        let permit = match self.outbound_slots.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(tokio::sync::TryAcquireError::NoPermits) => {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            Err(tokio::sync::TryAcquireError::Closed) => {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "ICE abstract UDP socket closed",
                ));
            }
        };
        let tx_guard = self
            .outbound_tx
            .lock()
            .map_err(|_| io::Error::other("ICE outbound queue poisoned"))?;
        let Some(tx) = tx_guard.as_ref() else {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ICE outbound pump closed",
            ));
        };
        tx.send(OutboundDatagram {
            payload: Bytes::copy_from_slice(transmit.contents),
            _permit: permit,
        })
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "ICE outbound pump stopped"))
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        // Check closure/revocation BEFORE polling `inbound_rx` (including sender-only closure via
        // `rx.is_closed()`) so already-buffered inbound packets are never delivered after bridge
        // retirement or abrupt driver drop (`G1`).
        if self.closed.load(Ordering::SeqCst) || self.force_shutdown.is_cancelled() {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "ICE abstract UDP socket closed",
            )));
        }
        if bufs.is_empty() || meta.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let mut rx = self
            .inbound_rx
            .lock()
            .map_err(|_| io::Error::other("ICE inbound queue poisoned"))?;
        if rx.is_closed() {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "ICE inbound path closed",
            )));
        }
        match rx.poll_recv(cx) {
            Poll::Pending => {
                if self.closed.load(Ordering::SeqCst)
                    || self.force_shutdown.is_cancelled()
                    || rx.is_closed()
                {
                    Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::ConnectionAborted,
                        "ICE abstract UDP socket closed",
                    )))
                } else {
                    Poll::Pending
                }
            }
            Poll::Ready(None) => Poll::Ready(Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "ICE inbound path closed",
            ))),
            Poll::Ready(Some(packet)) => {
                if self.closed.load(Ordering::SeqCst)
                    || self.force_shutdown.is_cancelled()
                    || rx.is_closed()
                {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::ConnectionAborted,
                        "ICE abstract UDP socket closed",
                    )));
                }
                if packet.len() > bufs[0].len() {
                    self.inbound_drops.fetch_add(1, Ordering::Relaxed);
                    cx.waker().wake_by_ref();
                    return Poll::Pending;
                }
                let len = packet.len();
                bufs[0][..len].copy_from_slice(&packet);
                meta[0] = RecvMeta {
                    addr: self.peer_addr,
                    len,
                    stride: len,
                    ecn: None,
                    dst_ip: Some(self.local_addr.ip()),
                };
                Poll::Ready(Ok(1))
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.local_addr)
    }

    fn max_transmit_segments(&self) -> usize {
        1
    }

    fn max_receive_segments(&self) -> usize {
        1
    }

    fn may_fragment(&self) -> bool {
        // Ordinary cross-platform UDP sockets do not guarantee DF enforcement.
        // Report honestly so Quinn never runs PMTUD on top of this bridge.
        true
    }
}
