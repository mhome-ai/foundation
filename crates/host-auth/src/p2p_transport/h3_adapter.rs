//! First-party thin `h3::quic` adapter directly over `quinn 0.11.12`.
//!
//! Replaces `h3-quinn 0.0.12` to guarantee deterministic stream lifecycle & cancellation:
//! 1. `RecvStream::poll_data` reads via `quinn::RecvStream::poll_read` without moving the stream
//!    into an internal boxed future, so `stop_sending(code)` invokes `quinn::RecvStream::stop()`
//!    synchronously even during a pending read (avoiding `hyperium/h3` #361 code-0 fallback).
//! 2. Client and server bidirectional streams arm `cancel_on_drop = H3_REQUEST_CANCELLED` right at
//!    stream open/accept so dropping `h3::client::SendRequest::send_request()` mid-HEADERS write or
//!    dropping an unresolved server `RequestResolver` emits `RESET_STREAM(0x10c)` +
//!    `STOP_SENDING(0x10c)` rather than `STOP_SENDING(0)` / accidental `FIN`.
//! 3. Server bidirectional streams register `quinn::SendStream::stopped()` watchers inside a bounded
//!    session-owned `ServerStreamRegistry`; excess streams beyond capacity are rejected explicitly
//!    with `H3_REQUEST_REJECTED` right in `poll_accept_bidi` (never admitted watcher-less, and
//!    already-cancelled entries are never evicted before `take`).
//! 4. Peer HTTP/3 `SETTINGS` validation uses `h3::ConnectionState::settings()` (`Cow::Borrowed`)
//!    directly in `http3.rs` so `http3_init_timeout` genuinely waits for validated settings rather
//!    than raw control-stream bytes or mid-decode budget yields.

use bytes::{Buf, Bytes, BytesMut};
use h3::{
    error::Code,
    quic::{self, ConnectionErrorIncoming, StreamErrorIncoming, StreamId, WriteBuf},
};
use quinn::{ReadError, VarInt, WriteError};
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    task::{self, ready, Poll},
};
use tokio::{sync::Notify, task::JoinHandle};
use tokio_util::sync::CancellationToken;

const RECV_CHUNK_CAPACITY: usize = 16 * 1024;
pub(crate) const NO_STOP_CODE: u64 = u64::MAX;

type BoxFutureSync<T> = Pin<Box<dyn Future<Output = T> + Send + Sync + 'static>>;
type AcceptBiOutput = (
    quinn::Connection,
    Result<(quinn::SendStream, quinn::RecvStream), quinn::ConnectionError>,
);
type AcceptUniOutput = (
    quinn::Connection,
    Result<quinn::RecvStream, quinn::ConnectionError>,
);
type OpenBiOutput = Result<(quinn::SendStream, quinn::RecvStream), quinn::ConnectionError>;
type OpenUniOutput = Result<quinn::SendStream, quinn::ConnectionError>;

/// Authoritative HTTP/3 peer `SETTINGS` readiness signal (`G3`).
/// Marked validated ONLY when `h3::ConnectionState::settings()` transitions from `Cow::Owned`
/// (defaults) to `Cow::Borrowed` (peer `SETTINGS` decoded, validated, and installed into `h3`).
pub(crate) struct PeerControlSignal {
    validated: AtomicBool,
    notify: Notify,
}

impl PeerControlSignal {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            validated: AtomicBool::new(false),
            notify: Notify::new(),
        })
    }

    pub(crate) fn is_validated(&self) -> bool {
        self.validated.load(Ordering::SeqCst)
    }

    pub(crate) fn mark_validated(&self) {
        if !self.validated.swap(true, Ordering::SeqCst) {
            self.notify.notify_waiters();
        }
    }

    pub(crate) async fn wait_validated(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_validated() {
                return;
            }
            notified.await;
        }
    }
}

/// Per-stream server cancellation state observed directly from `quinn::SendStream::stopped()`.
pub(crate) struct ServerStreamWatch {
    pub(crate) cancel: CancellationToken,
    pub(crate) stop_code: Arc<AtomicU64>,
    watcher: Option<JoinHandle<()>>,
}

impl Drop for ServerStreamWatch {
    fn drop(&mut self) {
        if let Some(handle) = self.watcher.take() {
            handle.abort();
        }
    }
}

/// Bounded session-owned registry transferring `quinn::SendStream::stopped()` watchers from
/// `poll_accept_bidi` to resolved HTTP/3 request handlers.
///
/// Entries are never evicted before `take()` or `StreamRegistryToken::drop` so an already-cancelled
/// stream waiting for admission always retains its exact cancellation state.
pub(crate) struct ServerStreamRegistry {
    conn_cancel: CancellationToken,
    max_entries: usize,
    entries: Mutex<HashMap<StreamId, ServerStreamWatch>>,
}

impl ServerStreamRegistry {
    pub(crate) fn new(conn_cancel: CancellationToken, max_entries: usize) -> Arc<Self> {
        Arc::new(Self {
            conn_cancel,
            max_entries: max_entries.max(1),
            entries: Mutex::new(HashMap::new()),
        })
    }

    fn register(self: &Arc<Self>, send: &quinn::SendStream) -> Option<StreamRegistryToken> {
        let Ok(stream_id) = StreamId::try_from(u64::from(send.id())) else {
            return None;
        };
        let mut guard = match self.entries.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        // Never evict already-cancelled pending entries; reject excess admission explicitly in
        // `poll_accept_bidi` so every admitted stream retains its original watcher state (`B1`).
        if guard.len() >= self.max_entries {
            return None;
        }
        let cancel = self.conn_cancel.child_token();
        let stop_code = Arc::new(AtomicU64::new(NO_STOP_CODE));
        let stopped_fut = send.stopped();
        let watch_cancel = cancel.clone();
        let watch_code = stop_code.clone();
        let watcher = tokio::spawn(async move {
            match stopped_fut.await {
                Ok(Some(code)) => {
                    watch_code.store(code.into_inner(), Ordering::SeqCst);
                    watch_cancel.cancel();
                }
                Ok(None) => {
                    // Peer acknowledged normal stream FIN; leave handler running/finished normally.
                }
                Err(_) => {
                    // Connection lost while stream was open.
                    watch_cancel.cancel();
                }
            }
        });
        guard.insert(
            stream_id,
            ServerStreamWatch {
                cancel,
                stop_code,
                watcher: Some(watcher),
            },
        );
        Some(StreamRegistryToken {
            registry: Arc::downgrade(self),
            stream_id,
        })
    }

    pub(crate) fn remove(&self, stream_id: StreamId) {
        let mut guard = match self.entries.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.remove(&stream_id);
    }

    pub(crate) fn take(&self, stream_id: StreamId) -> Option<ServerStreamWatch> {
        let mut guard = match self.entries.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.remove(&stream_id)
    }

    pub(crate) fn clear(&self) {
        let mut guard = match self.entries.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(|p| p.into_inner()).len()
    }
}

impl Drop for ServerStreamRegistry {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Drop guard attached to accepted server bidi streams so if `RequestResolver` fails, times out,
/// or is dropped before `take(stream_id)`, its registry entry and watcher are reclaimed immediately.
pub(crate) struct StreamRegistryToken {
    registry: Weak<ServerStreamRegistry>,
    stream_id: StreamId,
}

impl Drop for StreamRegistryToken {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            registry.remove(self.stream_id);
        }
    }
}

fn spawn_accept_bi(conn: quinn::Connection) -> BoxFutureSync<AcceptBiOutput> {
    Box::pin(async move {
        let res = conn.accept_bi().await;
        (conn, res)
    })
}

fn spawn_accept_uni(conn: quinn::Connection) -> BoxFutureSync<AcceptUniOutput> {
    Box::pin(async move {
        let res = conn.accept_uni().await;
        (conn, res)
    })
}

fn spawn_open_bi(conn: quinn::Connection) -> BoxFutureSync<OpenBiOutput> {
    Box::pin(async move { conn.open_bi().await })
}

fn spawn_open_uni(conn: quinn::Connection) -> BoxFutureSync<OpenUniOutput> {
    Box::pin(async move { conn.open_uni().await })
}

/// First-party `h3::quic::Connection` directly backed by `quinn::Connection`.
pub(crate) struct QuinnH3Connection {
    conn: quinn::Connection,
    incoming_bi: BoxFutureSync<AcceptBiOutput>,
    incoming_uni: BoxFutureSync<AcceptUniOutput>,
    opening_bi: Option<BoxFutureSync<OpenBiOutput>>,
    opening_uni: Option<BoxFutureSync<OpenUniOutput>>,
    server_registry: Option<Arc<ServerStreamRegistry>>,
    #[cfg(test)]
    uni_chunk_cap: usize,
}

impl QuinnH3Connection {
    pub(crate) fn new_client(conn: quinn::Connection) -> Self {
        Self::new_inner(conn, None)
    }

    pub(crate) fn new_server(conn: quinn::Connection, registry: Arc<ServerStreamRegistry>) -> Self {
        Self::new_inner(conn, Some(registry))
    }

    #[cfg(test)]
    pub(crate) fn with_uni_chunk_cap(mut self, cap: usize) -> Self {
        self.uni_chunk_cap = cap.max(1);
        self
    }

    fn new_inner(
        conn: quinn::Connection,
        server_registry: Option<Arc<ServerStreamRegistry>>,
    ) -> Self {
        Self {
            incoming_bi: spawn_accept_bi(conn.clone()),
            incoming_uni: spawn_accept_uni(conn.clone()),
            conn,
            opening_bi: None,
            opening_uni: None,
            server_registry,
            #[cfg(test)]
            uni_chunk_cap: RECV_CHUNK_CAPACITY,
        }
    }
}

impl<B> quic::Connection<B> for QuinnH3Connection
where
    B: Buf,
{
    type RecvStream = QuinnH3RecvStream;
    type OpenStreams = QuinnH3OpenStreams;

    fn poll_accept_recv(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Self::RecvStream, ConnectionErrorIncoming>> {
        let (conn, res) = ready!(self.incoming_uni.as_mut().poll(cx));
        self.incoming_uni = spawn_accept_uni(conn);
        let recv = res.map_err(convert_connection_error)?;
        #[cfg(test)]
        let chunk_cap = self.uni_chunk_cap;
        #[cfg(not(test))]
        let chunk_cap = RECV_CHUNK_CAPACITY;
        Poll::Ready(Ok(QuinnH3RecvStream::new_uni(recv, chunk_cap)))
    }

    fn poll_accept_bidi(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Self::BidiStream, ConnectionErrorIncoming>> {
        loop {
            let (conn, res) = ready!(self.incoming_bi.as_mut().poll(cx));
            self.incoming_bi = spawn_accept_bi(conn);
            let (mut send, mut recv) = res.map_err(convert_connection_error)?;
            let registry_token = if let Some(registry) = self.server_registry.as_ref() {
                match registry.register(&send) {
                    Some(token) => Some(token),
                    None => {
                        // Registry capacity reached: explicitly reject excess stream instead of
                        // admitting a stream without `SendStream::stopped()` cancellation tracking.
                        let code = VarInt::from_u64(Code::H3_REQUEST_REJECTED.value())
                            .unwrap_or(VarInt::MAX);
                        let _ = send.reset(code);
                        let _ = recv.stop(code);
                        continue;
                    }
                }
            } else {
                None
            };
            let cancel_code = Some(Code::H3_REQUEST_CANCELLED.value());
            return Poll::Ready(Ok(QuinnH3BidiStream {
                send: QuinnH3SendStream::new_bidi(send, registry_token, cancel_code),
                recv: QuinnH3RecvStream::new_bidi(recv, cancel_code),
            }));
        }
    }

    fn opener(&self) -> Self::OpenStreams {
        QuinnH3OpenStreams {
            conn: self.conn.clone(),
            opening_bi: None,
            opening_uni: None,
        }
    }
}

impl<B> quic::OpenStreams<B> for QuinnH3Connection
where
    B: Buf,
{
    type BidiStream = QuinnH3BidiStream<B>;
    type SendStream = QuinnH3SendStream<B>;

    fn poll_open_bidi(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Self::BidiStream, StreamErrorIncoming>> {
        let fut = self
            .opening_bi
            .get_or_insert_with(|| spawn_open_bi(self.conn.clone()));
        let res = ready!(fut.as_mut().poll(cx));
        self.opening_bi = None;
        let (send, recv) = res.map_err(connection_error_to_stream_error)?;
        // Arm `H3_REQUEST_CANCELLED` immediately at bidi stream creation (`B2`) so dropping
        // `send_request()` mid-HEADERS write emits `RESET_STREAM(0x10c)` + `STOP_SENDING(0x10c)`.
        let cancel_code = Some(Code::H3_REQUEST_CANCELLED.value());
        Poll::Ready(Ok(QuinnH3BidiStream {
            send: QuinnH3SendStream::new_bidi(send, None, cancel_code),
            recv: QuinnH3RecvStream::new_bidi(recv, cancel_code),
        }))
    }

    fn poll_open_send(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Self::SendStream, StreamErrorIncoming>> {
        let fut = self
            .opening_uni
            .get_or_insert_with(|| spawn_open_uni(self.conn.clone()));
        let res = ready!(fut.as_mut().poll(cx));
        self.opening_uni = None;
        let send = res.map_err(connection_error_to_stream_error)?;
        Poll::Ready(Ok(QuinnH3SendStream::new(send)))
    }

    fn close(&mut self, code: Code, reason: &[u8]) {
        self.conn.close(
            VarInt::from_u64(code.value()).unwrap_or(VarInt::MAX),
            reason,
        );
    }
}

/// Cloneable stream opener with independent pending-open futures per clone.
pub(crate) struct QuinnH3OpenStreams {
    conn: quinn::Connection,
    opening_bi: Option<BoxFutureSync<OpenBiOutput>>,
    opening_uni: Option<BoxFutureSync<OpenUniOutput>>,
}

impl Clone for QuinnH3OpenStreams {
    fn clone(&self) -> Self {
        Self {
            conn: self.conn.clone(),
            opening_bi: None,
            opening_uni: None,
        }
    }
}

impl<B> quic::OpenStreams<B> for QuinnH3OpenStreams
where
    B: Buf,
{
    type BidiStream = QuinnH3BidiStream<B>;
    type SendStream = QuinnH3SendStream<B>;

    fn poll_open_bidi(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Self::BidiStream, StreamErrorIncoming>> {
        let fut = self
            .opening_bi
            .get_or_insert_with(|| spawn_open_bi(self.conn.clone()));
        let res = ready!(fut.as_mut().poll(cx));
        self.opening_bi = None;
        let (send, recv) = res.map_err(connection_error_to_stream_error)?;
        let cancel_code = Some(Code::H3_REQUEST_CANCELLED.value());
        Poll::Ready(Ok(QuinnH3BidiStream {
            send: QuinnH3SendStream::new_bidi(send, None, cancel_code),
            recv: QuinnH3RecvStream::new_bidi(recv, cancel_code),
        }))
    }

    fn poll_open_send(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Self::SendStream, StreamErrorIncoming>> {
        let fut = self
            .opening_uni
            .get_or_insert_with(|| spawn_open_uni(self.conn.clone()));
        let res = ready!(fut.as_mut().poll(cx));
        self.opening_uni = None;
        let send = res.map_err(connection_error_to_stream_error)?;
        Poll::Ready(Ok(QuinnH3SendStream::new(send)))
    }

    fn close(&mut self, code: Code, reason: &[u8]) {
        self.conn.close(
            VarInt::from_u64(code.value()).unwrap_or(VarInt::MAX),
            reason,
        );
    }
}

/// Receive stream that never relinquishes ownership of `quinn::RecvStream` during pending reads,
/// guaranteeing synchronous `STOP_SENDING(code)` delivery even when cancelled mid-read or dropped
/// before higher-level response wrappers exist.
pub(crate) struct QuinnH3RecvStream {
    stream: quinn::RecvStream,
    read_buf: BytesMut,
    chunk_cap: usize,
    id: StreamId,
    is_0rtt: bool,
    cancel_on_drop: Option<u64>,
}

impl QuinnH3RecvStream {
    #[cfg(test)]
    pub(crate) fn new(stream: quinn::RecvStream) -> Self {
        Self::new_uni(stream, RECV_CHUNK_CAPACITY)
    }

    fn new_uni(stream: quinn::RecvStream, chunk_cap: usize) -> Self {
        let chunk_cap = chunk_cap.max(1);
        let id = StreamId::try_from(u64::from(stream.id())).expect("valid quic stream id");
        let is_0rtt = stream.is_0rtt();
        Self {
            stream,
            read_buf: BytesMut::zeroed(chunk_cap),
            chunk_cap,
            id,
            is_0rtt,
            cancel_on_drop: None,
        }
    }

    fn new_bidi(stream: quinn::RecvStream, cancel_on_drop: Option<u64>) -> Self {
        let id = StreamId::try_from(u64::from(stream.id())).expect("valid quic stream id");
        let is_0rtt = stream.is_0rtt();
        Self {
            stream,
            read_buf: BytesMut::zeroed(RECV_CHUNK_CAPACITY),
            chunk_cap: RECV_CHUNK_CAPACITY,
            id,
            is_0rtt,
            cancel_on_drop,
        }
    }
}

impl Drop for QuinnH3RecvStream {
    fn drop(&mut self) {
        if let Some(code) = self.cancel_on_drop.take() {
            let var_code = VarInt::from_u64(code).unwrap_or(VarInt::MAX);
            let _ = self.stream.stop(var_code);
        }
    }
}

impl quic::RecvStream for QuinnH3RecvStream {
    type Buf = Bytes;

    fn poll_data(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Option<Self::Buf>, StreamErrorIncoming>> {
        if self.read_buf.len() < self.chunk_cap {
            self.read_buf.resize(self.chunk_cap, 0);
        }
        let limit = self.chunk_cap;
        let n = match ready!(self.stream.poll_read(cx, &mut self.read_buf[..limit])) {
            Ok(n) => n,
            Err(err) => {
                self.cancel_on_drop = None;
                return Poll::Ready(Err(convert_read_error_to_stream_error(err)));
            }
        };
        if n == 0 {
            self.cancel_on_drop = None;
            return Poll::Ready(Ok(None));
        }
        let bytes = self.read_buf.split_to(n).freeze();
        Poll::Ready(Ok(Some(bytes)))
    }

    fn stop_sending(&mut self, error_code: u64) {
        self.cancel_on_drop = None;
        let code = VarInt::from_u64(error_code).unwrap_or(VarInt::MAX);
        let _ = self.stream.stop(code);
    }

    fn recv_id(&self) -> StreamId {
        self.id
    }
}

impl quic::Is0rtt for QuinnH3RecvStream {
    fn is_0rtt(&self) -> bool {
        self.is_0rtt
    }
}

/// Send stream preserving single-buffer partial writes, flush-before-FIN, clean reset discard,
/// and drop-time `RESET_STREAM(H3_REQUEST_CANCELLED)` for unfinished bidi streams.
pub(crate) struct QuinnH3SendStream<B: Buf> {
    stream: quinn::SendStream,
    writing: Option<WriteBuf<B>>,
    _registry_token: Option<StreamRegistryToken>,
    cancel_on_drop: Option<u64>,
}

impl<B: Buf> QuinnH3SendStream<B> {
    pub(crate) fn new(stream: quinn::SendStream) -> Self {
        Self::new_bidi(stream, None, None)
    }

    fn new_bidi(
        stream: quinn::SendStream,
        registry_token: Option<StreamRegistryToken>,
        cancel_on_drop: Option<u64>,
    ) -> Self {
        Self {
            stream,
            writing: None,
            _registry_token: registry_token,
            cancel_on_drop,
        }
    }
}

impl<B: Buf> Drop for QuinnH3SendStream<B> {
    fn drop(&mut self) {
        if let Some(code) = self.cancel_on_drop.take() {
            self.writing = None;
            let var_code = VarInt::from_u64(code).unwrap_or(VarInt::MAX);
            let _ = self.stream.reset(var_code);
        }
    }
}

impl<B: Buf> quic::SendStream<B> for QuinnH3SendStream<B> {
    fn poll_ready(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<(), StreamErrorIncoming>> {
        if let Some(ref mut data) = self.writing {
            while data.has_remaining() {
                let written = ready!(Pin::new(&mut self.stream).poll_write(cx, data.chunk()))
                    .map_err(convert_write_error_to_stream_error)?;
                data.advance(written);
            }
        }
        self.writing = None;
        Poll::Ready(Ok(()))
    }

    fn send_data<T: Into<WriteBuf<B>>>(&mut self, data: T) -> Result<(), StreamErrorIncoming> {
        if self.writing.is_some() {
            return Err(StreamErrorIncoming::ConnectionErrorIncoming {
                connection_error: ConnectionErrorIncoming::InternalError(
                    "send_data called while previous WriteBuf is still pending".into(),
                ),
            });
        }
        self.writing = Some(data.into());
        Ok(())
    }

    fn poll_finish(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<(), StreamErrorIncoming>> {
        ready!(self.poll_ready(cx))?;
        self.cancel_on_drop = None;
        Poll::Ready(
            self.stream
                .finish()
                .map_err(|err| StreamErrorIncoming::Unknown(Box::new(err))),
        )
    }

    fn reset(&mut self, reset_code: u64) {
        self.writing = None;
        self.cancel_on_drop = None;
        let code = VarInt::from_u64(reset_code).unwrap_or(VarInt::MAX);
        let _ = self.stream.reset(code);
    }

    fn send_id(&self) -> StreamId {
        StreamId::try_from(u64::from(self.stream.id())).expect("valid quic stream id")
    }
}

impl<B: Buf> quic::SendStreamUnframed<B> for QuinnH3SendStream<B> {
    fn poll_send<D: Buf>(
        &mut self,
        cx: &mut task::Context<'_>,
        buf: &mut D,
    ) -> Poll<Result<usize, StreamErrorIncoming>> {
        if self.writing.is_some() {
            return Poll::Ready(Err(StreamErrorIncoming::ConnectionErrorIncoming {
                connection_error: ConnectionErrorIncoming::InternalError(
                    "poll_send called while framed WriteBuf is still pending".into(),
                ),
            }));
        }
        if !buf.has_remaining() {
            return Poll::Ready(Ok(0));
        }
        let written = ready!(Pin::new(&mut self.stream).poll_write(cx, buf.chunk()))
            .map_err(convert_write_error_to_stream_error)?;
        buf.advance(written);
        Poll::Ready(Ok(written))
    }
}

/// Bidirectional stream preserving identity, buffered writes, and cancellation across `split()`.
pub(crate) struct QuinnH3BidiStream<B: Buf> {
    pub(crate) send: QuinnH3SendStream<B>,
    pub(crate) recv: QuinnH3RecvStream,
}

impl<B: Buf> quic::SendStream<B> for QuinnH3BidiStream<B> {
    fn poll_ready(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<(), StreamErrorIncoming>> {
        self.send.poll_ready(cx)
    }

    fn send_data<T: Into<WriteBuf<B>>>(&mut self, data: T) -> Result<(), StreamErrorIncoming> {
        self.send.send_data(data)
    }

    fn poll_finish(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<(), StreamErrorIncoming>> {
        self.send.poll_finish(cx)
    }

    fn reset(&mut self, reset_code: u64) {
        self.send.reset(reset_code);
    }

    fn send_id(&self) -> StreamId {
        self.send.send_id()
    }
}

impl<B: Buf> quic::SendStreamUnframed<B> for QuinnH3BidiStream<B> {
    fn poll_send<D: Buf>(
        &mut self,
        cx: &mut task::Context<'_>,
        buf: &mut D,
    ) -> Poll<Result<usize, StreamErrorIncoming>> {
        self.send.poll_send(cx, buf)
    }
}

impl<B: Buf> quic::RecvStream for QuinnH3BidiStream<B> {
    type Buf = Bytes;

    fn poll_data(
        &mut self,
        cx: &mut task::Context<'_>,
    ) -> Poll<Result<Option<Self::Buf>, StreamErrorIncoming>> {
        self.recv.poll_data(cx)
    }

    fn stop_sending(&mut self, error_code: u64) {
        self.recv.stop_sending(error_code);
    }

    fn recv_id(&self) -> StreamId {
        self.recv.recv_id()
    }
}

impl<B: Buf> quic::BidiStream<B> for QuinnH3BidiStream<B> {
    type SendStream = QuinnH3SendStream<B>;
    type RecvStream = QuinnH3RecvStream;

    fn split(self) -> (Self::SendStream, Self::RecvStream) {
        (self.send, self.recv)
    }
}

impl<B: Buf> quic::Is0rtt for QuinnH3BidiStream<B> {
    fn is_0rtt(&self) -> bool {
        self.recv.is_0rtt()
    }
}

pub(crate) fn convert_connection_error(err: quinn::ConnectionError) -> ConnectionErrorIncoming {
    match err {
        quinn::ConnectionError::ApplicationClosed(frame) => {
            ConnectionErrorIncoming::ApplicationClose {
                error_code: frame.error_code.into_inner(),
            }
        }
        quinn::ConnectionError::ConnectionClosed(frame) => {
            ConnectionErrorIncoming::ConnectionClosed {
                error_code: u64::from(frame.error_code),
            }
        }
        quinn::ConnectionError::TimedOut => ConnectionErrorIncoming::Timeout,
        other @ quinn::ConnectionError::VersionMismatch
        | other @ quinn::ConnectionError::Reset
        | other @ quinn::ConnectionError::LocallyClosed
        | other @ quinn::ConnectionError::CidsExhausted
        | other @ quinn::ConnectionError::TransportError(_) => {
            ConnectionErrorIncoming::Undefined(Arc::new(other))
        }
    }
}

fn connection_error_to_stream_error(err: quinn::ConnectionError) -> StreamErrorIncoming {
    StreamErrorIncoming::ConnectionErrorIncoming {
        connection_error: convert_connection_error(err),
    }
}

fn convert_read_error_to_stream_error(err: ReadError) -> StreamErrorIncoming {
    match err {
        ReadError::Reset(code) => StreamErrorIncoming::StreamTerminated {
            error_code: code.into_inner(),
        },
        ReadError::ConnectionLost(conn_err) => StreamErrorIncoming::ConnectionErrorIncoming {
            connection_error: convert_connection_error(conn_err),
        },
        other @ ReadError::ClosedStream
        | other @ ReadError::IllegalOrderedRead
        | other @ ReadError::ZeroRttRejected => StreamErrorIncoming::Unknown(Box::new(other)),
    }
}

fn convert_write_error_to_stream_error(err: WriteError) -> StreamErrorIncoming {
    match err {
        WriteError::Stopped(code) => StreamErrorIncoming::StreamTerminated {
            error_code: code.into_inner(),
        },
        WriteError::ConnectionLost(conn_err) => StreamErrorIncoming::ConnectionErrorIncoming {
            connection_error: convert_connection_error(conn_err),
        },
        other @ WriteError::ClosedStream | other @ WriteError::ZeroRttRejected => {
            StreamErrorIncoming::Unknown(Box::new(other))
        }
    }
}
