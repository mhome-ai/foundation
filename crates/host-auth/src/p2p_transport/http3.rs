//! Standard HTTP/3 client and server transport over a pinned `P2pQuicSession`.
//!
//! Uses our first-party `h3_adapter` directly over `quinn 0.11.12` so:
//! - Client cancellation is armed immediately at QUIC bidi stream creation (covering dropped
//!   `send_request()` mid-HEADERS writes, pending response headers, and mid-read body reads) and
//!   synchronously delivers `STOP_SENDING(H3_REQUEST_CANCELLED / 0x10c)`.
//! - Server handlers observe BOTH send-side `quinn::SendStream::stopped()` AND receive-side
//!   `RESET_STREAM` independently while awaiting stalled upstream I/O, while normal request FIN
//!   leaves handlers running; excess streams beyond registry capacity are explicitly rejected with
//!   `H3_REQUEST_REJECTED` (never admitted watcher-less).
//! - `P2pHttp3Client::request(&self, ...)` clones the underlying `SendRequest` so concurrent
//!   requests never serialize behind slow response headers.
//! - Independent deadlines govern HTTP/3 peer `SETTINGS` readiness (`http3_init_timeout`),
//!   header resolution (`http3_header_timeout`), and server drain (`http3_shutdown_timeout`).
//! - All auxiliary background tasks use abort-on-drop ownership and never detach on timeout/panic;
//!   abnormal peer closure, local HTTP/3 protocol failures, and handler panics always surface `Err`.

use super::{
    h3_adapter::{
        PeerControlSignal, QuinnH3BidiStream, QuinnH3Connection, QuinnH3OpenStreams,
        QuinnH3SendStream, ServerStreamRegistry,
    },
    quic::P2pQuicSession,
    P2pDiagnosticCode, P2pError, P2pTransportConfig,
};
use bytes::{Buf, Bytes, BytesMut};
use h3::{
    error::{Code, ConnectionError, StreamError},
    frame::FrameStream,
    stream::BufRecvStream,
    ConnectionState as _,
};
use http::{HeaderMap, Request, Response, StatusCode};
use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{oneshot, Semaphore};
use tokio_util::sync::CancellationToken;

/// Owns a spawned Tokio task and aborts it unconditionally on `Drop` so auxiliary watchers/drivers
/// can never outlive their owners across early returns, timeouts, or handler panics (`B12`).
struct AbortOnDropHandle<T>(Option<tokio::task::JoinHandle<T>>);

impl<T> AbortOnDropHandle<T> {
    fn new(handle: tokio::task::JoinHandle<T>) -> Self {
        Self(Some(handle))
    }

    async fn join_with_timeout(mut self, timeout: Duration) {
        // Keep handle owned in `self.0` across the await so dropping this future mid-close still
        // aborts the background task in `Drop` (`B12`).
        if let Some(handle) = self.0.as_mut() {
            if tokio::time::timeout(timeout, handle).await.is_ok() {
                self.0 = None;
                return;
            }
        }
        if let Some(handle) = self.0.take() {
            handle.abort();
            let _ = handle.await;
        }
    }
}

impl<T> Drop for AbortOnDropHandle<T> {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

/// Classify a raw `quinn::ConnectionError` from `connection.closed()` / `close_reason()`.
/// Returns `None` ONLY for verified clean peer closure (`H3_NO_ERROR` or QUIC `NO_ERROR`);
/// every abnormal closure (including unexpected `LocallyClosed` without caller shutdown) returns `Some`.
fn classify_quic_close_reason(context: &str, reason: &quinn::ConnectionError) -> Option<P2pError> {
    match reason {
        quinn::ConnectionError::ApplicationClosed(frame)
            if frame.error_code.into_inner() == Code::H3_NO_ERROR.value() =>
        {
            None
        }
        quinn::ConnectionError::ConnectionClosed(frame) if u64::from(frame.error_code) == 0 => None,
        quinn::ConnectionError::TimedOut => Some(P2pError::timeout(
            P2pDiagnosticCode::InsufficientThroughput,
            format!("{context}: QUIC connection timed out"),
        )),
        other => Some(P2pError::connection_lost(
            P2pDiagnosticCode::NoDirectPath,
            format!("{context}: {other}"),
        )),
    }
}

/// Classify an `h3::error::ConnectionError` using both `h3`'s `is_h3_no_error()` / `Local` variant
/// and the typed underlying `quinn::ConnectionError` close reason (zero string matching).
///
/// Local HTTP/3 protocol failures (`ConnectionError::Local`) close Quinn locally, causing
/// `quic_close_reason` to report `LocallyClosed`; checking `ConnectionError::Local` FIRST prevents
/// protocol failures from being misclassified as clean closure (`B9`).
fn classify_h3_connection_error(
    context: &str,
    err: &ConnectionError,
    quic_close_reason: Option<quinn::ConnectionError>,
) -> P2pError {
    if err.is_h3_no_error() {
        return P2pError::closed(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("{context}: closed cleanly ({err})"),
        );
    }
    if matches!(err, ConnectionError::Local { .. }) {
        return P2pError::protocol_error(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("{context}: {err}"),
        );
    }
    if let Some(reason) = quic_close_reason {
        return match classify_quic_close_reason(context, &reason) {
            None => P2pError::closed(
                P2pDiagnosticCode::TransportHandshakeFailed,
                format!("{context}: peer closed cleanly ({reason})"),
            ),
            Some(mut classified) => {
                classified.message = format!("{context}: {reason} ({err})");
                classified
            }
        };
    }
    P2pError::connection_lost(P2pDiagnosticCode::NoDirectPath, format!("{context}: {err}"))
}

/// Classify an `h3::error::StreamError` preserving cancellation, connection loss, header limits,
/// and clean closure without collapsing all causes into `SourceUnavailable`.
fn classify_h3_stream_error(
    context: &str,
    err: &StreamError,
    quic_close_reason: Option<quinn::ConnectionError>,
) -> P2pError {
    if err.is_h3_no_error() {
        return P2pError::closed(
            P2pDiagnosticCode::SourceUnavailable,
            format!("{context}: stream closed cleanly ({err})"),
        );
    }
    match err {
        StreamError::RemoteTerminate { code, .. } => {
            if *code == Code::H3_REQUEST_CANCELLED {
                P2pError::cancelled(
                    P2pDiagnosticCode::SourceUnavailable,
                    format!("{context}: cancelled by peer ({code})"),
                )
            } else {
                P2pError::protocol_error(
                    P2pDiagnosticCode::SourceUnavailable,
                    format!("{context}: stream terminated by peer ({code})"),
                )
            }
        }
        StreamError::HeaderTooBig {
            actual_size,
            max_size,
            ..
        } => P2pError::protocol_error(
            P2pDiagnosticCode::TransportHandshakeFailed,
            format!("{context}: HTTP/3 header section too large ({actual_size} > {max_size})"),
        ),
        StreamError::StreamError { .. } => P2pError::protocol_error(
            P2pDiagnosticCode::SourceUnavailable,
            format!("{context}: {err}"),
        ),
        _ => {
            if let Some(reason) = quic_close_reason {
                return match classify_quic_close_reason(context, &reason) {
                    None => P2pError::closed(
                        P2pDiagnosticCode::NoDirectPath,
                        format!("{context}: peer closed cleanly ({err})"),
                    ),
                    Some(mut classified) => {
                        classified.message = format!("{context}: {reason} ({err})");
                        classified
                    }
                };
            }
            P2pError::protocol_error(
                P2pDiagnosticCode::SourceUnavailable,
                format!("{context}: {err}"),
            )
        }
    }
}

/// RAII wrapper reinforcing `STOP_SENDING(H3_REQUEST_CANCELLED)` + `RESET_STREAM(H3_REQUEST_CANCELLED)`
/// across request finish and response header resolution (in addition to stream-creation arming
/// inside `QuinnH3BidiStream`).
struct ArmedClientStream {
    stream: Option<h3::client::RequestStream<QuinnH3BidiStream<Bytes>, Bytes>>,
}

impl ArmedClientStream {
    fn new(stream: h3::client::RequestStream<QuinnH3BidiStream<Bytes>, Bytes>) -> Self {
        Self {
            stream: Some(stream),
        }
    }

    fn as_mut(&mut self) -> &mut h3::client::RequestStream<QuinnH3BidiStream<Bytes>, Bytes> {
        self.stream.as_mut().expect("armed stream present")
    }

    fn into_inner(mut self) -> h3::client::RequestStream<QuinnH3BidiStream<Bytes>, Bytes> {
        self.stream.take().expect("armed stream present")
    }
}

impl Drop for ArmedClientStream {
    fn drop(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            stream.stop_sending(Code::H3_REQUEST_CANCELLED);
            stream.stop_stream(Code::H3_REQUEST_CANCELLED);
        }
    }
}

/// Active HTTP/3 client multiplexed over one pinned `P2pQuicSession`.
pub struct P2pHttp3Client {
    send_request: Option<h3::client::SendRequest<QuinnH3OpenStreams, Bytes>>,
    quic_conn: quinn::Connection,
    driver_error: Arc<Mutex<Option<P2pError>>>,
    driver_task: Option<AbortOnDropHandle<()>>,
    header_timeout: Duration,
    session: Option<P2pQuicSession>,
}

impl std::fmt::Debug for P2pHttp3Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("P2pHttp3Client")
            .field("open", &self.send_request.is_some())
            .finish()
    }
}

impl P2pHttp3Client {
    pub async fn connect(session: P2pQuicSession) -> Result<Self, P2pError> {
        Self::connect_with_config(session, &P2pTransportConfig::default()).await
    }

    pub async fn connect_with_config(
        session: P2pQuicSession,
        cfg: &P2pTransportConfig,
    ) -> Result<Self, P2pError> {
        Self::connect_inner(session, cfg, None).await
    }

    #[cfg(test)]
    pub(crate) async fn connect_with_config_and_uni_chunk_cap(
        session: P2pQuicSession,
        cfg: &P2pTransportConfig,
        uni_chunk_cap: usize,
    ) -> Result<Self, P2pError> {
        Self::connect_inner(session, cfg, Some(uni_chunk_cap)).await
    }

    async fn connect_inner(
        session: P2pQuicSession,
        cfg: &P2pTransportConfig,
        uni_chunk_cap: Option<usize>,
    ) -> Result<Self, P2pError> {
        let init_deadline = tokio::time::Instant::now() + cfg.http3_init_timeout;
        let quic_conn = session.connection().clone();
        let peer_control = PeerControlSignal::new();
        #[allow(unused_mut)]
        let mut h3_conn = QuinnH3Connection::new_client(quic_conn.clone());
        #[cfg(test)]
        if let Some(cap) = uni_chunk_cap {
            h3_conn = h3_conn.with_uni_chunk_cap(cap);
        }
        #[cfg(not(test))]
        let _ = uni_chunk_cap;
        let mut builder = h3::client::builder();
        builder.max_field_section_size(cfg.http3_max_field_section_size);
        let init_res = tokio::time::timeout_at(init_deadline, builder.build(h3_conn)).await;
        let (mut driver, send_request) = match init_res {
            Ok(Ok(pair)) => pair,
            Ok(Err(err)) => {
                let reason = quic_conn.close_reason();
                session.close().await;
                return Err(classify_h3_connection_error(
                    "HTTP/3 client initialization failed",
                    &err,
                    reason,
                ));
            }
            Err(_) => {
                session.close().await;
                return Err(P2pError::timeout(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    format!(
                        "HTTP/3 client initialization timed out after {}ms",
                        cfg.http3_init_timeout.as_millis()
                    ),
                ));
            }
        };

        let driver_error = Arc::new(Mutex::new(None));
        let err_slot = driver_error.clone();
        let driver_conn = quic_conn.clone();
        let driver_peer_control = peer_control.clone();
        let (driver_exit_tx, driver_exit_rx) = oneshot::channel::<()>();
        let driver_task = AbortOnDropHandle::new(tokio::spawn(async move {
            let err = std::future::poll_fn(|cx| {
                let poll = driver.poll_close(cx);
                // Publish readiness ONLY when `h3` itself has decoded, validated, and installed
                // the peer's `SETTINGS` frame (`Cow::Borrowed`), never on raw bytes or mid-decode
                // frame-budget yields (`G3`).
                if poll.is_pending() && matches!(driver.settings(), std::borrow::Cow::Borrowed(_)) {
                    driver_peer_control.mark_validated();
                }
                poll
            })
            .await;
            if !err.is_h3_no_error() {
                if let Ok(mut guard) = err_slot.lock() {
                    *guard = Some(classify_h3_connection_error(
                        "HTTP/3 client connection driver closed with error",
                        &err,
                        driver_conn.close_reason(),
                    ));
                }
            }
            let _ = driver_exit_tx.send(());
        }));

        // `h3::client::builder().build()` returns after opening local control streams with
        // `got_peer_settings = false`. Wait within `http3_init_timeout` for `h3` to actually
        // validate and apply the peer's HTTP/3 Control Stream + SETTINGS frame (`G3`).
        let peer_wait = tokio::time::timeout_at(init_deadline, async {
            tokio::select! {
                _ = peer_control.wait_validated() => Ok(()),
                _ = driver_exit_rx => Err(()),
            }
        })
        .await;

        match peer_wait {
            Ok(Ok(())) => {}
            Ok(Err(())) => {
                drop(send_request);
                drop(driver_task);
                let err = driver_error
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .unwrap_or_else(|| {
                        P2pError::connection_lost(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            "HTTP/3 peer closed before completing SETTINGS exchange",
                        )
                    });
                session.close().await;
                return Err(err);
            }
            Err(_) => {
                drop(send_request);
                drop(driver_task);
                session.close().await;
                return Err(P2pError::timeout(
                    P2pDiagnosticCode::TransportHandshakeFailed,
                    format!(
                        "HTTP/3 peer SETTINGS readiness timed out after {}ms",
                        cfg.http3_init_timeout.as_millis()
                    ),
                ));
            }
        }

        Ok(Self {
            send_request: Some(send_request),
            quic_conn,
            driver_error,
            driver_task: Some(driver_task),
            header_timeout: cfg.http3_header_timeout,
            session: Some(session),
        })
    }

    /// Issue a header-only HTTP/3 request (`GET` / `HEAD`) concurrently without blocking sibling
    /// requests on the same connection (`&self`, cloning the underlying `SendRequest`).
    pub async fn request(&self, req: Request<()>) -> Result<P2pHttp3Response, P2pError> {
        self.request_with_timeout(req, self.header_timeout).await
    }

    pub async fn request_with_timeout(
        &self,
        req: Request<()>,
        header_timeout: Duration,
    ) -> Result<P2pHttp3Response, P2pError> {
        let mut send_request = self.send_request.as_ref().cloned().ok_or_else(|| {
            P2pError::closed(
                P2pDiagnosticCode::NoDirectPath,
                "HTTP/3 client already closed",
            )
        })?;

        let deadline = tokio::time::Instant::now() + header_timeout;
        let stream = match tokio::time::timeout_at(deadline, send_request.send_request(req)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(err)) => {
                return Err(self.enrich_with_driver_error(classify_h3_stream_error(
                    "HTTP/3 send_request failed",
                    &err,
                    self.quic_conn.close_reason(),
                )));
            }
            Err(_) => {
                return Err(P2pError::timeout(
                    P2pDiagnosticCode::InsufficientThroughput,
                    format!(
                        "HTTP/3 stream open timed out after {}ms",
                        header_timeout.as_millis()
                    ),
                ));
            }
        };

        let mut armed = ArmedClientStream::new(stream);
        match tokio::time::timeout_at(deadline, armed.as_mut().finish()).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                return Err(self.enrich_with_driver_error(classify_h3_stream_error(
                    "HTTP/3 request finish failed",
                    &err,
                    self.quic_conn.close_reason(),
                )));
            }
            Err(_) => {
                return Err(P2pError::timeout(
                    P2pDiagnosticCode::InsufficientThroughput,
                    format!(
                        "HTTP/3 request finish timed out after {}ms",
                        header_timeout.as_millis()
                    ),
                ));
            }
        }

        let head = match tokio::time::timeout_at(deadline, armed.as_mut().recv_response()).await {
            Ok(Ok(head)) => head,
            Ok(Err(err)) => {
                return Err(self.enrich_with_driver_error(classify_h3_stream_error(
                    "HTTP/3 recv_response failed",
                    &err,
                    self.quic_conn.close_reason(),
                )));
            }
            Err(_) => {
                return Err(P2pError::timeout(
                    P2pDiagnosticCode::InsufficientThroughput,
                    format!(
                        "HTTP/3 response headers timed out after {}ms",
                        header_timeout.as_millis()
                    ),
                ));
            }
        };

        Ok(P2pHttp3Response {
            head,
            stream: armed.into_inner(),
            quic_conn: self.quic_conn.clone(),
            finished: false,
            driver_error: self.driver_error.clone(),
        })
    }

    fn enrich_with_driver_error(&self, fallback: P2pError) -> P2pError {
        if let Ok(guard) = self.driver_error.lock() {
            if let Some(driver_err) = guard.as_ref() {
                if matches!(
                    fallback.kind,
                    super::P2pErrorKind::ProtocolError | super::P2pErrorKind::SourceFailure
                ) {
                    return driver_err.clone();
                }
            }
        }
        fallback
    }

    pub fn last_driver_error(&self) -> Option<P2pError> {
        self.driver_error
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    pub fn session(&self) -> Option<&P2pQuicSession> {
        self.session.as_ref()
    }

    pub async fn close(mut self) {
        self.send_request.take();
        if let Some(session) = self.session.take() {
            session
                .close_with_code(Code::H3_NO_ERROR.value(), b"h3_client_closed")
                .await;
        }
        if let Some(driver_task) = self.driver_task.take() {
            driver_task
                .join_with_timeout(Duration::from_millis(250))
                .await;
        }
    }
}

impl Drop for P2pHttp3Client {
    fn drop(&mut self) {
        self.send_request.take();
        self.driver_task.take();
    }
}

/// Streaming HTTP/3 client response. Dropping or cancelling before EOF immediately transmits
/// `STOP_SENDING(H3_REQUEST_CANCELLED / 0x10c)` even across pending reads.
pub struct P2pHttp3Response {
    head: Response<()>,
    stream: h3::client::RequestStream<QuinnH3BidiStream<Bytes>, Bytes>,
    quic_conn: quinn::Connection,
    finished: bool,
    driver_error: Arc<Mutex<Option<P2pError>>>,
}

impl P2pHttp3Response {
    pub fn status(&self) -> StatusCode {
        self.head.status()
    }

    pub fn headers(&self) -> &HeaderMap {
        self.head.headers()
    }

    pub async fn next_chunk(&mut self) -> Result<Option<Bytes>, P2pError> {
        if self.finished {
            return Ok(None);
        }
        match self.stream.recv_data().await {
            Ok(Some(mut buf)) => {
                let bytes = buf.copy_to_bytes(buf.remaining());
                Ok(Some(bytes))
            }
            Ok(None) => {
                self.finished = true;
                Ok(None)
            }
            Err(err) => {
                self.finished = true;
                let mapped = classify_h3_stream_error(
                    "HTTP/3 response stream read failed",
                    &err,
                    self.quic_conn.close_reason(),
                );
                if let Ok(guard) = self.driver_error.lock() {
                    if let Some(driver_err) = guard.as_ref() {
                        if matches!(mapped.kind, super::P2pErrorKind::ProtocolError) {
                            return Err(driver_err.clone());
                        }
                    }
                }
                Err(mapped)
            }
        }
    }

    pub async fn collect_bytes(mut self, max_bytes: usize) -> Result<Bytes, P2pError> {
        let mut out = BytesMut::new();
        while let Some(chunk) = self.next_chunk().await? {
            if out.len().saturating_add(chunk.len()) > max_bytes {
                self.cancel();
                return Err(P2pError::protocol_error(
                    P2pDiagnosticCode::SourceUnavailable,
                    format!("HTTP/3 response exceeded max_bytes={max_bytes}"),
                ));
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out.freeze())
    }

    /// Explicitly abort the response stream without affecting sibling streams on this connection.
    pub fn cancel(&mut self) {
        if !self.finished {
            self.finished = true;
            self.stream.stop_sending(Code::H3_REQUEST_CANCELLED);
        }
    }
}

impl Drop for P2pHttp3Response {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Server-side HTTP/3 response writer bound to a per-stream `CancellationToken` wired to both
/// `quinn::SendStream::stopped()` and receive-side `RESET_STREAM` observation.
pub struct P2pHttp3ResponseWriter {
    stream: h3::server::RequestStream<QuinnH3SendStream<Bytes>, Bytes>,
    quic_conn: quinn::Connection,
    cancel: CancellationToken,
    observed_stop_code: Arc<std::sync::atomic::AtomicU64>,
    finished: bool,
}

impl P2pHttp3ResponseWriter {
    pub fn cancellation_token(&self) -> CancellationToken {
        self.cancel.clone()
    }

    /// Returns the QUIC/HTTP3 error code received via `STOP_SENDING` if the client cancelled this
    /// response stream (e.g., `0x10c` for `H3_REQUEST_CANCELLED`).
    pub fn observed_stop_code(&self) -> Option<u64> {
        match self
            .observed_stop_code
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            super::h3_adapter::NO_STOP_CODE => None,
            code => Some(code),
        }
    }

    pub async fn send_head(&mut self, response: Response<()>) -> Result<(), P2pError> {
        if self.cancel.is_cancelled() {
            return Err(P2pError::cancelled(
                P2pDiagnosticCode::SourceUnavailable,
                "HTTP/3 stream cancelled before sending headers",
            ));
        }
        let res = tokio::select! {
            biased;
            _ = self.cancel.cancelled() => {
                self.stream.stop_stream(Code::H3_REQUEST_CANCELLED);
                return Err(P2pError::cancelled(
                    P2pDiagnosticCode::SourceUnavailable,
                    "HTTP/3 stream cancelled while sending headers",
                ));
            }
            res = self.stream.send_response(response) => res,
        };
        if let Err(err) = res {
            self.cancel.cancel();
            return Err(classify_h3_stream_error(
                "HTTP/3 send_response failed",
                &err,
                self.quic_conn.close_reason(),
            ));
        }
        Ok(())
    }

    pub async fn send_chunk(&mut self, chunk: Bytes) -> Result<(), P2pError> {
        if self.cancel.is_cancelled() {
            return Err(P2pError::cancelled(
                P2pDiagnosticCode::SourceUnavailable,
                "HTTP/3 stream cancelled",
            ));
        }
        if chunk.is_empty() {
            return Ok(());
        }
        let res = tokio::select! {
            biased;
            _ = self.cancel.cancelled() => {
                self.stream.stop_stream(Code::H3_REQUEST_CANCELLED);
                return Err(P2pError::cancelled(
                    P2pDiagnosticCode::SourceUnavailable,
                    "HTTP/3 stream cancelled",
                ));
            }
            res = self.stream.send_data(chunk) => res,
        };
        if let Err(err) = res {
            self.cancel.cancel();
            return Err(classify_h3_stream_error(
                "HTTP/3 send_data failed",
                &err,
                self.quic_conn.close_reason(),
            ));
        }
        Ok(())
    }

    pub async fn finish(mut self) -> Result<(), P2pError> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        if let Err(err) = self.stream.finish().await {
            self.cancel.cancel();
            return Err(classify_h3_stream_error(
                "HTTP/3 finish failed",
                &err,
                self.quic_conn.close_reason(),
            ));
        }
        Ok(())
    }

    pub fn abort(mut self, code: Code) {
        self.finished = true;
        self.cancel.cancel();
        self.stream.stop_stream(code);
    }
}

impl Drop for P2pHttp3ResponseWriter {
    fn drop(&mut self) {
        if !self.finished {
            self.cancel.cancel();
            self.stream.stop_stream(Code::H3_REQUEST_CANCELLED);
        }
    }
}

/// Serve incoming HTTP/3 requests on one established `P2pQuicSession` until clean closure,
/// shutdown, or transport failure.
pub async fn serve_http3<F, Fut>(
    session: P2pQuicSession,
    max_concurrent_streams: usize,
    shutdown: CancellationToken,
    handler: F,
) -> Result<(), P2pError>
where
    F: Fn(Request<()>, P2pHttp3ResponseWriter, CancellationToken) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    serve_http3_with_config(
        session,
        max_concurrent_streams,
        &P2pTransportConfig::default(),
        shutdown,
        handler,
    )
    .await
}

pub async fn serve_http3_with_config<F, Fut>(
    session: P2pQuicSession,
    max_concurrent_streams: usize,
    cfg: &P2pTransportConfig,
    shutdown: CancellationToken,
    handler: F,
) -> Result<(), P2pError>
where
    F: Fn(Request<()>, P2pHttp3ResponseWriter, CancellationToken) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    serve_http3_inner(
        session,
        max_concurrent_streams,
        cfg,
        shutdown,
        None,
        None,
        handler,
    )
    .await
}

#[cfg(test)]
pub(crate) async fn serve_http3_with_config_and_registry<F, Fut>(
    session: P2pQuicSession,
    max_concurrent_streams: usize,
    cfg: &P2pTransportConfig,
    shutdown: CancellationToken,
    registry: Arc<ServerStreamRegistry>,
    handler: F,
) -> Result<(), P2pError>
where
    F: Fn(Request<()>, P2pHttp3ResponseWriter, CancellationToken) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    serve_http3_inner(
        session,
        max_concurrent_streams,
        cfg,
        shutdown,
        Some(registry),
        None,
        handler,
    )
    .await
}

#[cfg(test)]
pub(crate) async fn serve_http3_with_config_and_uni_chunk_cap<F, Fut>(
    session: P2pQuicSession,
    max_concurrent_streams: usize,
    cfg: &P2pTransportConfig,
    shutdown: CancellationToken,
    uni_chunk_cap: usize,
    handler: F,
) -> Result<(), P2pError>
where
    F: Fn(Request<()>, P2pHttp3ResponseWriter, CancellationToken) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    serve_http3_inner(
        session,
        max_concurrent_streams,
        cfg,
        shutdown,
        None,
        Some(uni_chunk_cap),
        handler,
    )
    .await
}

async fn accept_validated_request(
    server: &mut h3::server::Connection<QuinnH3Connection, Bytes>,
    peer_control: &PeerControlSignal,
) -> Result<Option<h3::server::RequestResolver<QuinnH3Connection, Bytes>>, ConnectionError> {
    let stream = std::future::poll_fn(|cx| {
        let poll = server.poll_accept_request_stream(cx);
        // Publish validated readiness ONLY when `h3` itself has decoded, validated, and installed
        // the peer's `SETTINGS` frame (`Cow::Borrowed`) without failing the connection (`G3`).
        if !matches!(poll, std::task::Poll::Ready(Err(_)))
            && matches!(server.settings(), std::borrow::Cow::Borrowed(_))
        {
            peer_control.mark_validated();
        }
        poll
    })
    .await?;
    match stream {
        Some(s) => Ok(Some(
            server.create_resolver(FrameStream::new(BufRecvStream::new(s))),
        )),
        None => {
            server.shutdown(0).await?;
            Ok(None)
        }
    }
}

async fn serve_http3_inner<F, Fut>(
    session: P2pQuicSession,
    max_concurrent_streams: usize,
    cfg: &P2pTransportConfig,
    shutdown: CancellationToken,
    injected_registry: Option<Arc<ServerStreamRegistry>>,
    uni_chunk_cap: Option<usize>,
    handler: F,
) -> Result<(), P2pError>
where
    F: Fn(Request<()>, P2pHttp3ResponseWriter, CancellationToken) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let init_deadline = tokio::time::Instant::now() + cfg.http3_init_timeout;
    let quic_conn = session.connection().clone();
    let conn_cancel = shutdown.child_token();
    let max_streams = max_concurrent_streams.max(1);
    let registry_cap = (cfg.max_concurrent_bidi_streams as usize).max(max_streams);
    let registry = injected_registry
        .unwrap_or_else(|| ServerStreamRegistry::new(conn_cancel.clone(), registry_cap));
    let peer_control = PeerControlSignal::new();
    #[allow(unused_mut)]
    let mut h3_conn = QuinnH3Connection::new_server(quic_conn.clone(), registry.clone());
    #[cfg(test)]
    if let Some(cap) = uni_chunk_cap {
        h3_conn = h3_conn.with_uni_chunk_cap(cap);
    }
    #[cfg(not(test))]
    let _ = uni_chunk_cap;

    let mut builder = h3::server::builder();
    builder.max_field_section_size(cfg.http3_max_field_section_size);
    let mut server = match tokio::time::timeout_at(init_deadline, builder.build(h3_conn)).await {
        Ok(Ok(server)) => server,
        Ok(Err(err)) => {
            let reason = quic_conn.close_reason();
            registry.clear();
            session.close().await;
            return Err(classify_h3_connection_error(
                "HTTP/3 server initialization failed",
                &err,
                reason,
            ));
        }
        Err(_) => {
            registry.clear();
            session.close().await;
            return Err(P2pError::timeout(
                P2pDiagnosticCode::TransportHandshakeFailed,
                format!(
                    "HTTP/3 server initialization timed out after {}ms",
                    cfg.http3_init_timeout.as_millis()
                ),
            ));
        }
    };

    // Preserve the exact `quinn::ConnectionError` separately from caller `shutdown` (`B9`).
    let (peer_closed_tx, mut peer_closed_rx) = oneshot::channel::<quinn::ConnectionError>();
    let close_watch_cancel = conn_cancel.clone();
    let close_watch_conn = quic_conn.clone();
    let _close_watch = AbortOnDropHandle::new(tokio::spawn(async move {
        let reason = close_watch_conn.closed().await;
        let _ = peer_closed_tx.send(reason);
        close_watch_cancel.cancel();
    }));

    let slots = Arc::new(Semaphore::new(max_streams));
    let handler = Arc::new(handler);
    let mut tasks = tokio::task::JoinSet::new();
    let header_timeout = cfg.http3_header_timeout;
    let shutdown_timeout = cfg.http3_shutdown_timeout;
    let mut terminal_error: Option<P2pError> = None;

    let observe_join_result =
        |res: Result<(), tokio::task::JoinError>, terminal_error: &mut Option<P2pError>| {
            if let Err(join_err) = res {
                if join_err.is_panic() {
                    terminal_error.get_or_insert_with(|| {
                        P2pError::protocol_error(
                            P2pDiagnosticCode::SourceUnavailable,
                            "HTTP/3 request handler task panicked",
                        )
                    });
                }
            }
        };

    loop {
        while let Some(res) = tasks.try_join_next() {
            observe_join_result(res, &mut terminal_error);
        }
        if terminal_error.is_some() {
            let _ = tokio::time::timeout(Duration::from_millis(200), server.shutdown(0)).await;
            break;
        }

        let peer_init_timeout_fut = async {
            if peer_control.is_validated() {
                std::future::pending::<()>().await;
            } else {
                tokio::select! {
                    _ = peer_control.wait_validated() => std::future::pending::<()>().await,
                    _ = tokio::time::sleep_until(init_deadline) => {}
                }
            }
        };

        let resolver = tokio::select! {
            biased;
            _ = shutdown.cancelled() => {
                let _ = tokio::time::timeout(Duration::from_millis(200), server.shutdown(0)).await;
                break;
            }
            // Observe handler task completions/panics even when no new accepts arrive (`B12`).
            Some(join_res) = tasks.join_next(), if !tasks.is_empty() => {
                observe_join_result(join_res, &mut terminal_error);
                if terminal_error.is_some() {
                    let _ = tokio::time::timeout(Duration::from_millis(200), server.shutdown(0)).await;
                    break;
                }
                continue;
            }
            // Prioritize the outstanding peer SETTINGS initialization deadline ABOVE ready
            // bidi accepts so a peer flooding requests without SETTINGS cannot starve it (`G3`).
            _ = peer_init_timeout_fut, if !peer_control.is_validated() => {
                if !peer_control.is_validated() && !shutdown.is_cancelled() {
                    terminal_error.get_or_insert_with(|| {
                        P2pError::timeout(
                            P2pDiagnosticCode::TransportHandshakeFailed,
                            format!(
                                "HTTP/3 peer SETTINGS readiness timed out after {}ms",
                                cfg.http3_init_timeout.as_millis()
                            ),
                        )
                    });
                    break;
                }
                continue;
            }
            accepted = accept_validated_request(&mut server, &peer_control) => match accepted {
                Ok(Some(resolver)) => resolver,
                Ok(None) => {
                    if !shutdown.is_cancelled() {
                        if let Some(reason) = quic_conn.close_reason() {
                            if let Some(err) = classify_quic_close_reason("HTTP/3 server connection closed", &reason) {
                                terminal_error.get_or_insert(err);
                            }
                        }
                    }
                    break;
                }
                Err(err) => {
                    if !err.is_h3_no_error() && !shutdown.is_cancelled() {
                        let classified = classify_h3_connection_error(
                            "HTTP/3 server accept failed",
                            &err,
                            quic_conn.close_reason(),
                        );
                        if classified.kind != super::P2pErrorKind::Closed {
                            terminal_error.get_or_insert(classified);
                        }
                    }
                    break;
                }
            },
            closed_res = &mut peer_closed_rx => {
                if !shutdown.is_cancelled() {
                    // When a local HTTP/3 protocol error closes Quinn internally, `accept()` holds
                    // the authoritative `ConnectionError::Local` while `closed()` reports
                    // `LocallyClosed`. Poll `accept()` briefly to preserve protocol cause (`B9`).
                    if let Ok(Err(h3_err)) =
                        tokio::time::timeout(Duration::from_millis(25), server.accept()).await
                    {
                        if !h3_err.is_h3_no_error() {
                            let classified = classify_h3_connection_error(
                                "HTTP/3 server accept failed",
                                &h3_err,
                                closed_res.clone().ok(),
                            );
                            if classified.kind != super::P2pErrorKind::Closed {
                                terminal_error.get_or_insert(classified);
                            }
                        }
                    } else if let Ok(reason) = closed_res {
                        if let Some(err) = classify_quic_close_reason("HTTP/3 server connection closed", &reason) {
                            terminal_error.get_or_insert(err);
                        }
                    }
                }
                break;
            }
        };

        // Never block `server.accept()` while handlers occupy concurrency slots: the HTTP/3
        // connection driver progresses via `accept()` polling. Bound admission waiting alongside
        // header resolution inside the per-stream task instead.
        let slots_clone = slots.clone();
        let handler = handler.clone();
        let conn_cancel_child = conn_cancel.child_token();
        let registry_clone = registry.clone();
        let writer_conn = quic_conn.clone();
        tasks.spawn(async move {
            let deadline = tokio::time::Instant::now() + header_timeout;
            let permit = tokio::select! {
                biased;
                _ = conn_cancel_child.cancelled() => return,
                res = tokio::time::timeout_at(deadline, slots_clone.acquire_owned()) => match res {
                    Ok(Ok(permit)) => permit,
                    _ => return,
                }
            };
            let _permit = permit;
            let resolved = tokio::select! {
                biased;
                _ = conn_cancel_child.cancelled() => return,
                res = tokio::time::timeout_at(deadline, resolver.resolve_request()) => res,
            };
            let Ok(Ok((req, req_stream))) = resolved else {
                conn_cancel_child.cancel();
                return;
            };

            let stream_id = req_stream.id();
            let Some(watch_entry) = registry_clone.take(stream_id) else {
                // Defensive invariant: never admit a request without its `SendStream::stopped()`
                // cancellation watcher (`B1`).
                let (mut s, mut r) = req_stream.split();
                r.stop_sending(Code::H3_REQUEST_REJECTED);
                s.stop_stream(Code::H3_REQUEST_REJECTED);
                return;
            };
            let stream_cancel = watch_entry.cancel.clone();
            let observed_stop_code = watch_entry.stop_code.clone();
            let _watch_guard = watch_entry;

            let (send_stream, mut recv_stream) = req_stream.split();

            // Observe the receive direction independently so client `RESET_STREAM` cancels the
            // handler while a normal request FIN (`Ok(None)`) leaves the handler running.
            // Wrapped in `AbortOnDropHandle` so panics or forced shutdown aborts always reclaim it (`B12`).
            let recv_cancel = stream_cancel.clone();
            let _recv_watch = AbortOnDropHandle::new(tokio::spawn(async move {
                loop {
                    match recv_stream.recv_data().await {
                        Ok(None) => break, // Normal request FIN: keep handler alive!
                        Ok(Some(_)) => continue,
                        Err(err) => {
                            if !err.is_h3_no_error() {
                                recv_cancel.cancel();
                            }
                            break;
                        }
                    }
                }
            }));

            let writer = P2pHttp3ResponseWriter {
                stream: send_stream,
                quic_conn: writer_conn,
                cancel: stream_cancel.clone(),
                observed_stop_code,
                finished: false,
            };
            handler(req, writer, stream_cancel.clone()).await;
            stream_cancel.cancel();
        });
    }

    conn_cancel.cancel();

    // Bounded cooperative handler drain followed by forced task abort (`G3` / `B12`).
    let drained = tokio::time::timeout(shutdown_timeout, async {
        while let Some(res) = tasks.join_next().await {
            observe_join_result(res, &mut terminal_error);
        }
    })
    .await
    .is_ok();
    if !drained {
        tasks.abort_all();
        while let Some(res) = tasks.join_next().await {
            observe_join_result(res, &mut terminal_error);
        }
    }

    drop(_close_watch);
    registry.clear();

    let close_code = if terminal_error.is_none() {
        Code::H3_NO_ERROR.value()
    } else {
        Code::H3_INTERNAL_ERROR.value()
    };
    session
        .close_with_code(close_code, b"h3_server_closed")
        .await;

    match terminal_error {
        Some(err) => Err(err),
        None => Ok(()),
    }
}
