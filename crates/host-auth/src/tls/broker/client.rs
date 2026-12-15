#[cfg(unix)]
use super::VERSION;
use super::{transcript_hash, TIMEOUT};
use anyhow::{ensure, Context, Result};
use core_api::host::auth::PublicKey;
use p256::{ecdsa::signature::Verifier, pkcs8::EncodePublicKey};
use rustls::{sign, SignatureScheme};
#[cfg(unix)]
use socket2::{Domain, SockAddr, Socket, Type};
#[cfg(unix)]
use std::{
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Child-service TLS key handle. It can neither export the Host private key nor
/// sign application proofs, client CertificateVerify, or certificates.
#[derive(Clone, Debug)]
pub struct TlsServerSigningKey {
    path: PathBuf,
    key: p256::ecdsa::VerifyingKey,
    spki: Vec<u8>,
    pub(super) timeout: Duration,
}
impl TlsServerSigningKey {
    pub fn new(path: &Path, expected_key: &PublicKey) -> Result<Self> {
        ensure!(path.is_absolute(), "Host signing socket must be absolute");
        // Validate the platform's sockaddr length now, rather than after a
        // service has started accepting TLS connections.
        #[cfg(unix)]
        SockAddr::unix(path)?;
        let key = crate::signatures::verifying_key(expected_key)?;
        let spki = key.to_public_key_der()?.as_bytes().to_vec();
        Ok(Self {
            path: path.into(),
            key,
            spki,
            timeout: TIMEOUT,
        })
    }

    fn sign_message(&self, message: &[u8]) -> Result<Vec<u8>> {
        let hash = transcript_hash(message)?;
        let deadline = Instant::now() + self.timeout;
        #[cfg(windows)]
        let raw = super::windows::request(&self.path, hash, deadline)?;
        #[cfg(unix)]
        let raw = request(&self.path, hash, deadline)?;
        let signature = p256::ecdsa::Signature::from_slice(&raw)?;
        self.key
            .verify(message, &signature)
            .context("Host signing broker key mismatch")?;
        Ok(signature.to_der().as_bytes().to_vec())
    }
}

#[cfg(unix)]
fn request(path: &Path, hash: &[u8], deadline: Instant) -> Result<[u8; 64]> {
    let socket = loop {
        ensure!(Instant::now() < deadline, "Host signing broker timed out");
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
        socket.set_nonblocking(true)?;
        match socket.connect(&SockAddr::unix(path)?) {
            Ok(()) => break socket,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if error.raw_os_error() == Some(libc::EINPROGRESS) => {
                wait(socket.as_raw_fd(), libc::POLLOUT, deadline)?;
                if let Some(error) = socket.take_error()? {
                    return Err(error.into());
                }
                break socket;
            }
            // Linux AF_UNIX EAGAIN means the backlog is full; there is no
            // pending connection to poll. Admission fails without retrying
            // the signing operation or consulting an unconnected peer UID.
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                anyhow::bail!("Host signing broker busy");
            }
            // Darwin also uses ECONNREFUSED for a full Unix listen queue;
            // it cannot be distinguished from a listener that has stopped.
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => {
                return Err(error).context("Host signing broker unavailable or busy");
            }
            Err(error) => return Err(error).context("Host signing broker connection failed"),
        }
    };
    let mut stream: UnixStream = socket.into();
    verify_peer(&stream)?;
    let mut request = Vec::with_capacity(2 + hash.len());
    request.extend_from_slice(&[VERSION, hash.len() as u8]);
    request.extend_from_slice(hash);
    let mut written = 0;
    while written < request.len() {
        ensure!(Instant::now() < deadline, "Host signing broker timed out");
        match stream.write(&request[written..]) {
            Ok(0) => anyhow::bail!("Host signing broker closed"),
            Ok(n) => written += n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                wait(stream.as_raw_fd(), libc::POLLOUT, deadline)?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    let mut raw = [0u8; 64];
    let mut read = 0;
    while read < raw.len() {
        ensure!(Instant::now() < deadline, "Host signing broker timed out");
        match stream.read(&mut raw[read..]) {
            Ok(0) => anyhow::bail!("Host signing broker closed"),
            Ok(n) => read += n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                wait(stream.as_raw_fd(), libc::POLLIN, deadline)?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(raw)
}

#[cfg(unix)]
fn wait(fd: std::os::fd::RawFd, events: libc::c_short, deadline: Instant) -> Result<()> {
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .context("Host signing broker timed out")?;
        let millis = remaining
            .as_millis()
            .saturating_add(1)
            .min(i32::MAX as u128) as i32;
        let mut descriptor = libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        let result = unsafe { libc::poll(&mut descriptor, 1, millis) };
        if result < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error.into());
        }
        ensure!(
            result > 0 && Instant::now() < deadline,
            "Host signing broker timed out"
        );
        ensure!(
            descriptor.revents & libc::POLLNVAL == 0,
            "invalid Host signing socket"
        );
        return Ok(());
    }
}

#[cfg(unix)]
fn verify_peer(stream: &UnixStream) -> Result<()> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let uid = {
        let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
        let mut size = std::mem::size_of_val(&credentials) as libc::socklen_t;
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut credentials as *mut libc::ucred).cast(),
                &mut size,
            )
        };
        ensure!(
            result == 0 && size as usize == std::mem::size_of_val(&credentials),
            "Host signing peer credentials unavailable"
        );
        credentials.uid
    };
    #[cfg(target_os = "macos")]
    let uid = {
        let (mut uid, mut gid) = (0, 0);
        ensure!(
            unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0,
            "Host signing peer credentials unavailable"
        );
        uid
    };
    ensure!(
        uid == unsafe { libc::geteuid() },
        "Host signing peer user mismatch"
    );
    Ok(())
}

impl sign::SigningKey for TlsServerSigningKey {
    fn choose_scheme(&self, schemes: &[SignatureScheme]) -> Option<Box<dyn sign::Signer>> {
        schemes
            .contains(&SignatureScheme::ECDSA_NISTP256_SHA256)
            .then(|| Box::new(self.clone()) as Box<dyn sign::Signer>)
    }
    fn public_key(&self) -> Option<rustls::pki_types::SubjectPublicKeyInfoDer<'_>> {
        Some(self.spki.as_slice().into())
    }
    fn algorithm(&self) -> rustls::SignatureAlgorithm {
        rustls::SignatureAlgorithm::ECDSA
    }
}
impl sign::Signer for TlsServerSigningKey {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        self.sign_message(message)
            .map_err(|error| rustls::Error::General(error.to_string()))
    }
    fn scheme(&self) -> SignatureScheme {
        SignatureScheme::ECDSA_NISTP256_SHA256
    }
}
