use mhome_crypto::{custody::*, sign_jws_with, verify_jws, SigningKey};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Handle {
    key: SigningKey,
    unavailable: AtomicBool,
    signatures: AtomicUsize,
}
impl Handle {
    fn new() -> Self {
        Self {
            key: SigningKey::from_slice(&[3; 32]).unwrap(),
            unavailable: AtomicBool::new(false),
            signatures: AtomicUsize::new(0),
        }
    }
}
impl P256Signer for Handle {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.key.public_key_sec1()
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::Ephemeral
    }
    fn sign_es256(&self, message: &[u8]) -> Result<[u8; 64]> {
        self.signatures.fetch_add(1, Ordering::SeqCst);
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(CustodyError::Unavailable);
        }
        self.key.sign_es256(message)
    }
}

#[test]
fn jws_uses_one_handle_call_and_preserves_failure() {
    let handle = Handle::new();
    let claims = serde_json::json!({"message":"signed once"});
    let token = sign_jws_with(&handle, "custody-test+jwt", &claims).unwrap();
    let actual: serde_json::Value =
        verify_jws(handle.key.verifying_key(), "custody-test+jwt", &token).unwrap();
    assert_eq!(actual, claims);
    assert_eq!(handle.signatures.load(Ordering::SeqCst), 1);
    handle.unavailable.store(true, Ordering::SeqCst);
    let error = sign_jws_with(&handle, "custody-test+jwt", &claims).unwrap_err();
    assert_eq!(
        error.downcast_ref::<CustodyError>(),
        Some(&CustodyError::Unavailable)
    );
}

#[test]
fn references_cannot_escape_a_namespace_or_encode_paths() {
    for value in [
        "", ".", "..", "/tmp/key", "a/b", "a\\b", "a\0b", "a:b", "a b", "é",
    ] {
        assert_eq!(
            CredentialRef::new(value, "key"),
            Err(CustodyError::InvalidInput)
        );
        assert_eq!(
            CredentialRef::new("hub-identity", value),
            Err(CustodyError::InvalidInput)
        );
    }
    assert!(CredentialRef::new("hub-identity", &"a".repeat(129)).is_err());
    assert!(validate_namespace(&"a".repeat(128)).is_ok());
    assert!(validate_namespace(&"a".repeat(129)).is_err());
    assert!(validate_namespace("../another-installation").is_err());
    let reference = CredentialRef::new("hub-identity", "host_123").unwrap();
    assert_eq!(reference.namespace(), "hub-identity");
    assert_eq!(reference.name(), "host_123");
    assert_ne!(
        reference,
        CredentialRef::new("wave-identity", "host_123").unwrap()
    );
}

#[cfg(feature = "tls")]
#[test]
fn real_tls13_uses_the_handle_without_private_key_export() {
    use rustls::{ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection};
    use std::{io::Cursor, sync::Arc};
    let handle = Arc::new(Handle::new());
    let bridge = mhome_crypto::tls::TlsSigningKey::new(handle.clone()).unwrap();
    let remote = rcgen::KeyPair::from_remote(Box::new(bridge.clone())).unwrap();
    let mut params = rcgen::CertificateParams::new(vec!["custody.test".into()]).unwrap();
    params.serial_number = Some(1u64.into());
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let certificate = params.self_signed(&remote).unwrap().der().clone();
    let certified = rustls::sign::CertifiedKey::new(vec![certificate.clone()], Arc::new(bridge));
    certified.keys_match().unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let server = ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(certified)));
    let mut roots = RootCertStore::empty();
    roots.add(certificate).unwrap();
    let client = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let mut client =
        ClientConnection::new(Arc::new(client), "custody.test".try_into().unwrap()).unwrap();
    let mut server = ServerConnection::new(Arc::new(server)).unwrap();
    for _ in 0..16 {
        let mut wire = Vec::new();
        client.write_tls(&mut wire).unwrap();
        server.read_tls(&mut Cursor::new(wire)).unwrap();
        server.process_new_packets().unwrap();
        let mut wire = Vec::new();
        server.write_tls(&mut wire).unwrap();
        client.read_tls(&mut Cursor::new(wire)).unwrap();
        client.process_new_packets().unwrap();
        if !client.is_handshaking() && !server.is_handshaking() {
            break;
        }
    }
    assert!(!client.is_handshaking() && !server.is_handshaking());
    assert_eq!(
        client.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    assert_eq!(handle.signatures.load(Ordering::SeqCst), 2); // certificate + CertificateVerify
    handle.unavailable.store(true, Ordering::SeqCst);
    let bridge = mhome_crypto::tls::TlsSigningKey::new(handle).unwrap();
    let error = rustls::sign::Signer::sign(&bridge, b"locked handle").unwrap_err();
    let rustls::Error::Other(error) = error else {
        panic!("preserve custody failure")
    };
    assert_eq!(
        error.0.downcast_ref::<CustodyError>(),
        Some(&CustodyError::Unavailable)
    );
    assert!(
        rustls::sign::SigningKey::choose_scheme(&bridge, &[rustls::SignatureScheme::ED25519])
            .is_none()
    );
}
