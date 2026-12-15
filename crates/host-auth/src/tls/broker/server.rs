#[cfg(windows)]
use super::windows::{Listener, PipeLease};
use super::{signing_message, TIMEOUT, VERSION};
use anyhow::{ensure, Context, Result};
#[cfg(unix)]
use fs2::FileExt;
use mhome_crypto::custody::P256Signer;
#[cfg(unix)]
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::PathBuf,
};
use std::{path::Path, sync::Arc, time::Duration};
#[cfg(unix)]
use tokio::net::UnixListener;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Semaphore,
    task::JoinHandle,
    time::Instant,
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

#[cfg(unix)]
struct SocketLease {
    lock: File,
    path: PathBuf,
    socket_inode: Option<(u64, u64)>,
}
#[cfg(unix)]
impl SocketLease {
    fn acquire(path: &Path) -> Result<Self> {
        ensure!(path.is_absolute(), "Host signing socket must be absolute");
        socket2::SockAddr::unix(path)?;
        let parent = path.parent().context("Host signing socket has no parent")?;
        let metadata = std::fs::symlink_metadata(parent)?;
        ensure!(
            metadata.is_dir()
                && metadata.uid() == unsafe { libc::geteuid() }
                && metadata.mode() & 0o7777 == 0o700,
            "unsafe Host signing directory"
        );
        let mut name = path
            .file_name()
            .context("Host signing socket has no name")?
            .to_os_string();
        name.push(".lock");
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK);
        let lock = match options.open(parent.join(&name)) {
            Ok(file) => {
                file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
                file
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                options.create_new(false).create(false);
                options.open(parent.join(&name))?
            }
            Err(error) => return Err(error.into()),
        };
        let metadata = lock.metadata()?;
        ensure!(
            metadata.is_file()
                && metadata.nlink() == 1
                && metadata.uid() == unsafe { libc::geteuid() }
                && metadata.mode() & 0o7777 == 0o600,
            "unsafe Host signing lock"
        );
        lock.try_lock_exclusive()
            .context("Host signing broker already owns this socket")?;
        match std::fs::symlink_metadata(path) {
            Ok(metadata) => {
                ensure!(
                    metadata.file_type().is_socket()
                        && metadata.nlink() == 1
                        && metadata.uid() == unsafe { libc::geteuid() },
                    "unsafe stale Host signing socket"
                );
                // Only the exclusive socket owner may reclaim a crashed listener.
                std::fs::remove_file(path)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(Self {
            lock,
            path: path.into(),
            socket_inode: None,
        })
    }
}
#[cfg(unix)]
impl Drop for SocketLease {
    fn drop(&mut self) {
        if let (Some(expected), Ok(metadata)) =
            (self.socket_inode, std::fs::symlink_metadata(&self.path))
        {
            if (metadata.dev(), metadata.ino()) == expected && metadata.file_type().is_socket() {
                let _ = std::fs::remove_file(&self.path);
            }
        }
        let _ = FileExt::unlock(&self.lock);
    }
}

struct State {
    signer: Arc<dyn P256Signer>,
    // Connection tasks and detached blocking calls retain both the signer and
    // socket lease. Dropping/cancelling shutdown cannot release ownership early.
    #[cfg(unix)]
    _lease: SocketLease,
    #[cfg(windows)]
    _lease: PipeLease,
    cancel: CancellationToken,
    tasks: TaskTracker,
    peers: Arc<Semaphore>,
    signing: Arc<Semaphore>,
    timeout: Duration,
}

/// The Host owns this listener and must stop/drain it before key reset. Its
/// signer handle must itself retain the installation's key-ownership lease.
/// `shutdown` waits for in-progress OS signing; a network timeout cannot cancel
/// a synchronous OS call or make its slot/owner available to a replacement.
pub struct SigningBroker {
    state: Arc<State>,
    accept: Option<JoinHandle<Result<()>>>,
}
impl SigningBroker {
    /// The caller prepares a trusted private installation directory.
    /// It must also have exclusive authority over the supplied Host signing key.
    /// The socket lease only protects this listener, not the entire key store.
    pub fn bind(path: &Path, signer: Arc<dyn P256Signer>) -> Result<Self> {
        Self::bind_limits(path, signer, 128, 8, TIMEOUT)
    }

    pub(super) fn bind_limits(
        path: &Path,
        signer: Arc<dyn P256Signer>,
        peers: usize,
        signing: usize,
        timeout: Duration,
    ) -> Result<Self> {
        p256::ecdsa::VerifyingKey::from_sec1_bytes(&signer.public_key_sec1())?;
        #[cfg(unix)]
        let (lease, listener) = {
            let mut lease = SocketLease::acquire(path)?;
            let listener = UnixListener::bind(path)?;
            let metadata = std::fs::symlink_metadata(path)?;
            lease.socket_inode = Some((metadata.dev(), metadata.ino()));
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            (lease, listener)
        };
        #[cfg(windows)]
        let (lease, listener) = Listener::bind(path)?;
        let state = Arc::new(State {
            signer,
            _lease: lease,
            cancel: CancellationToken::new(),
            tasks: TaskTracker::new(),
            peers: Arc::new(Semaphore::new(peers)),
            signing: Arc::new(Semaphore::new(signing)),
            timeout,
        });
        let running = state.clone();
        let accept = state.tasks.spawn(async move {
            let result = accept_loop(listener, &running).await;
            running.cancel.cancel();
            running.tasks.close();
            result
        });
        Ok(Self {
            state,
            accept: Some(accept),
        })
    }

    /// Cancellation-safe listener supervision. Unexpected failure is returned
    /// to the product owner; it must not silently keep a dead TLS signer running.
    pub async fn stopped(&mut self) -> Result<()> {
        let result = match self.accept.as_mut() {
            Some(task) => task
                .await
                .context("Host signing listener task failed")
                .and_then(|result| result),
            None => return Ok(()),
        };
        self.accept.take();
        result
    }

    pub async fn shutdown(mut self) -> Result<()> {
        self.state.cancel.cancel();
        let result = self.stopped().await;
        self.state.tasks.close();
        self.state.tasks.wait().await;
        result
    }
}
impl Drop for SigningBroker {
    fn drop(&mut self) {
        self.state.cancel.cancel();
    }
}

#[cfg(unix)]
async fn accept_loop(listener: UnixListener, state: &Arc<State>) -> Result<()> {
    loop {
        let accepted = tokio::select! {
            biased;
            _ = state.cancel.cancelled() => return Ok(()),
            result = listener.accept() => result,
        };
        let (stream, _) = match accepted {
            Ok(peer) => peer,
            Err(error) => {
                if retry_accept(error, &state.cancel).await? {
                    continue;
                }
                return Ok(());
            }
        };
        let Ok(peer_identity) = stream.peer_cred() else {
            continue;
        };
        if peer_identity.uid() != unsafe { libc::geteuid() } {
            continue;
        }
        dispatch(stream, state);
    }
}

#[cfg(windows)]
async fn accept_loop(mut listener: Listener, state: &Arc<State>) -> Result<()> {
    loop {
        tokio::select! {
            biased;
            _ = state.cancel.cancelled() => return Ok(()),
            result = listener.accept() => {
                if let Some(stream) = result? {
                    dispatch(stream, state);
                }
            }
        }
    }
}

fn dispatch(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    state: &Arc<State>,
) {
    let Ok(peer) = state.peers.clone().try_acquire_owned() else {
        return;
    };
    let state = state.clone();
    let tasks = state.tasks.clone();
    tasks.spawn(async move {
        let _peer = peer;
        let _ = handle(stream, state).await;
    });
}

#[cfg(unix)]
async fn retry_accept(error: std::io::Error, cancel: &CancellationToken) -> Result<bool> {
    use std::io::ErrorKind;
    if matches!(
        error.kind(),
        ErrorKind::Interrupted | ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset
    ) {
        tokio::task::yield_now().await;
        return Ok(!cancel.is_cancelled());
    }
    if matches!(
        error.raw_os_error(),
        Some(libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM)
    ) {
        return tokio::select! {
            biased;
            _ = cancel.cancelled() => Ok(false),
            _ = tokio::time::sleep(Duration::from_millis(50)) => Ok(true),
        };
    }
    Err(error.into())
}

async fn handle(
    mut stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    state: Arc<State>,
) -> Result<()> {
    let deadline = Instant::now() + state.timeout;
    let cancel = state.cancel.clone();
    let work = async {
        let mut header = [0; 2];
        stream.read_exact(&mut header).await?;
        ensure!(
            header[0] == VERSION && matches!(header[1], 32 | 48),
            "invalid TLS signing frame"
        );
        let mut hash = [0; 48];
        let hash = &mut hash[..header[1] as usize];
        stream.read_exact(hash).await?;
        let message = signing_message(hash)?;
        let slot = state
            .signing
            .clone()
            .try_acquire_owned()
            .context("Host signing broker busy")?;
        let worker = state.clone();
        let raw = state
            .tasks
            .spawn_blocking(move || {
                let _slot = slot;
                ensure!(
                    !worker.cancel.is_cancelled() && Instant::now() < deadline,
                    "Host signing request retired"
                );
                worker
                    .signer
                    .sign_es256(&message)
                    .map_err(anyhow::Error::from)
            })
            .await??;
        ensure!(
            !state.cancel.is_cancelled() && Instant::now() < deadline,
            "Host signing request retired"
        );
        stream.write_all(&raw).await?;
        stream.shutdown().await?;
        #[cfg(windows)]
        {
            // Keep this pipe instance alive until its one-shot reader closes
            // or the existing per-request deadline expires.
            let _ = stream.read(&mut [0; 1]).await;
        }
        Ok(())
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => anyhow::bail!("Host signing broker stopped"),
        result = tokio::time::timeout_at(deadline, work) => result?,
    }
}

#[cfg(all(test, unix))]
mod accept_tests {
    use super::*;
    #[tokio::test]
    async fn transient_accept_failures_preserve_listener_and_pressure_backoff_is_cancellable() {
        let cancel = CancellationToken::new();
        for kind in [
            std::io::ErrorKind::Interrupted,
            std::io::ErrorKind::ConnectionAborted,
            std::io::ErrorKind::ConnectionReset,
        ] {
            assert!(retry_accept(std::io::Error::from(kind), &cancel)
                .await
                .unwrap());
        }
        assert!(
            retry_accept(std::io::Error::from_raw_os_error(libc::EBADF), &cancel)
                .await
                .is_err()
        );
        let mut backoff = Box::pin(retry_accept(
            std::io::Error::from_raw_os_error(libc::EMFILE),
            &cancel,
        ));
        assert!(tokio::time::timeout(Duration::from_millis(5), &mut backoff)
            .await
            .is_err());
        cancel.cancel();
        assert!(!backoff.await.unwrap());
    }
}
