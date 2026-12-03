//! Explicit software custody for unattended service/container installations.
//!
//! The installation owner supplies an existing private directory on persistent
//! storage. This adapter never selects itself as a fallback for an unavailable
//! OS keystore. It provides account permissions, not encryption or protection
//! from the same account, root, offline extraction or volume rollback.
use crate::custody::{
    validate_namespace, CredentialRef, CustodyError, P256KeyStore, P256Signer, ProtectionLevel,
    Result, SecretStore, MAX_SECRET_BYTES,
};
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags, RenameFlags};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};
use zeroize::Zeroizing;

/// An installation-scoped directory handle. Entries are resolved relative to
/// this handle, even if an ancestor pathname is renamed while the process runs.
/// Callers own the directory's placement and lifetime, stop writers before
/// reset, and must never share it across Dev/E2E/production installations.
pub struct ServiceAccountStore {
    directory: File,
}

impl ServiceAccountStore {
    /// Open only. A missing/unsafe directory is an error, never initialization.
    /// The final path component must not be a symlink; parent resolution belongs
    /// to the installation's trusted path configuration. Mode must be 0700 and
    /// owner must be the effective service account (also when running as root).
    pub fn open_directory(path: &Path) -> Result<Self> {
        let fd = fs::open(
            path,
            OFlags::RDONLY
                | OFlags::DIRECTORY
                | OFlags::NOFOLLOW
                | OFlags::CLOEXEC
                | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(unavailable)?;
        let store = Self {
            directory: fd.into(),
        };
        store.check_directory()?;
        Ok(store)
    }

    fn check_directory(&self) -> Result<()> {
        let stat = fs::fstat(&self.directory).map_err(unavailable)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::Directory
            || stat.st_uid != rustix::process::geteuid().as_raw()
            || stat.st_mode & 0o7777 != 0o700
            || stat.st_nlink == 0
        {
            return Err(CustodyError::Unavailable);
        }
        Ok(())
    }

    fn read(&self, name: &str, max: usize) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.check_directory()?;
        let fd = match fs::openat(
            &self.directory,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(rustix::io::Errno::NOENT) => return Ok(None),
            Err(rustix::io::Errno::LOOP) => return Err(CustodyError::Corrupt),
            Err(_) => return Err(CustodyError::Unavailable),
        };
        let mut file = File::from(fd);
        let stat = fs::fstat(&file).map_err(unavailable)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
            || stat.st_uid != rustix::process::geteuid().as_raw()
            || stat.st_mode & 0o7777 != 0o600
            // Atomic replacement may unlink an already-open snapshot. Zero
            // links is valid here; additional links could expose the secret.
            || stat.st_nlink > 1
            || stat.st_size < 0
            || stat.st_size as u64 > max as u64
        {
            return Err(CustodyError::Corrupt);
        }
        // Do not grow a secret Vec: reallocation could leave an unzeroized
        // earlier allocation behind. Atomic snapshots have a fixed length.
        let mut bytes = Zeroizing::new(vec![0; stat.st_size as usize]);
        file.read_exact(&mut bytes).map_err(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                CustodyError::Corrupt
            } else {
                CustodyError::Unavailable
            }
        })?;
        let mut extra = Zeroizing::new([0u8; 1]);
        if file.read(extra.as_mut()).map_err(unavailable)? != 0 {
            return Err(CustodyError::Corrupt);
        }
        Ok(Some(bytes))
    }

    fn write(&self, name: &str, bytes: &[u8], create: bool) -> Result<()> {
        self.check_directory()?;
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(unavailable)?;
        let temp_name = format!("{name}.tmp-{}", hex(&random));
        let fd = fs::openat(
            &self.directory,
            temp_name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(unavailable)?;
        let mut file = File::from(fd);
        let mut renamed = false;
        let result = (|| {
            // Set only this newly created file, never relax an existing entry.
            // A service's restrictive umask must not create unreadable keys.
            fs::fchmod(&file, Mode::RUSR | Mode::WUSR).map_err(unavailable)?;
            file.write_all(bytes).map_err(unavailable)?;
            file.sync_all().map_err(unavailable)?;
            self.check_directory()?;
            // No check-then-replace race: create cannot overwrite even a corrupt
            // existing key, symlink or a concurrent creator's committed value.
            (if create {
                fs::renameat_with(
                    &self.directory,
                    temp_name.as_str(),
                    &self.directory,
                    name,
                    RenameFlags::NOREPLACE,
                )
            } else {
                fs::renameat(&self.directory, temp_name.as_str(), &self.directory, name)
            })
            .map_err(|e| {
                if create && e == rustix::io::Errno::EXIST {
                    CustodyError::AlreadyExists
                } else {
                    CustodyError::Unavailable
                }
            })?;
            renamed = true;
            fs::fsync(&self.directory).map_err(unavailable)
        })();
        // Only our temporary entry is removed. A crash can leave it behind;
        // explicit namespace reset also removes these uncommitted secret bytes.
        if !renamed {
            let _ = fs::unlinkat(&self.directory, temp_name.as_str(), AtFlags::empty());
        }
        result
    }

    fn remove(&self, name: &str) -> Result<()> {
        self.check_directory()?;
        match fs::unlinkat(&self.directory, name, AtFlags::empty()) {
            // Also sync on retry after an earlier unlink whose directory sync
            // failed. Confirmed absence alone does not establish durability.
            Ok(()) | Err(rustix::io::Errno::NOENT) => {
                fs::fsync(&self.directory).map_err(unavailable)
            }
            Err(_) => Err(CustodyError::Unavailable),
        }
    }

    fn reset(&self, namespace: &str, kind: &str) -> Result<()> {
        validate_namespace(namespace)?;
        let prefix = prefix(namespace, kind);
        self.remove_matching(|name| name.starts_with(prefix.as_bytes()))
    }

    fn remove_matching(&self, matches: impl Fn(&[u8]) -> bool) -> Result<()> {
        self.check_directory()?;
        loop {
            // Do not mutate a directory during enumeration. Bound memory and
            // open a fresh stream for each batch; reset requires stopped writers.
            let mut names = Vec::new();
            let entries = Dir::read_from(&self.directory).map_err(unavailable)?;
            for entry in entries {
                let entry = entry.map_err(unavailable)?;
                if matches(entry.file_name().to_bytes()) {
                    names.push(entry.file_name().to_owned());
                    if names.len() == 128 {
                        break;
                    }
                }
            }
            if names.is_empty() {
                return fs::fsync(&self.directory).map_err(unavailable);
            }
            let mut failed = false;
            for name in names {
                match fs::unlinkat(&self.directory, name.as_c_str(), AtFlags::empty()) {
                    Ok(()) | Err(rustix::io::Errno::NOENT) => {}
                    Err(_) => failed = true,
                }
            }
            if failed {
                fs::fsync(&self.directory).map_err(unavailable)?;
                return Err(CustodyError::Unavailable);
            }
        }
    }
}

impl crate::custody::InstallationReset for ServiceAccountStore {
    fn delete_installation(&self) -> Result<()> {
        // This directory belongs to one installation, but its lease and any
        // non-credential metadata must survive. Include interrupted writes and
        // corrupt values without following symlinks or decoding their contents.
        self.remove_matching(is_credential_entry)
    }
}

fn is_credential_entry(name: &[u8]) -> bool {
    let Ok(name) = std::str::from_utf8(name) else {
        return false;
    };
    let mut parts = name.split('.');
    let digest = |v: Option<&str>| {
        v.is_some_and(|v| {
            v.len() == 64
                && v.bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        })
    };
    if !digest(parts.next())
        || !matches!(parts.next(), Some("key" | "secret"))
        || !digest(parts.next())
    {
        return false;
    }
    match parts.next() {
        None => true,
        Some(suffix) => {
            suffix.strip_prefix("tmp-").is_some_and(|v| {
                !v.is_empty()
                    && v.bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            }) && parts.next().is_none()
        }
    }
}

fn unavailable(_: impl std::fmt::Debug) -> CustodyError {
    CustodyError::Unavailable
}
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| {
            [
                DIGITS[(b >> 4) as usize] as char,
                DIGITS[(b & 15) as usize] as char,
            ]
        })
        .collect()
}
fn prefix(namespace: &str, kind: &str) -> String {
    format!("{}.{}.", hex(&Sha256::digest(namespace.as_bytes())), kind)
}
fn entry(reference: &CredentialRef, kind: &str) -> String {
    format!(
        "{}{}",
        prefix(reference.namespace(), kind),
        hex(&Sha256::digest(reference.name().as_bytes()))
    )
}

struct ServiceKey(crate::SigningKey);
impl P256Signer for ServiceKey {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.0.public_key_sec1()
    }
    fn sign_es256(&self, message: &[u8]) -> Result<[u8; 64]> {
        self.0.sign_es256(message)
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::ServiceAccount
    }
}

impl P256KeyStore for ServiceAccountStore {
    fn create(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>> {
        let mut scalar = Zeroizing::new([0u8; 32]);
        // Rejection sampling from the system CSPRNG, not reduction modulo n.
        for _ in 0..16 {
            getrandom::fill(scalar.as_mut()).map_err(unavailable)?;
            if let Ok(key) = crate::SigningKey::from_slice(scalar.as_ref()) {
                let encoded = key.to_pkcs8_der().map_err(unavailable)?;
                self.write(&entry(reference, "key"), encoded.as_bytes(), true)?;
                return Ok(Arc::new(ServiceKey(key)));
            }
        }
        Err(CustodyError::Unavailable)
    }
    fn open(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>> {
        let bytes = self
            .read(&entry(reference, "key"), 512)?
            .ok_or(CustodyError::NotFound)?;
        let key = crate::SigningKey::from_pkcs8_der(&bytes).map_err(|_| CustodyError::Corrupt)?;
        Ok(Arc::new(ServiceKey(key)))
    }
    fn delete(&self, reference: &CredentialRef) -> Result<()> {
        self.remove(&entry(reference, "key"))
    }
    fn delete_namespace(&self, namespace: &str) -> Result<()> {
        self.reset(namespace, "key")
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::ServiceAccount
    }
}

impl SecretStore for ServiceAccountStore {
    fn get(&self, reference: &CredentialRef) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.read(&entry(reference, "secret"), MAX_SECRET_BYTES)
    }
    fn put(&self, reference: &CredentialRef, value: &[u8]) -> Result<()> {
        if value.len() > MAX_SECRET_BYTES {
            return Err(CustodyError::InvalidInput);
        }
        self.write(&entry(reference, "secret"), value, false)
    }
    fn delete(&self, reference: &CredentialRef) -> Result<()> {
        self.remove(&entry(reference, "secret"))
    }
    fn delete_namespace(&self, namespace: &str) -> Result<()> {
        self.reset(namespace, "secret")
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::ServiceAccount
    }
}
