//! LAN TLS authenticates a Host P-256 key, not an IP address or a public CA.
//! Certificates are containers for that key; their dates are not an offline
//! authorization lease. TLS CertificateVerify is always verified by rustls.
#[cfg(all(
    feature = "tls-broker",
    any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        windows
    )
))]
pub mod broker;
#[cfg(feature = "tls-server")]
mod handshake;
use crate::signatures::{public_key, verifying_key};
use anyhow::{ensure, Context, Result};
use core_api::host::auth::PublicKey;
use p256::{ecdsa::SigningKey, pkcs8::EncodePrivateKey};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{ring, verify_tls13_signature},
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer, ServerName, UnixTime},
    ClientConfig, DigitallySignedStruct, Error, ServerConfig, SignatureScheme,
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub const CERT_FILE: &str = "host-cert.pem";
pub const KEY_FILE: &str = "host-key.pem";

/// Generate from the existing Host identity; never generate a second identity.
pub fn certificate(key: &SigningKey) -> Result<(String, String)> {
    let pem = key.to_pkcs8_pem(p256::pkcs8::LineEnding::LF)?.to_string();
    let pair = rcgen::KeyPair::from_pem(&pem)?;
    Ok((certificate_parameters()?.self_signed(&pair)?.pem(), pem))
}

/// Create only the public certificate from an existing platform signing handle.
/// This may call a blocking OS store; invoke it on the owner's blocking worker.
pub fn certificate_with_signer(
    signer: Arc<dyn mhome_crypto::custody::P256Signer>,
) -> Result<String> {
    let pair =
        rcgen::KeyPair::from_remote(Box::new(mhome_crypto::tls::TlsSigningKey::new(signer)?))?;
    Ok(certificate_parameters()?.self_signed(&pair)?.pem())
}

fn certificate_parameters() -> Result<rcgen::CertificateParams> {
    let mut params = rcgen::CertificateParams::new(vec!["meow-host.local".into()])?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "MeowLink Host");
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    Ok(params)
}

/// Child services validate the public snapshot created by their Host. They never
/// initialize/repair Host state or read private material. The subsequent TLS
/// handshake proves that the owning Host broker still holds the matching key.
pub fn require_host_identity(root: &Path, host_id: &str) -> Result<()> {
    let state: serde_json::Value = crate::secure_file::read_snapshot(&root.join("identity.json"))?;
    let public = load_public_key(root)?;
    let id = crate::signatures::key_id(&verifying_key(&public)?);
    ensure!(
        !host_id.is_empty()
            && state["host_id"].as_str() == Some(host_id)
            && state["host_key_id"].as_str() == Some(id.as_str())
            && state.get("private_key").is_none(),
        "Host identity mismatch or unsupported Host identity state"
    );
    Ok(())
}

pub fn certificate_public_key(der: &[u8]) -> Result<PublicKey> {
    let (rest, cert) = x509_parser::parse_x509_certificate(der)
        .map_err(|_| anyhow::anyhow!("invalid Host certificate"))?;
    ensure!(rest.is_empty(), "trailing certificate data");
    let spki = cert.public_key();
    ensure!(
        spki.algorithm.algorithm.to_id_string() == "1.2.840.10045.2.1",
        "Host certificate must use EC"
    );
    let curve = spki
        .algorithm
        .parameters
        .as_ref()
        .context("missing EC curve")?
        .as_oid()
        .map_err(|_| anyhow::anyhow!("invalid EC curve"))?;
    ensure!(
        curve.to_id_string() == "1.2.840.10045.3.1.7",
        "Host certificate must use P-256"
    );
    let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(&spki.subject_public_key.data)?;
    let usages = cert
        .extended_key_usage()
        .map_err(|_| anyhow::anyhow!("invalid certificate usages"))?;
    ensure!(
        usages.is_some_and(|u| u.value.server_auth),
        "Host certificate must allow server authentication"
    );
    if let Some(usage) = cert
        .key_usage()
        .map_err(|_| anyhow::anyhow!("invalid certificate key usage"))?
    {
        ensure!(
            usage.value.digital_signature(),
            "Host certificate must allow signing"
        );
    }
    Ok(public_key(&key))
}

/// Distinguish a rejected peer identity from an offline or unreachable Host.
/// Consumers surface explicit reauthorization only for certificate failures.
pub fn is_identity_error(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(error) = current {
        if let Some(error) = error.downcast_ref::<rustls::Error>() {
            return matches!(
                error,
                Error::InvalidCertificate(_) | Error::InvalidMessage(_) | Error::PeerMisbehaved(_)
            ) || matches!(error, Error::General(message) if message.starts_with("Host TLS") || message.starts_with("invalid Host TLS"));
        }
        if let Some(io) = error.downcast_ref::<std::io::Error>() {
            if io.get_ref().is_some_and(|inner| is_identity_error(inner)) {
                return true;
            }
        }
        current = error.source();
    }
    false
}

/// A bootstrap pin belongs to ONE explicit operation. Merely observing a key
/// does not make it trusted: callers must authenticate the challenge/cloud grant
/// and call require_key before sending credentials or persisting the pin.
#[derive(Debug, Clone)]
pub struct PeerPin(Arc<Mutex<Option<PublicKey>>>);

impl PeerPin {
    pub fn trusted(key: PublicKey) -> Result<Self> {
        verifying_key(&key)?;
        Ok(Self(Arc::new(Mutex::new(Some(key)))))
    }

    pub fn bootstrap() -> Self {
        Self(Arc::new(Mutex::new(None)))
    }

    pub fn require_key(&self, trusted: &PublicKey) -> Result<()> {
        let expected = verifying_key(trusted)?;
        let observed = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("Host TLS pin poisoned"))?;
        let observed = observed
            .as_ref()
            .context("Host TLS handshake has not completed")?;
        ensure!(
            verifying_key(observed)? == expected,
            "Host TLS identity mismatch"
        );
        Ok(())
    }

    pub fn config(&self) -> ClientConfig {
        ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("TLS protocols")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(self.clone()))
            .with_no_client_auth()
    }
}

impl ServerCertVerifier for PeerPin {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        let key = certificate_public_key(end.as_ref())
            .map_err(|_| Error::General("invalid Host TLS certificate".into()))?;
        let mut pin = self
            .0
            .lock()
            .map_err(|_| Error::General("Host TLS pin unavailable".into()))?;
        match pin.as_ref() {
            Some(expected) if expected != &key => {
                return Err(Error::General("Host TLS identity mismatch".into()))
            }
            None => *pin = Some(key),
            _ => {}
        }
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _msg: &[u8],
        _cert: &CertificateDer<'_>,
        _sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        Err(Error::General("Host LAN requires TLS 1.3".into()))
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            msg,
            cert,
            sig,
            &ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

pub fn server_config(cert_pem: &[u8], key_pem: &[u8]) -> Result<ServerConfig> {
    let certs = CertificateDer::pem_slice_iter(cert_pem).collect::<Result<Vec<_>, _>>()?;
    let cert = certs.first().context("Host certificate is missing")?;
    certificate_public_key(cert.as_ref())?;
    let key = PrivateKeyDer::pem_slice_iter(key_pem)
        .next()
        .transpose()?
        .context("Host private key is missing")?;
    Ok(
        ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(certs, key)?,
    )
}

/// Configure a Host listener from a public certificate and either a direct
/// platform key handle or the restricted child-service TLS broker handle.
/// Reject missing/mismatched public keys before opening the listener. Use
/// `Listener` for bounded blocking signing during actual TLS handshakes.
pub fn server_config_with_signing_key(
    cert_pem: &[u8],
    key: Arc<dyn rustls::sign::SigningKey>,
) -> Result<ServerConfig> {
    let certs = CertificateDer::pem_slice_iter(cert_pem).collect::<Result<Vec<_>, _>>()?;
    let cert = certs.first().context("Host certificate is missing")?;
    certificate_public_key(cert.as_ref())?;
    let certified = rustls::sign::CertifiedKey::new(certs, key);
    certified.keys_match()?;
    Ok(
        ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(certified))),
    )
}

pub fn load_server(root: &Path) -> Result<ServerConfig> {
    server_config(
        &std::fs::read(root.join(CERT_FILE))?,
        &std::fs::read(root.join(KEY_FILE))?,
    )
}

pub fn load_public_key(root: &Path) -> Result<PublicKey> {
    let pem = std::fs::read(root.join(CERT_FILE))?;
    let cert = CertificateDer::pem_slice_iter(&pem)
        .next()
        .context("Host certificate missing")??;
    certificate_public_key(cert.as_ref())
}

/// Bounded concurrent handshakes: a silent TCP peer must not block every service.
#[cfg(feature = "tls-server")]
pub struct Listener {
    tcp: tokio::net::TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    handshake_slots: Arc<tokio::sync::Semaphore>,
    pending: tokio::task::JoinSet<
        std::io::Result<(
            tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
            std::net::SocketAddr,
        )>,
    >,
}
#[cfg(feature = "tls-server")]
impl Listener {
    pub fn new(tcp: tokio::net::TcpListener, config: ServerConfig) -> Self {
        Self {
            tcp,
            acceptor: tokio_rustls::TlsAcceptor::from(Arc::new(config)),
            handshake_slots: Arc::new(tokio::sync::Semaphore::new(8)),
            pending: tokio::task::JoinSet::new(),
        }
    }
}
#[cfg(feature = "tls-server")]
impl axum::serve::Listener for Listener {
    type Io = tokio_rustls::server::TlsStream<tokio::net::TcpStream>;
    type Addr = std::net::SocketAddr;
    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            tokio::select! {
                result = self.pending.join_next(), if !self.pending.is_empty() => {
                    if let Some(Ok(Ok(ready))) = result { return ready; }
                }
                result = self.tcp.accept(), if self.pending.len() < 128 => {
                    match result {
                        Ok((stream, address)) => {
                            let acceptor = self.acceptor.clone();
                            let slots = self.handshake_slots.clone();
                            self.pending.spawn(async move {
                                let tls = tokio::time::timeout(
                                    std::time::Duration::from_secs(5),
                                    handshake::accept(acceptor, stream, slots),
                                ).await??;
                                Ok((tls, address))
                            });
                        }
                        Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
                    }
                }
            }
        }
    }
    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signatures::new_key;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // Real handshakes verify possession and pinning before application bytes.
    async fn handshake(server: SigningKey, pin: PeerPin) -> bool {
        let (cert, key) = certificate(&server).unwrap();
        handshake_config(server_config(cert.as_bytes(), key.as_bytes()).unwrap(), pin).await
    }
    async fn handshake_config(config: ServerConfig, pin: PeerPin) -> bool {
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (io, _) = listener.accept().await.unwrap();
            if let Ok(mut tls) = acceptor.accept(io).await {
                let _ = tls.write_all(b"ok").await;
            }
        });
        let result = async {
            let io = tokio::net::TcpStream::connect(addr).await?;
            let mut tls = tokio_rustls::TlsConnector::from(Arc::new(pin.config()))
                .connect(
                    ServerName::try_from("192.168.99.42").unwrap().to_owned(),
                    io,
                )
                .await?;
            assert_eq!(
                tls.get_ref().1.protocol_version(),
                Some(rustls::ProtocolVersion::TLSv1_3)
            );
            let mut bytes = [0; 2];
            tls.read_exact(&mut bytes).await?;
            Ok::<_, anyhow::Error>(bytes == *b"ok")
        }
        .await
        .unwrap_or(false);
        task.await.unwrap();
        result
    }
    #[tokio::test]
    async fn pins_key_across_addresses_and_rejects_another_host() {
        let key = new_key();
        let pin = PeerPin::trusted(public_key(key.verifying_key())).unwrap();
        assert!(handshake(key, pin.clone()).await);
        assert!(!handshake(new_key(), pin).await);
    }
    #[tokio::test]
    async fn bootstrap_is_operation_scoped_and_must_match_authenticated_key() {
        let key = new_key();
        let public = public_key(key.verifying_key());
        let pin = PeerPin::bootstrap();
        assert!(pin.require_key(&public).is_err());
        assert!(handshake(key, pin.clone()).await);
        pin.require_key(&public).unwrap();
        assert!(pin
            .require_key(&public_key(new_key().verifying_key()))
            .is_err());
        assert!(!handshake(new_key(), pin).await);
    }
    #[tokio::test]
    async fn host_server_rejects_tls12_only_clients() {
        let key = new_key();
        let pin = PeerPin::trusted(public_key(key.verifying_key())).unwrap();
        let (cert, pem) = certificate(&key).unwrap();
        let server = tokio_rustls::TlsAcceptor::from(Arc::new(
            server_config(cert.as_bytes(), pem.as_bytes()).unwrap(),
        ));
        // Explicit old-protocol fixture, not a runtime fallback.
        let client = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(pin))
            .with_no_client_auth();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(client));
        let (client_io, server_io) = tokio::io::duplex(16384);
        let (accepted, connected) =
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                tokio::join!(
                    server.accept(server_io),
                    connector.connect(ServerName::try_from("meow-host.local").unwrap(), client_io)
                )
            })
            .await
            .unwrap();
        let error = accepted.unwrap_err();
        assert!(
            matches!(
                error
                    .get_ref()
                    .and_then(|error| error.downcast_ref::<Error>()),
                Some(Error::PeerIncompatible(
                    rustls::PeerIncompatible::Tls12NotOfferedOrEnabled
                ))
            ),
            "{error}"
        );
        assert!(!is_identity_error(&connected.unwrap_err()));
    }

    #[test]
    fn child_services_require_public_host_identity_and_never_create_one() {
        let dir = tempfile::tempdir().unwrap();
        assert!(require_host_identity(dir.path(), "host").is_err());
        assert!(!dir.path().join("identity.json").exists());
        let key = Arc::new(new_key());
        let cert = certificate_with_signer(key.clone()).unwrap();
        std::fs::write(dir.path().join(CERT_FILE), &cert).unwrap();
        let id = crate::signatures::key_id(key.verifying_key());
        let store = crate::secure_file::SecureFile::<Option<serde_json::Value>>::new(
            dir.path().join("identity.json"),
        )
        .unwrap();
        let write = |value| {
            store
                .update(|state| {
                    *state = Some(value);
                    Ok(())
                })
                .unwrap()
        };
        assert!(require_host_identity(dir.path(), "host").is_err());
        write(serde_json::json!({"host_id":"host", "host_key_id":id}));
        require_host_identity(dir.path(), "host").unwrap();
        assert!(!dir.path().join(KEY_FILE).exists());
        assert!(require_host_identity(dir.path(), "other").is_err());
        assert!(require_host_identity(dir.path(), "").is_err());
        let other = certificate_with_signer(Arc::new(new_key())).unwrap();
        std::fs::write(dir.path().join(CERT_FILE), other).unwrap();
        assert!(require_host_identity(dir.path(), "host").is_err());
        std::fs::write(dir.path().join(CERT_FILE), cert).unwrap();
        write(serde_json::json!({"host_id":"host", "host_key_id":id, "private_key":"unsupported"}));
        assert!(require_host_identity(dir.path(), "host").is_err());
        std::fs::write(store.path(), b"damaged").unwrap();
        assert!(require_host_identity(dir.path(), "host").is_err());
    }
    #[test]
    fn mismatched_certificate_and_private_key_cannot_start_a_listener() {
        let (cert, _) = certificate(&new_key()).unwrap();
        let (_, key) = certificate(&new_key()).unwrap();
        assert!(server_config(cert.as_bytes(), key.as_bytes()).is_err());
    }

    struct Handle {
        key: SigningKey,
        unavailable: std::sync::atomic::AtomicBool,
        signatures: std::sync::atomic::AtomicUsize,
    }
    impl Handle {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                key: new_key(),
                unavailable: false.into(),
                signatures: 0.into(),
            })
        }
    }
    impl mhome_crypto::custody::P256Signer for Handle {
        fn public_key_sec1(&self) -> [u8; 65] {
            self.key.public_key_sec1()
        }
        fn sign_es256(&self, message: &[u8]) -> mhome_crypto::custody::Result<[u8; 64]> {
            use std::sync::atomic::Ordering::SeqCst;
            if self.unavailable.load(SeqCst) {
                return Err(mhome_crypto::custody::CustodyError::Unavailable);
            }
            self.signatures.fetch_add(1, SeqCst);
            self.key.sign_es256(message)
        }
        fn protection_level(&self) -> mhome_crypto::custody::ProtectionLevel {
            mhome_crypto::custody::ProtectionLevel::Ephemeral
        }
    }

    #[tokio::test]
    async fn host_certificate_and_real_tls13_use_only_the_signing_handle() {
        use std::sync::atomic::Ordering::SeqCst;
        let handle = Handle::new();
        let public = public_key(handle.key.verifying_key());
        let cert = certificate_with_signer(handle.clone()).unwrap();
        let der = CertificateDer::from_pem_slice(cert.as_bytes()).unwrap();
        assert_eq!(certificate_public_key(der.as_ref()).unwrap(), public);
        let signing_key = Arc::new(mhome_crypto::tls::TlsSigningKey::new(handle.clone()).unwrap());
        let config = server_config_with_signing_key(cert.as_bytes(), signing_key).unwrap();
        assert!(handshake_config(config, PeerPin::trusted(public).unwrap()).await);
        assert_eq!(handle.signatures.load(SeqCst), 2);

        // Losing OS access after configuration must fail possession proof,
        // rather than generate a replacement key or select a file-based path.
        handle.unavailable.store(true, SeqCst);
        assert!(certificate_with_signer(handle.clone()).is_err());
        let signing_key = Arc::new(mhome_crypto::tls::TlsSigningKey::new(handle.clone()).unwrap());
        let config = server_config_with_signing_key(cert.as_bytes(), signing_key).unwrap();
        let pin = PeerPin::trusted(public_key(handle.key.verifying_key())).unwrap();
        assert!(!handshake_config(config, pin).await);
        assert_eq!(handle.signatures.load(SeqCst), 2);
    }

    #[test]
    fn handle_config_rejects_missing_certificate_or_a_different_public_key() {
        let original = Handle::new();
        let cert = certificate_with_signer(original).unwrap();
        let other = Arc::new(mhome_crypto::tls::TlsSigningKey::new(Handle::new()).unwrap());
        assert!(server_config_with_signing_key(cert.as_bytes(), other.clone()).is_err());
        assert!(server_config_with_signing_key(b"", other).is_err());
    }
}
