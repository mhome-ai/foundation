//! Platform-owned custody ports. These interfaces do not select a backend,
//! initialize an installation, recover a lost identity or grant authorization.
use std::{fmt, sync::Arc};
use zeroize::Zeroizing;

/// The protection actually supplied by an adapter, not a requested preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectionLevel {
    /// Volatile keys used by a handshake or an explicit test fixture.
    Ephemeral,
    /// Unattended software storage protected by the service account's access
    /// controls. This does not promise encryption or resistance to extraction.
    ServiceAccount,
    /// OS-protected storage; not necessarily a hardware-backed signing key.
    OperatingSystem,
    /// A qualified hardware-backed nonexportable signing key.
    Hardware,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustodyError {
    NotFound,
    AlreadyExists,
    Unavailable,
    Corrupt,
    InvalidInput,
}

impl fmt::Display for CustodyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFound => "credential does not exist",
            Self::AlreadyExists => "credential already exists",
            Self::Unavailable => "credential store is unavailable",
            Self::Corrupt => "credential is unusable",
            Self::InvalidInput => "invalid credential request",
        })
    }
}
impl std::error::Error for CustodyError {}
pub type Result<T> = std::result::Result<T, CustodyError>;

/// A non-secret, purpose-scoped storage reference. Adapters must preserve both
/// components; they must never interpret them as filesystem paths.
/// File adapters use separate validated directory components or an unambiguous
/// bounded digest, not a concatenation that may exceed filesystem name limits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CredentialRef {
    namespace: String,
    name: String,
}

impl CredentialRef {
    pub fn new(namespace: &str, name: &str) -> Result<Self> {
        if !valid(namespace) || !valid(name) {
            return Err(CustodyError::InvalidInput);
        }
        Ok(Self {
            namespace: namespace.into(),
            name: name.into(),
        })
    }
    pub fn namespace(&self) -> &str {
        &self.namespace
    }
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Namespace grammar is identical for single-record and explicit reset calls.
pub fn validate_namespace(namespace: &str) -> Result<()> {
    if valid(namespace) {
        Ok(())
    } else {
        Err(CustodyError::InvalidInput)
    }
}

fn valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A stable P-256 key handle. The public point must remain unchanged for the
/// handle's lifetime. Sign the message with SHA-256 exactly once and return
/// raw R||S (64 bytes), never DER or a signature over an implicit second hash.
/// No method exports private key material. Platform calls may block; async
/// callers must use their blocking worker boundary. Implementations must never
/// re-enter an async runtime with block_on. A handle's protection_level is the
/// authority for that key; the store reports its minimum guaranteed protection.
pub trait P256Signer: Send + Sync {
    fn public_key_sec1(&self) -> [u8; 65];
    fn sign_es256(&self, message: &[u8]) -> Result<[u8; 64]>;
    fn protection_level(&self) -> ProtectionLevel;
}

impl P256Signer for crate::SigningKey {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.verifying_key()
            .to_sec1_point(false)
            .as_bytes()
            .try_into()
            .expect("uncompressed P-256 point")
    }
    fn sign_es256(&self, message: &[u8]) -> Result<[u8; 64]> {
        use p256::ecdsa::signature::Signer;
        let signature: p256::ecdsa::Signature = self.sign(message);
        Ok(signature.to_bytes().into())
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::Ephemeral
    }
}

/// Creation must be atomic and must not replace an existing reference. Open is
/// strictly read-only: a missing, locked or damaged key never creates a new one.
/// Delete is explicit and idempotent. Owners must release cached handles before
/// reset; deletion need not invalidate handles already opened by another process.
/// Explicit delete must also remove corrupt values without first decoding them;
/// unavailable storage remains an error. An adapter is scoped to one installation
/// before applying these logical namespaces, including distinct Dev/E2E stores.
pub trait P256KeyStore: Send + Sync {
    fn create(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>>;
    fn open(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>>;
    fn delete(&self, reference: &CredentialRef) -> Result<()>;
    /// Explicit owner-authorized reset only, never automatic orphan collection
    /// based on absent/unreadable database rows. Validate the namespace, stop its
    /// writers and preserve other namespaces. Partial failure returns an error;
    /// retry is idempotent and must finish even when individual values are corrupt.
    fn delete_namespace(&self, namespace: &str) -> Result<()>;
    /// Minimum supplied by this backend, with no silent fallback below it.
    fn protection_level(&self) -> ProtectionLevel;
}

pub const MAX_SECRET_BYTES: usize = 1024 * 1024;

/// Store one bounded atomic credential value. Only confirmed absence yields
/// None; locked/unavailable/corrupt storage is an error. Put preserves the old
/// value on failure before commit; a failure after durable commit may leave the
/// new value, so operation owners must reconcile uncertain writes. No fallback,
/// automatic deletion or identity recreation is permitted by this interface.
/// Empty values are allowed and are distinct from absence. Oversized put returns
/// InvalidInput; oversized persisted data returns Corrupt without reading it in
/// full. Explicit deletion removes corrupt records too; it never requires get.
pub trait SecretStore: Send + Sync {
    fn get(&self, reference: &CredentialRef) -> Result<Option<Zeroizing<Vec<u8>>>>;
    fn put(&self, reference: &CredentialRef, value: &[u8]) -> Result<()>;
    fn delete(&self, reference: &CredentialRef) -> Result<()>;
    /// Same explicit reset and partial-failure contract as P256KeyStore.
    fn delete_namespace(&self, namespace: &str) -> Result<()>;
    fn protection_level(&self) -> ProtectionLevel;
}

/// A separate capability for the installation owner, never an ordinary runtime
/// credential operation. After stopping and draining every writer/handle, the
/// owner holds its stable installation lease throughout credential AND product
/// data deletion. This removes only this adapter's installation, across purposes,
/// without requiring a readable business database or decoding stored secrets.
/// Partial failure is an error; the owner's durable reset intent must remain so
/// retry can finish. Missing credentials are success; unavailable storage is not.
pub trait InstallationReset: Send + Sync {
    fn delete_installation(&self) -> Result<()>;
}
