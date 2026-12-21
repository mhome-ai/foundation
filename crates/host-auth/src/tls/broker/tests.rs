use super::*;
use mhome_crypto::custody::{P256Signer, ProtectionLevel};
use p256::ecdsa::signature::Verifier;
use rustls::sign::Signer;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[cfg(unix)]
async fn connect(path: &std::path::Path) -> tokio::net::UnixStream {
    tokio::net::UnixStream::connect(path).await.unwrap()
}

#[cfg(windows)]
async fn connect(path: &std::path::Path) -> tokio::net::windows::named_pipe::NamedPipeClient {
    let name = windows::pipe_name(path).unwrap();
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(name)
        .unwrap()
}

fn directory() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}
fn client(path: &std::path::Path, key: &p256::ecdsa::SigningKey) -> TlsServerSigningKey {
    TlsServerSigningKey::new(path, &crate::signatures::public_key(key.verifying_key())).unwrap()
}

#[tokio::test]
async fn signs_both_tls13_transcript_sizes_and_rejects_other_purposes() {
    let dir = directory();
    let path = dir.path().join("s");
    let key = crate::signatures::new_key();
    let broker = SigningBroker::bind(&path, Arc::new(key.clone())).unwrap();
    let remote = client(&path, &key);
    for len in [32, 48] {
        let message = signing_message(&vec![7; len]).unwrap();
        let signing = remote.clone();
        let copied = message.clone();
        let signature = tokio::task::spawn_blocking(move || signing.sign(&copied))
            .await
            .unwrap()
            .unwrap();
        key.verifying_key()
            .verify(
                &message,
                &p256::ecdsa::Signature::from_der(&signature).unwrap(),
            )
            .unwrap();
    }
    let mut client_verify = signing_message(&[7; 32]).unwrap();
    let context = b"TLS 1.3, client CertificateVerify\0";
    client_verify[64..PREFIX_LEN].copy_from_slice(context);
    for message in [
        b"arbitrary application proof".to_vec(),
        vec![],
        vec![0; 10_000],
        client_verify,
        signing_message(&[7; 32]).unwrap()[1..].to_vec(),
    ] {
        assert!(remote.sign(&message).is_err());
    }
    broker.shutdown().await.unwrap();
    assert!(!path.exists());
    assert!(dir.path().join("s.lock").exists());
}

#[tokio::test]
async fn wrong_key_and_malformed_frames_cannot_obtain_an_accepted_signature() {
    let dir = directory();
    let path = dir.path().join("s");
    let broker = SigningBroker::bind(&path, Arc::new(crate::signatures::new_key())).unwrap();
    let wrong = client(&path, &crate::signatures::new_key());
    assert!(
        tokio::task::spawn_blocking(move || wrong.sign(&signing_message(&[3; 32]).unwrap()))
            .await
            .unwrap()
            .is_err()
    );
    for header in [[0, 32], [VERSION, 31], [VERSION, 49], [VERSION, 255]] {
        let mut stream = connect(&path).await;
        stream.write_all(&header).await.unwrap();
        let mut result = Vec::new();
        tokio::time::timeout(Duration::from_secs(1), stream.read_to_end(&mut result))
            .await
            .unwrap()
            .unwrap();
        assert!(result.is_empty());
    }
    broker.shutdown().await.unwrap();
}

#[tokio::test]
async fn silent_peer_expires_without_blocking_another_signing_request() {
    let dir = directory();
    let path = dir.path().join("s");
    let key = crate::signatures::new_key();
    let broker = SigningBroker::bind_limits(
        &path,
        Arc::new(key.clone()),
        2,
        1,
        Duration::from_millis(200),
    )
    .unwrap();
    let mut silent = connect(&path).await;
    let remote = client(&path, &key);
    tokio::task::spawn_blocking(move || remote.sign(&signing_message(&[8; 32]).unwrap()))
        .await
        .unwrap()
        .unwrap();
    let mut byte = [0];
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), silent.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    broker.shutdown().await.unwrap();
}

#[cfg(windows)]
#[tokio::test]
async fn windows_broker_waits_for_delayed_fragments_but_rejects_a_short_reply() {
    let dir = directory();
    let path = dir.path().join("s");
    let (_lease, mut listener) = windows::Listener::bind(&path).unwrap();
    for complete in [true, false] {
        let endpoint = path.clone();
        let request = tokio::task::spawn_blocking(move || {
            windows::request(&endpoint, &[7; 32], Instant::now() + TIMEOUT)
        });
        let mut pipe = listener.accept().await.unwrap().unwrap();
        let mut frame = [0; 34];
        pipe.read_exact(&mut frame).await.unwrap();
        assert_eq!(&frame[..2], &[VERSION, 32]);
        assert_eq!(&frame[2..], &[7; 32]);

        // Exercise an empty, still connected pipe both before and during
        // the fixed-length reply. No second signing request is necessary.
        tokio::time::sleep(Duration::from_millis(30)).await;
        pipe.write_all(&[1; 19]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        if complete {
            pipe.write_all(&[2; 45]).await.unwrap();
            let reply = request.await.unwrap().unwrap();
            assert_eq!(&reply[..19], &[1; 19]);
            assert_eq!(&reply[19..], &[2; 45]);
        } else {
            drop(pipe);
            let error = tokio::time::timeout(Duration::from_secs(2), request)
                .await
                .expect("a disconnected pipe must not wait until the signing deadline")
                .unwrap()
                .unwrap_err();
            assert_ne!(error.to_string(), "Host signing broker timed out");
        }
    }
}

#[tokio::test]
async fn stalled_broker_response_is_bounded_without_an_async_runtime_in_the_client() {
    let dir = directory();
    let path = dir.path().join("s");
    #[cfg(unix)]
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    #[cfg(windows)]
    let (_lease, mut listener) = windows::Listener::bind(&path).unwrap();
    let mut remote = client(&path, &crate::signatures::new_key());
    remote.timeout = Duration::from_millis(80);
    // A plain OS thread verifies the sync signer does not require block_on or
    // a thread-local Tokio reactor to make a deadline-bounded request.
    let request = std::thread::spawn(move || {
        let start = Instant::now();
        assert!(remote.sign(&signing_message(&[8; 32]).unwrap()).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    });
    let _peer = tokio::time::timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    tokio::task::spawn_blocking(move || request.join().unwrap())
        .await
        .unwrap();
}

struct BlockingSigner {
    key: p256::ecdsa::SigningKey,
    gate: Arc<(Mutex<bool>, Condvar)>,
    entered: tokio::sync::Notify,
    calls: AtomicUsize,
}
struct Release(Arc<(Mutex<bool>, Condvar)>);
impl Drop for Release {
    fn drop(&mut self) {
        *self.0 .0.lock().unwrap() = true;
        self.0 .1.notify_all();
    }
}
impl P256Signer for BlockingSigner {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.key.public_key_sec1()
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::Ephemeral
    }
    fn sign_es256(&self, message: &[u8]) -> mhome_crypto::custody::Result<[u8; 64]> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.entered.notify_one();
        let released = self.gate.0.lock().unwrap();
        let (released, timed) = self
            .gate
            .1
            .wait_timeout_while(released, Duration::from_secs(5), |released| !*released)
            .unwrap();
        assert!(
            *released && !timed.timed_out(),
            "test signing gate was not released"
        );
        self.key.sign_es256(message)
    }
}

#[tokio::test]
async fn cancelled_shutdown_retains_lease_and_worker_budget_until_os_call_returns() {
    let dir = directory();
    let path = dir.path().join("s");
    let signer = Arc::new(BlockingSigner {
        key: crate::signatures::new_key(),
        gate: Arc::new((Mutex::new(false), Condvar::new())),
        entered: tokio::sync::Notify::new(),
        calls: AtomicUsize::new(0),
    });
    let release = Release(signer.gate.clone());
    let broker = SigningBroker::bind_limits(&path, signer.clone(), 4, 1, TIMEOUT).unwrap();
    let remote = client(&path, &signer.key);
    let first = remote.clone();
    let request =
        tokio::task::spawn_blocking(move || first.sign(&signing_message(&[1; 32]).unwrap()));
    tokio::time::timeout(Duration::from_secs(2), signer.entered.notified())
        .await
        .unwrap();
    // A second request is rejected rather than queued behind the blocked OS call.
    assert!(
        tokio::task::spawn_blocking(move || remote.sign(&signing_message(&[2; 32]).unwrap()))
            .await
            .unwrap()
            .is_err()
    );
    assert_eq!(signer.calls.load(Ordering::SeqCst), 1);
    let mut shutdown = tokio::spawn(broker.shutdown());
    assert!(
        tokio::time::timeout(Duration::from_millis(30), &mut shutdown)
            .await
            .is_err()
    );
    shutdown.abort();
    assert!(shutdown.await.unwrap_err().is_cancelled());
    assert!(SigningBroker::bind(&path, signer.clone()).is_err());
    assert!(request.await.unwrap().is_err());
    drop(release);
    let replacement = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(broker) = SigningBroker::bind(&path, signer.clone()) {
                break broker;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    replacement.shutdown().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn exclusive_socket_ownership_reclaims_only_safe_stale_sockets() {
    let dir = directory();
    let path = dir.path().join("s");
    let key = Arc::new(crate::signatures::new_key());
    let broker = SigningBroker::bind(&path, key.clone()).unwrap();
    assert!(SigningBroker::bind(&path, key.clone()).is_err());
    broker.shutdown().await.unwrap();
    let crashed = std::os::unix::net::UnixListener::bind(&path).unwrap();
    // Also recover a crash between bind and chmod: the parent remains 0700.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    drop(crashed);
    SigningBroker::bind(&path, key.clone())
        .unwrap()
        .shutdown()
        .await
        .unwrap();
    std::fs::write(&path, "not a socket").unwrap();
    assert!(SigningBroker::bind(&path, key.clone()).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not a socket");
    std::fs::remove_file(&path).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(SigningBroker::bind(&path, key).is_err());
}

#[test]
fn expired_queued_work_never_starts_signing() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let (release, wait) = std::sync::mpsc::channel();
        let (started, ready) = tokio::sync::oneshot::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            started.send(()).unwrap();
            let _ = wait.recv_timeout(Duration::from_secs(3));
        });
        ready.await.unwrap();
        let dir = directory();
        let path = dir.path().join("s");
        let signer = Arc::new(BlockingSigner {
            key: crate::signatures::new_key(),
            gate: Arc::new((Mutex::new(true), Condvar::new())),
            entered: tokio::sync::Notify::new(),
            calls: AtomicUsize::new(0),
        });
        let broker =
            SigningBroker::bind_limits(&path, signer.clone(), 2, 1, Duration::from_millis(60))
                .unwrap();
        let mut peer = connect(&path).await;
        let mut frame = vec![VERSION, 32];
        frame.extend_from_slice(&[7; 32]);
        peer.write_all(&frame).await.unwrap();
        let mut reply = [0];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), peer.read(&mut reply))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        release.send(()).unwrap();
        blocker.await.unwrap();
        broker.shutdown().await.unwrap();
        assert_eq!(signer.calls.load(Ordering::SeqCst), 0);
        // Draining also completes owned resource destruction before returning.
        SigningBroker::bind(&path, signer)
            .unwrap()
            .shutdown()
            .await
            .unwrap();
    });
}

#[cfg(unix)]
#[tokio::test]
async fn linked_lock_and_symlink_socket_are_rejected_without_deleting_the_target() {
    let dir = directory();
    let path = dir.path().join("s");
    let target = dir.path().join("protected");
    std::fs::write(&target, "keep").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("s.lock")).unwrap();
    let signer = Arc::new(crate::signatures::new_key());
    assert!(SigningBroker::bind(&path, signer.clone()).is_err());
    std::fs::remove_file(dir.path().join("s.lock")).unwrap();
    std::fs::hard_link(&target, dir.path().join("s.lock")).unwrap();
    assert!(SigningBroker::bind(&path, signer.clone()).is_err());
    std::fs::remove_file(dir.path().join("s.lock")).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(SigningBroker::bind(&path, signer).is_err());
    assert!(std::fs::symlink_metadata(&path)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(std::fs::read_to_string(target).unwrap(), "keep");
}

#[tokio::test]
async fn cancelling_listener_supervision_keeps_the_handle_available_for_shutdown() {
    let dir = directory();
    let path = dir.path().join("s");
    let key = crate::signatures::new_key();
    let mut broker = SigningBroker::bind(&path, Arc::new(key.clone())).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(20), broker.stopped())
            .await
            .is_err()
    );
    let remote = client(&path, &key);
    tokio::task::spawn_blocking(move || remote.sign(&signing_message(&[1; 32]).unwrap()))
        .await
        .unwrap()
        .unwrap();
    broker.shutdown().await.unwrap();
    SigningBroker::bind(&path, Arc::new(key))
        .unwrap()
        .shutdown()
        .await
        .unwrap();
}

#[cfg(unix)]
#[test]
fn full_listen_backlog_never_blocks_connect_or_becomes_a_peer_identity_error() {
    use socket2::{Domain, SockAddr, Socket, Type};
    let dir = directory();
    let path = dir.path().join("s");
    let address = SockAddr::unix(&path).unwrap();
    let listener = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    listener.bind(&address).unwrap();
    listener.listen(1).unwrap();
    let mut queued = Vec::new();
    for _ in 0..32 {
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        socket.set_nonblocking(true).unwrap();
        if socket.connect(&address).is_err() {
            break;
        }
        queued.push(socket);
    }
    assert!(queued.len() < 32, "test listen backlog did not saturate");
    let mut remote = client(&path, &crate::signatures::new_key());
    remote.timeout = Duration::from_millis(80);
    let start = Instant::now();
    let error = remote
        .sign(&signing_message(&[8; 32]).unwrap())
        .unwrap_err()
        .to_string();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(
        error.contains("busy") || error.contains("timed out"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn disconnected_writes_do_not_raise_sigpipe_in_an_embedding_process() {
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tls::broker::tests::default_sigpipe_child",
            "--ignored",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[cfg(unix)]
#[test]
#[ignore = "isolated subprocess changes its own SIGPIPE disposition"]
fn default_sigpipe_child() {
    use socket2::{Domain, SockAddr, Socket, Type};
    use std::io::Write;
    // Refuse to change signal policy in an ordinary multi-test process.
    if !std::env::args().any(|arg| arg == "--exact") {
        return;
    }
    let dir = directory();
    let path = dir.path().join("s");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    socket.connect(&SockAddr::unix(&path).unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    let mut stream: std::os::unix::net::UnixStream = socket.into();
    drop(peer);
    assert_ne!(
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) },
        libc::SIG_ERR
    );
    // socket2 sets SO_NOSIGPIPE on Apple; std writes use MSG_NOSIGNAL on Linux.
    assert!(stream.write_all(b"closed").is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn normal_shutdown_drops_signer_and_socket_lease_before_returning() {
    struct SlowDrop {
        inner: Arc<BlockingSigner>,
        dropped: Arc<std::sync::atomic::AtomicBool>,
    }
    impl Drop for SlowDrop {
        fn drop(&mut self) {
            std::thread::sleep(Duration::from_millis(20));
            self.dropped.store(true, Ordering::SeqCst);
        }
    }
    impl P256Signer for SlowDrop {
        fn public_key_sec1(&self) -> [u8; 65] {
            self.inner.public_key_sec1()
        }
        fn protection_level(&self) -> ProtectionLevel {
            ProtectionLevel::Ephemeral
        }
        fn sign_es256(&self, message: &[u8]) -> mhome_crypto::custody::Result<[u8; 64]> {
            self.inner.sign_es256(message)
        }
    }
    let dir = directory();
    let path = dir.path().join("s");
    let inner = Arc::new(BlockingSigner {
        key: crate::signatures::new_key(),
        gate: Arc::new((Mutex::new(false), Condvar::new())),
        entered: tokio::sync::Notify::new(),
        calls: AtomicUsize::new(0),
    });
    let release = Release(inner.gate.clone());
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let broker = SigningBroker::bind(
        &path,
        Arc::new(SlowDrop {
            inner: inner.clone(),
            dropped: dropped.clone(),
        }),
    )
    .unwrap();
    let remote = client(&path, &inner.key);
    let request =
        tokio::task::spawn_blocking(move || remote.sign(&signing_message(&[3; 32]).unwrap()));
    tokio::time::timeout(Duration::from_secs(2), inner.entered.notified())
        .await
        .unwrap();
    let mut shutdown = tokio::spawn(broker.shutdown());
    assert!(
        tokio::time::timeout(Duration::from_millis(20), &mut shutdown)
            .await
            .is_err()
    );
    drop(release);
    shutdown.await.unwrap().unwrap();
    assert!(dropped.load(Ordering::SeqCst));
    assert!(!path.exists());
    SigningBroker::bind(&path, Arc::new(inner.key.clone()))
        .unwrap()
        .shutdown()
        .await
        .unwrap();
    let _ = request.await.unwrap();
}

#[tokio::test]
async fn actual_tls13_server_handshake_uses_broker_on_current_thread_runtime() {
    use axum::serve::Listener as _;
    let dir = directory();
    let path = dir.path().join("s");
    let key = crate::signatures::new_key();
    let broker = SigningBroker::bind(&path, Arc::new(key.clone())).unwrap();
    let certificate = crate::tls::certificate_with_signer(Arc::new(key.clone())).unwrap();
    let remote = Arc::new(client(&path, &key));
    let config =
        crate::tls::server_config_with_signing_key(certificate.as_bytes(), remote).unwrap();
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = tcp.local_addr().unwrap();
    let mut listener = crate::tls::Listener::new(tcp, config);
    let accepted = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await;
        stream.write_all(b"ok").await.unwrap();
    });
    let pin =
        crate::tls::PeerPin::trusted(crate::signatures::public_key(key.verifying_key())).unwrap();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(pin.config()));
    let mut stream = tokio::time::timeout(
        Duration::from_secs(3),
        connector.connect(
            // The public key is authoritative; LAN names and addresses may change.
            "192.168.99.42".try_into().unwrap(),
            tokio::net::TcpStream::connect(address).await.unwrap(),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    let mut bytes = [0; 2];
    stream.read_exact(&mut bytes).await.unwrap();
    assert_eq!(&bytes, b"ok");
    accepted.await.unwrap();
    broker.shutdown().await.unwrap();
}
