//! Windows Host identity. The key is scoped to this installation in the
//! current user's software KSP. Never import/export a private key or request UI.
use super::{HostIdentity, Lease, KEY_NAME, NAMESPACE};
use anyhow::{ensure, Result};
use core_api::RuntimeEnv;
use fs2::FileExt;
use mhome_crypto::custody::{
    CredentialRef, CustodyError as Error, P256KeyStore, P256Signer, ProtectionLevel,
    Result as CustodyResult,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    ptr,
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::{NTE_BAD_KEYSET, NTE_EXISTS},
    Security::Cryptography::*,
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
};

pub(super) fn prepare_directory(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_dir() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "unsafe Host custody directory"
    );
    crate::windows_security::apply_local_user_dacl(path).map_err(anyhow::Error::msg)
}

pub(super) fn lease(directory: &Path) -> Result<Lease> {
    let file = crate::windows_security::exclusive_lease(&directory.join("owner.lock"))?;
    FileExt::try_lock_exclusive(&file)?;
    Ok(Lease(file))
}

impl HostIdentity {
    /// Select the current Windows user's persisted P-256 key for this workdir.
    pub fn acquire_windows(workdir: &Path, host_id: &str, environment: RuntimeEnv) -> Result<Self> {
        Self::acquire(workdir, host_id, environment, |directory| {
            Ok(Arc::new(HostKey::for_directory(directory)?))
        })
    }
}

struct Handle(NCRYPT_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: all provider/key handles are owned by this wrapper. Successful
        // NCryptDeleteKey consumes its handle and skips this destructor.
        unsafe {
            NCryptFreeObject(self.0);
        }
    }
}

fn success(status: i32) -> CustodyResult<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::Unavailable)
    }
}

// A scoped, single-key adapter. Only the Host identity purpose is supported.
pub(super) struct HostKey {
    name: Vec<u16>,
}

impl HostKey {
    pub(super) fn for_directory(path: &Path) -> Result<Self> {
        let mut digest = Sha256::new();
        for unit in path.canonicalize()?.as_os_str().encode_wide() {
            digest.update(unit.to_le_bytes());
        }
        let name = format!("MeowLink.Host.v1.{:x}\0", digest.finalize())
            .encode_utf16()
            .collect();
        Ok(Self { name })
    }

    fn check(reference: &CredentialRef) -> CustodyResult<()> {
        if reference.namespace() == NAMESPACE && reference.name() == KEY_NAME {
            Ok(())
        } else {
            Err(Error::InvalidInput)
        }
    }

    fn handle(&self, create: bool) -> CustodyResult<Handle> {
        let mut provider = 0;
        let mut handle = 0;
        // SAFETY: all names are NUL-terminated UTF-16, outputs are live until
        // the synchronous calls return. No machine-key or overwrite flag.
        unsafe {
            success(NCryptOpenStorageProvider(
                &mut provider,
                MS_KEY_STORAGE_PROVIDER,
                0,
            ))?;
            let provider = Handle(provider);
            if !create {
                match NCryptOpenKey(
                    provider.0,
                    &mut handle,
                    self.name.as_ptr(),
                    0,
                    NCRYPT_SILENT_FLAG,
                ) {
                    NTE_BAD_KEYSET => return Err(Error::NotFound),
                    status => success(status)?,
                }
                return Ok(Handle(handle));
            }
            let status = NCryptCreatePersistedKey(
                provider.0,
                &mut handle,
                NCRYPT_ECDSA_P256_ALGORITHM,
                self.name.as_ptr(),
                0,
                0,
            );
            if status == NTE_EXISTS {
                return Err(Error::AlreadyExists);
            }
            success(status)?;
            let key = Handle(handle);
            success(NCryptSetProperty(
                key.0,
                NCRYPT_EXPORT_POLICY_PROPERTY,
                0_u32.to_le_bytes().as_ptr(),
                4,
                NCRYPT_SILENT_FLAG,
            ))?;
            let status = NCryptFinalizeKey(key.0, NCRYPT_SILENT_FLAG);
            if status == NTE_EXISTS {
                return Err(Error::AlreadyExists);
            }
            success(status)?;
            Ok(key)
        }
    }

    fn remove(&self) -> CustodyResult<()> {
        let key = match self.handle(false) {
            Err(Error::NotFound) => return Ok(()),
            result => result?,
        };
        // SAFETY: this is an owned CNG key handle, consumed only on success.
        success(unsafe { NCryptDeleteKey(key.0, NCRYPT_SILENT_FLAG) })?;
        std::mem::forget(key);
        Ok(())
    }
}

impl P256KeyStore for HostKey {
    fn create(&self, reference: &CredentialRef) -> CustodyResult<Arc<dyn P256Signer>> {
        Self::check(reference)?;
        Signer::load(self.handle(true)?)
    }
    fn open(&self, reference: &CredentialRef) -> CustodyResult<Arc<dyn P256Signer>> {
        Self::check(reference)?;
        Signer::load(self.handle(false)?)
    }
    fn delete(&self, reference: &CredentialRef) -> CustodyResult<()> {
        Self::check(reference)?;
        self.remove()
    }
    fn delete_namespace(&self, namespace: &str) -> CustodyResult<()> {
        if namespace != NAMESPACE {
            return Err(Error::InvalidInput);
        }
        self.remove()
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::OperatingSystem
    }
}

struct Signer {
    key: Handle,
    public: [u8; 65],
}

impl Signer {
    fn load(key: Handle) -> CustodyResult<Arc<dyn P256Signer>> {
        let mut policy = [0; 4];
        // BCRYPT_ECCKEY_BLOB header followed by big-endian X and Y.
        let mut blob = [0; 8 + 64];
        let mut len = 0;
        // SAFETY: only a public point is requested into fixed buffers with
        // exact byte counts. Read neither buffer before validating its length.
        unsafe {
            success(NCryptGetProperty(
                key.0,
                NCRYPT_EXPORT_POLICY_PROPERTY,
                policy.as_mut_ptr(),
                4,
                &mut len,
                NCRYPT_SILENT_FLAG,
            ))?;
            if len != 4 || policy != [0; 4] {
                return Err(Error::Corrupt);
            }
            success(NCryptExportKey(
                key.0,
                0,
                BCRYPT_ECCPUBLIC_BLOB,
                ptr::null(),
                blob.as_mut_ptr(),
                blob.len() as u32,
                &mut len,
                NCRYPT_SILENT_FLAG,
            ))?;
        }
        if len as usize != blob.len()
            || blob[..4] != BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes()
            || blob[4..8] != 32_u32.to_le_bytes()
        {
            return Err(Error::Corrupt);
        }
        let mut public = [4; 65];
        public[1..].copy_from_slice(&blob[8..]);
        p256::ecdsa::VerifyingKey::from_sec1_bytes(&public).map_err(|_| Error::Corrupt)?;
        Ok(Arc::new(Self { key, public }))
    }
}

impl P256Signer for Signer {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.public
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::OperatingSystem
    }
    fn sign_es256(&self, message: &[u8]) -> CustodyResult<[u8; 64]> {
        let hash = Sha256::digest(message);
        let mut signature = [0; 64];
        let mut len = 0;
        // SAFETY: CNG receives the SHA-256 prehash exactly once and returns
        // fixed-width raw R || S, matching the P256Signer contract.
        success(unsafe {
            NCryptSignHash(
                self.key.0,
                ptr::null(),
                hash.as_ptr(),
                32,
                signature.as_mut_ptr(),
                signature.len() as u32,
                &mut len,
                NCRYPT_SILENT_FLAG,
            )
        })?;
        if len != 64 {
            return Err(Error::Corrupt);
        }
        Ok(signature)
    }
}
