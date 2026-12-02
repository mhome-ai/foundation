//! rustls signing callbacks are synchronous. Poll the handshake on a bounded
//! blocking worker so OS key-store or local signer IPC never blocks an async
//! executor. The signer itself must not re-enter an async runtime.
use std::{io, sync::Arc, time::Duration};
use tokio::{net::TcpStream, sync::Semaphore};
use tokio_rustls::{server::TlsStream, TlsAcceptor};
use tokio_util::sync::CancellationToken;

pub(super) async fn accept(
    acceptor: TlsAcceptor,
    stream: TcpStream,
    slots: Arc<Semaphore>,
) -> io::Result<TlsStream<TcpStream>> {
    let cancel = CancellationToken::new();
    // Dropping the caller cancels queued/network work. A synchronous OS call
    // already in progress keeps its slot, socket and signing handle until it
    // actually returns; cancelling a JoinHandle cannot release those early.
    let _cancel_on_drop = cancel.clone().drop_guard();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    // Silent TCP peers consume only the listener's existing bounded async
    // accept queue, not its blocking workers or another service's budget.
    let hello = tokio::time::timeout_at(
        deadline,
        tokio_rustls::LazyConfigAcceptor::new(rustls::server::Acceptor::default(), stream),
    )
    .await??;
    let slot = tokio::time::timeout_at(deadline, slots.acquire_owned())
        .await?
        .map_err(io::Error::other)?;
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        if cancel.is_cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "TLS handshake cancelled"));
        }
        // Tokio's blocking pool may be busy with unrelated work. Do not start
        // synchronous signing for an expired handshake when this job finally runs.
        if tokio::time::Instant::now() >= deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "TLS handshake expired"));
        }
        let result = runtime.block_on(async {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(io::Error::new(io::ErrorKind::Interrupted, "TLS handshake cancelled")),
                result = tokio::time::timeout_at(deadline, hello.into_stream(acceptor.config().clone())) => result?,
            }
        });
        // Cancellation can arrive inside a synchronous signing callback after
        // select checked its token. Never hand that connection to application IO.
        if cancel.is_cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "TLS handshake cancelled"));
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "TLS handshake expired"));
        }
        result
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{signatures, tls};
    use rustls::{pki_types::pem::PemObject, sign, SignatureScheme};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Condvar, Mutex,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Debug)]
    struct Gate {
        closed: Mutex<bool>,
        release: Condvar,
        entered: tokio::sync::Notify,
        calls: AtomicUsize,
    }
    impl Gate {
        fn open(&self) {
            *self.closed.lock().unwrap() = false;
            self.release.notify_all();
        }
    }
    struct Release(Arc<Gate>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.open();
        }
    }
    #[derive(Debug)]
    struct SlowKey {
        inner: Arc<dyn sign::SigningKey>,
        gate: Arc<Gate>,
    }
    #[derive(Debug)]
    struct SlowSigner {
        inner: Box<dyn sign::Signer>,
        gate: Arc<Gate>,
    }
    impl sign::SigningKey for SlowKey {
        fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn sign::Signer>> {
            Some(Box::new(SlowSigner {
                inner: self.inner.choose_scheme(offered)?,
                gate: self.gate.clone(),
            }))
        }
        fn algorithm(&self) -> rustls::SignatureAlgorithm {
            self.inner.algorithm()
        }
        fn public_key(&self) -> Option<rustls::pki_types::SubjectPublicKeyInfoDer<'_>> {
            self.inner.public_key()
        }
    }
    impl sign::Signer for SlowSigner {
        fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
            self.gate.calls.fetch_add(1, Ordering::SeqCst);
            self.gate.entered.notify_one();
            let (closed, timeout) = self
                .gate
                .release
                .wait_timeout_while(
                    self.gate.closed.lock().unwrap(),
                    Duration::from_secs(5),
                    |closed| *closed,
                )
                .unwrap();
            if timeout.timed_out() {
                return Err(rustls::Error::General(
                    "test signer was not released".into(),
                ));
            }
            drop(closed);
            self.inner.sign(message)
        }
        fn scheme(&self) -> SignatureScheme {
            self.inner.scheme()
        }
    }
    fn configuration() -> (TlsAcceptor, tls::PeerPin, Arc<Gate>, Release) {
        configuration_for(&rustls::version::TLS13)
    }
    fn configuration_for(
        version: &'static rustls::SupportedProtocolVersion,
    ) -> (TlsAcceptor, tls::PeerPin, Arc<Gate>, Release) {
        let key = signatures::new_key();
        let pin = tls::PeerPin::trusted(signatures::public_key(key.verifying_key())).unwrap();
        let (cert, pem) = tls::certificate(&key).unwrap();
        let private = rustls::pki_types::PrivateKeyDer::from_pem_slice(pem.as_bytes()).unwrap();
        let inner = rustls::crypto::ring::sign::any_supported_type(&private).unwrap();
        let gate = Arc::new(Gate {
            closed: Mutex::new(true),
            release: Condvar::new(),
            entered: tokio::sync::Notify::new(),
            calls: AtomicUsize::new(0),
        });
        let certified = Arc::new(sign::CertifiedKey::new(
            vec![rustls::pki_types::CertificateDer::from_pem_slice(cert.as_bytes()).unwrap()],
            Arc::new(SlowKey {
                inner,
                gate: gate.clone(),
            }),
        ));
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[version])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(sign::SingleCertAndKey::from(certified)));
        (
            TlsAcceptor::from(Arc::new(config)),
            pin,
            gate.clone(),
            Release(gate),
        )
    }
    async fn connection(pin: tls::PeerPin) -> (TcpStream, tokio::task::JoinHandle<io::Result<()>>) {
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = tcp.local_addr().unwrap();
        let client = tokio::spawn(async move {
            let stream = TcpStream::connect(addr).await?;
            let mut tls = tokio_rustls::TlsConnector::from(Arc::new(pin.config()))
                .connect(
                    rustls::pki_types::ServerName::try_from("meow-host.local").unwrap(),
                    stream,
                )
                .await?;
            let mut bytes = [0; 2];
            tls.read_exact(&mut bytes).await?;
            assert_eq!(&bytes, b"ok");
            Ok(())
        });
        (tcp.accept().await.unwrap().0, client)
    }
    async fn serve(
        acceptor: TlsAcceptor,
        stream: TcpStream,
        slots: Arc<Semaphore>,
    ) -> io::Result<()> {
        let mut stream = accept(acceptor, stream, slots).await?;
        stream.write_all(b"ok").await?;
        stream.shutdown().await
    }

    #[tokio::test(flavor = "current_thread")]
    async fn pinned_client_rejects_tls12_before_the_server_signs() {
        let (acceptor, pin, gate, _release) = configuration_for(&rustls::version::TLS12);
        gate.open();
        let (stream, client) = connection(pin).await;
        assert!(serve(acceptor, stream, Arc::new(Semaphore::new(1)))
            .await
            .is_err());
        assert!(!tls::is_identity_error(&client.await.unwrap().unwrap_err()));
        assert_eq!(gate.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn silent_tcp_peers_do_not_reserve_signing_workers() {
        let (acceptor, pin, gate, _release) = configuration();
        gate.open();
        let slots = Arc::new(Semaphore::new(1));
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _silent_peer = TcpStream::connect(tcp.local_addr().unwrap()).await.unwrap();
        let silent_stream = tcp.accept().await.unwrap().0;
        let silent = tokio::spawn(serve(acceptor.clone(), silent_stream, slots.clone()));
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert_eq!(slots.available_permits(), 1);
        let (stream, client) = connection(pin).await;
        serve(acceptor, stream, slots.clone()).await.unwrap();
        client.await.unwrap().unwrap();
        silent.abort();
        assert!(silent.await.unwrap_err().is_cancelled());
        assert_eq!(slots.available_permits(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn blocked_os_signing_does_not_block_the_async_executor() {
        let (acceptor, pin, gate, _release) = configuration();
        let (stream, client) = connection(pin).await;
        let server = tokio::spawn(serve(acceptor, stream, Arc::new(Semaphore::new(1))));
        tokio::time::timeout(Duration::from_secs(1), gate.entered.notified())
            .await
            .unwrap();
        // This timer must run while the synchronous signer is still waiting.
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert!(!server.is_finished());
        gate.open();
        server.await.unwrap().unwrap();
        client.await.unwrap().unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancelling_a_signer_keeps_its_worker_slot_until_the_os_call_finishes() {
        let (acceptor, pin, gate, _release) = configuration();
        let slots = Arc::new(Semaphore::new(1));
        let (first_stream, first_client) = connection(pin.clone()).await;
        let first = tokio::spawn(serve(acceptor.clone(), first_stream, slots.clone()));
        tokio::time::timeout(Duration::from_secs(1), gate.entered.notified())
            .await
            .unwrap();
        let (second_stream, second_client) = connection(pin).await;
        let second = tokio::spawn(serve(acceptor, second_stream, slots.clone()));
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(slots.available_permits(), 0);
        assert_eq!(gate.calls.load(Ordering::SeqCst), 1);
        gate.open();
        second.await.unwrap().unwrap();
        second_client.await.unwrap().unwrap();
        assert!(first_client.await.unwrap().is_err());
        assert_eq!(slots.available_permits(), 1);
        assert_eq!(gate.calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn expired_jobs_queued_in_the_blocking_pool_never_call_the_signer() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let (started_tx, started_rx) = tokio::sync::oneshot::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let blocker = tokio::task::spawn_blocking(move || {
                started_tx.send(()).unwrap();
                // Dropping release_tx on a failed assertion also unblocks this
                // worker, so a failed regression cannot hang runtime shutdown.
                let _ = release_rx.recv_timeout(Duration::from_secs(10));
            });
            started_rx.await.unwrap();
            let (acceptor, pin, gate, _release) = configuration();
            gate.open();
            let (stream, client) = connection(pin).await;
            let slots = Arc::new(Semaphore::new(1));
            let server = tokio::spawn(serve(acceptor, stream, slots.clone()));
            tokio::time::timeout(Duration::from_secs(1), async {
                while slots.available_permits() != 0 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            tokio::time::sleep(Duration::from_millis(5050)).await;
            release_tx.send(()).unwrap();
            blocker.await.unwrap();
            assert_eq!(
                server.await.unwrap().unwrap_err().kind(),
                io::ErrorKind::TimedOut
            );
            assert!(client.await.unwrap().is_err());
            assert_eq!(gate.calls.load(Ordering::SeqCst), 0);
            assert_eq!(slots.available_permits(), 1);
        });
    }
}
