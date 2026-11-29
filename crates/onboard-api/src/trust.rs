//! Canonical trust-data checks and digest. No signature, time bootstrap, storage
//! or KMS custody is implemented by structural validation in this leaf crate.
use crate::{hex, Environment, MAX_SAFE_TIMESTAMP, PROTOCOL_VERSION};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const ROOT_PROOF_TYPE: &str = "meow-trust-root+jws";
pub const SIGNER_PROOF_TYPE: &str = "meow-trust-signer+jws";
pub const CURRENT_PROOF_TYPE: &str = "meow-trust-current+jws";
pub const MAX_BUSINESS_KEYS: usize = 8;
pub const MAX_METADATA_PROOF: usize = 4096;
pub const MAX_SNAPSHOT_PROOF: usize = 12_288;
pub const MAX_TRUST_DECODED_BYTES: usize = 192 + 8192 + 512;
pub const MAX_LIVE_LIFETIME_MS: u64 = 60_000;

/// Borrowed facts from the actual protected trust record, not a wire request.
/// Retain signer/key-set floors even while their old root is no longer active.
pub struct TrustContext<'a> {
    pub environment: Environment,
    pub root_version: u64,
    pub root_kid: &'a str,
    pub signer: Option<&'a SignerManifest>,
    pub key_set: Option<KeySetFloor<'a>>,
}

#[derive(Clone, Copy)]
pub struct KeySetFloor<'a> {
    pub version: u64,
    pub digest: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RsaPublicKey {
    pub kty: String,
    pub kid: String,
    pub n: String,
    pub e: String,
}

impl RsaPublicKey {
    pub fn thumbprint(&self) -> Result<String, &'static str> {
        if self.kty != "RSA" || self.e != "AQAB" || !(342..=683).contains(&self.n.len()) {
            return Err("unsupported refresh RSA key");
        }
        let modulus = URL_SAFE_NO_PAD
            .decode(&self.n)
            .map_err(|_| "invalid refresh RSA modulus")?;
        let bits = modulus.len() * 8 - modulus.first().map_or(8, |v| v.leading_zeros() as usize);
        if !(2048..=4096).contains(&bits)
            || modulus[0] == 0
            || modulus.last().is_none_or(|v| v & 1 == 0)
            || URL_SAFE_NO_PAD.encode(&modulus) != self.n
        {
            return Err("invalid or nonminimal refresh RSA modulus");
        }
        // All interpolated bytes were constrained above; these are exactly the
        // RFC 7638 lexicographically ordered required RSA JWK members.
        let canonical = format!(r#"{{"e":"AQAB","kty":"RSA","n":"{}"}}"#, self.n);
        Ok(URL_SAFE_NO_PAD.encode(Sha256::digest(canonical.as_bytes())))
    }

    /// This checks projection shape and thumbprint, not RSA signature validity.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.kid != self.thumbprint()? {
            return Err("substituted refresh RSA thumbprint");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RootTransition {
    pub protocol_version: u32,
    pub environment: Environment,
    pub from_version: u64,
    pub to_version: u64,
    pub key: RsaPublicKey,
}

fn version(v: u64) -> bool {
    (1..=MAX_SAFE_TIMESTAMP).contains(&v)
}

impl RootTransition {
    /// Verify BOTH signatures over identical payload bytes before invoking this
    /// check. The expected version/key come from the actual protected store.
    pub fn validate(
        &self,
        environment: Environment,
        current_version: u64,
        current_kid: &str,
    ) -> Result<(), &'static str> {
        self.key.validate()?;
        if self.protocol_version != PROTOCOL_VERSION
            || self.environment != environment
            || !version(current_version)
            || self.from_version != current_version
            || !version(self.to_version)
            || self.from_version.checked_add(1) != Some(self.to_version)
            || self.key.kid == current_kid
        {
            return Err("invalid management-root transition");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignerManifest {
    pub protocol_version: u32,
    pub environment: Environment,
    pub root_version: u64,
    pub signer_version: u64,
    pub key: RsaPublicKey,
}

impl SignerManifest {
    /// Signature/floor-content checks and atomic installation belong to the
    /// protected verifier. A valid shape does not make a signer current.
    fn validate_shape(&self) -> Result<(), &'static str> {
        self.key.validate()?;
        if self.protocol_version != PROTOCOL_VERSION
            || !version(self.root_version)
            || !version(self.signer_version)
        {
            return Err("invalid refresh signer manifest");
        }
        Ok(())
    }

    pub fn validate(&self, context: &TrustContext<'_>) -> Result<(), &'static str> {
        self.validate_shape()?;
        if self.environment != context.environment
            || !version(context.root_version)
            || self.root_version != context.root_version
            || self.key.kid == context.root_kid
        {
            return Err("substituted refresh signer authority");
        }
        if let Some(previous) = context.signer {
            previous.validate_shape()?;
            if previous.environment != context.environment
                || previous.root_version > context.root_version
                || self.signer_version < previous.signer_version
                || (self.signer_version == previous.signer_version && self != previous)
            {
                return Err("refresh signer rollback or same-version equivocation");
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrustSnapshot {
    pub protocol_version: u32,
    pub environment: Environment,
    pub root_version: u64,
    pub signer_version: u64,
    pub key_set_version: u64,
    pub device_nonce: String,
    pub keys: Vec<RsaPublicKey>,
    pub key_set_digest: String,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
}

impl TrustSnapshot {
    pub fn digest(&self) -> Result<String, &'static str> {
        if !version(self.key_set_version)
            || self.keys.is_empty()
            || self.keys.len() > MAX_BUSINESS_KEYS
        {
            return Err("invalid complete business-key projection");
        }
        for (index, key) in self.keys.iter().enumerate() {
            key.validate()?;
            if index > 0 && self.keys[index - 1].kid >= key.kid {
                return Err("business keys must be unique and sorted");
            }
        }
        let mut hash = Sha256::new();
        let mut part = |s: &str| {
            hash.update((s.len() as u32).to_be_bytes());
            hash.update(s.as_bytes());
        };
        part("meow.onboard.business-keys.v1");
        part(match self.environment {
            Environment::Prod => "prod",
            Environment::Dev => "dev",
            Environment::E2e => "e2e",
        });
        part(&self.key_set_version.to_string());
        for key in &self.keys {
            part(&key.kid);
            part(&key.n);
            part(&key.e);
        }
        Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }

    /// Only validates signed payload relationships. A caller MUST first verify
    /// its refresh signature, then measure RTT, compare protected floors and
    /// enforce same-version content and the one-attempt live-verdict boundary.
    /// No prior wall clock is required here; this does not itself set a clock.
    pub fn validate(
        &self,
        context: &TrustContext<'_>,
        device_nonce: &str,
    ) -> Result<(), &'static str> {
        let signer = context.signer.ok_or("no authenticated refresh signer")?;
        // After root progress, an old-root manifest is a retained floor only.
        signer.validate(context)?;
        if self.protocol_version != PROTOCOL_VERSION
            || self.environment != context.environment
            || self.root_version != context.root_version
            || self.signer_version != signer.signer_version
            || !hex(device_nonce, 32)
            || self.device_nonce != device_nonce
            || !hex(&self.key_set_digest, 64)
            || self.key_set_digest != self.digest()?
            || self.issued_at_ms == 0
            || self.expires_at_ms > MAX_SAFE_TIMESTAMP
            || self.expires_at_ms <= self.issued_at_ms
            || self.expires_at_ms - self.issued_at_ms > MAX_LIVE_LIFETIME_MS
        {
            return Err("invalid or substituted live trust snapshot");
        }
        if self
            .keys
            .iter()
            .any(|k| k.kid == context.root_kid || k.kid == signer.key.kid)
        {
            return Err("trust maintenance keys cannot be business keys");
        }
        if let Some(floor) = context.key_set {
            if !version(floor.version)
                || !hex(floor.digest, 64)
                || self.key_set_version < floor.version
                || (self.key_set_version == floor.version && self.key_set_digest != floor.digest)
            {
                return Err("business-key rollback or same-version equivocation");
            }
        }
        Ok(())
    }
}
