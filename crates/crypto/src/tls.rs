//! TLS adapters for the same P-256 signing handle used by application proofs.
//! Product owners supply certificate subjects, usages, peer pins and TLS policy.
use crate::custody::P256Signer;
use anyhow::Result;
use p256::pkcs8::EncodePublicKey;
use std::{fmt, sync::Arc};

#[derive(Clone)]
pub struct TlsSigningKey {
    signer: Arc<dyn P256Signer>,
    public_key: [u8; 65],
    spki: Vec<u8>,
}

impl fmt::Debug for TlsSigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TlsSigningKey")
            .field("protection", &self.signer.protection_level())
            .finish_non_exhaustive()
    }
}

impl TlsSigningKey {
    pub fn new(signer: Arc<dyn P256Signer>) -> Result<Self> {
        let public_key = signer.public_key_sec1();
        let key = p256::PublicKey::from_sec1_bytes(&public_key)?;
        let spki = key.to_public_key_der()?.as_bytes().to_vec();
        Ok(Self {
            signer,
            public_key,
            spki,
        })
    }

    fn sign_der(&self, message: &[u8]) -> crate::custody::Result<Vec<u8>> {
        let raw = self.signer.sign_es256(message)?;
        crate::signature_to_der(&raw).map_err(|_| crate::custody::CustodyError::Corrupt)
    }
}

impl rcgen::RemoteKeyPair for TlsSigningKey {
    fn public_key(&self) -> &[u8] {
        &self.public_key
    }
    fn sign(&self, message: &[u8]) -> std::result::Result<Vec<u8>, rcgen::Error> {
        self.sign_der(message)
            .map_err(|_| rcgen::Error::RemoteKeyError)
    }
    fn algorithm(&self) -> &'static rcgen::SignatureAlgorithm {
        &rcgen::PKCS_ECDSA_P256_SHA256
    }
}

impl rustls::sign::SigningKey for TlsSigningKey {
    fn choose_scheme(
        &self,
        offered: &[rustls::SignatureScheme],
    ) -> Option<Box<dyn rustls::sign::Signer>> {
        offered
            .contains(&rustls::SignatureScheme::ECDSA_NISTP256_SHA256)
            .then(|| Box::new(self.clone()) as Box<dyn rustls::sign::Signer>)
    }
    fn public_key(&self) -> Option<rustls::pki_types::SubjectPublicKeyInfoDer<'_>> {
        Some(self.spki.as_slice().into())
    }
    fn algorithm(&self) -> rustls::SignatureAlgorithm {
        rustls::SignatureAlgorithm::ECDSA
    }
}

impl rustls::sign::Signer for TlsSigningKey {
    fn sign(&self, message: &[u8]) -> std::result::Result<Vec<u8>, rustls::Error> {
        self.sign_der(message)
            .map_err(|error| rustls::Error::Other(rustls::OtherError(Arc::new(error))))
    }
    fn scheme(&self) -> rustls::SignatureScheme {
        rustls::SignatureScheme::ECDSA_NISTP256_SHA256
    }
}
