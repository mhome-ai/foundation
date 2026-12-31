//! Shared installation ownership for native Host products. The product supplies
//! its OS store explicitly; this module never chooses or falls back to a backend.
//! One Host owns one installation key. Its journal records initialization
//! before touching the platform store; a committed identity is never recreated.
//! Every signing handle retains the installation lease, including detached OS work.
#[cfg(unix)]
use anyhow::Context;
use anyhow::{ensure, Result};
use core_api::{host::access::HostMode, RuntimeEnv};
use fs2::FileExt;
use mhome_crypto::custody::{
    CredentialRef, CustodyError, P256KeyStore, P256Signer, ProtectionLevel,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(unix)]
use std::fs::OpenOptions;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{lease, prepare_directory};

const NAMESPACE: &str = "host-identity";
const KEY_NAME: &str = "primary";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    host_id: String,
    environment: RuntimeEnv,
    phase: Phase,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "state", deny_unknown_fields)]
enum Phase {
    Creating,
    Initializing { key_id: String },
    Ready { key_id: String },
}

struct Lease(File);
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}

struct Owner {
    _lease: Lease,
    store: Arc<dyn P256KeyStore>,
    directory: PathBuf,
    authority_root: PathBuf,
    host_id: String,
    environment: RuntimeEnv,
}

pub struct HostIdentity(Arc<Owner>);

struct OwnedSigner {
    signer: Arc<dyn P256Signer>,
    _owner: Arc<Owner>,
}
impl P256Signer for OwnedSigner {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.signer.public_key_sec1()
    }
    fn sign_es256(&self, message: &[u8]) -> mhome_crypto::custody::Result<[u8; 64]> {
        self.signer.sign_es256(message)
    }
    fn protection_level(&self) -> ProtectionLevel {
        self.signer.protection_level()
    }
}

#[cfg(unix)]
pub(crate) fn prepare_directory(path: &Path) -> Result<()> {
    match std::fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(
        meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o7777 == 0o700,
        "unsafe Host custody directory"
    );
    Ok(())
}

#[cfg(unix)]
fn lease(directory: &Path) -> Result<Lease> {
    let path = directory.join("owner.lock");
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK);
    let file = match options.open(&path) {
        Ok(file) => {
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            file
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            options.create_new(false).create(false).open(&path)?
        }
        Err(error) => return Err(error.into()),
    };
    let meta = file.metadata()?;
    ensure!(
        meta.is_file()
            && meta.nlink() == 1
            && meta.uid() == unsafe { libc::geteuid() }
            && meta.mode() & 0o7777 == 0o600,
        "unsafe Host custody lease"
    );
    FileExt::try_lock_exclusive(&file).context("Another Host owns this installation")?;
    Ok(Lease(file))
}

fn present(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

impl HostIdentity {
    pub fn acquire(
        workdir: &Path,
        host_id: &str,
        environment: RuntimeEnv,
        make_store: impl FnOnce(&Path) -> Result<Arc<dyn P256KeyStore>>,
    ) -> Result<Self> {
        ensure!(
            !host_id.is_empty() && host_id != "unknown-host",
            "Host identity unavailable"
        );
        // Client and Host share this container. Its existing 0755 policy is
        // acceptable; only the custody directory and records must be private.
        let security = workdir.join("security");
        #[cfg(windows)]
        prepare_directory(&security)?;
        #[cfg(unix)]
        {
            match std::fs::DirBuilder::new().mode(0o700).create(&security) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
            let meta = std::fs::symlink_metadata(&security)?;
            ensure!(
                meta.is_dir()
                    && meta.uid() == unsafe { libc::geteuid() }
                    && meta.mode() & 0o022 == 0,
                "unsafe shared security directory"
            );
        }
        let directory = workdir.join("security/host-custody");
        prepare_directory(&directory)?;
        let lease = lease(&directory)?;
        let credentials = directory.join("credentials");
        prepare_directory(&credentials)?;
        let store = make_store(&credentials)?;
        Ok(Self(Arc::new(Owner {
            _lease: lease,
            store,
            directory,
            authority_root: workdir.join("security/host"),
            host_id: host_id.into(),
            environment,
        })))
    }

    pub async fn authority(
        &self,
        mode: HostMode,
        cloud: &str,
        binding: PathBuf,
    ) -> Result<Arc<crate::authority::Authority>> {
        let owner = self.0.clone();
        let (signer, access) = tokio::task::spawn_blocking(move || owner.prepare()).await??;
        let root = self.0.authority_root.clone();
        let host_id = self.0.host_id.clone();
        let env = self.0.environment;
        let authority = if mode == HostMode::SpaceDep {
            crate::authority::Authority::open_dependent(
                root, host_id, env, cloud, binding, signer, access,
            )
            .await?
        } else {
            crate::authority::Authority::open(root, host_id, mode, env, cloud, signer, access)
                .await?
        };
        let owner = self.0.clone();
        let id =
            crate::signatures::key_id(&crate::signatures::verifying_key(&authority.public_key())?);
        tokio::task::spawn_blocking(move || owner.save(Phase::Ready { key_id: id })).await??;
        Ok(authority)
    }

    /// First-Hub appliance owner. Uses the same non-exportable signing lease
    /// and identity journal as the Host, without opening a Client binding.
    #[cfg(feature = "appliance")]
    pub async fn appliance(
        &self,
        cloud: &str,
        screen: impl Fn() -> Result<onboard_api::Identity> + Send + 'static,
    ) -> Result<crate::authority::appliance::ApplianceHost> {
        let owner = self.0.clone();
        let (signer, access) = tokio::task::spawn_blocking(move || owner.prepare()).await??;
        let role = crate::authority::appliance::ApplianceHost::open(
            self.0.authority_root.clone(),
            self.0.host_id.clone(),
            self.0.environment,
            cloud,
            signer,
            access,
            screen,
        )
        .await?;
        let key_id = role.authority().component_identity().key_id;
        let owner = self.0.clone();
        tokio::task::spawn_blocking(move || owner.save(Phase::Ready { key_id })).await??;
        Ok(role)
    }

    /// Startup-only, before opening Authority or starting any children. A durable
    /// product reset marker must surround this call and subsequent data cleanup.
    pub async fn reset(self) -> Result<Self> {
        tokio::task::spawn_blocking(move || {
            self.reset_sync()?;
            Ok(self)
        })
        .await?
    }

    fn reset_sync(&self) -> Result<()> {
        ensure!(
            Arc::strong_count(&self.0) == 1,
            "Host signing work has not drained"
        );
        self.0.store.delete_namespace(NAMESPACE)?;
        let path = self.0.directory.join("state.json");
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        #[cfg(unix)]
        File::open(&self.0.directory)?.sync_all()?;
        Ok(())
    }

    pub async fn start_tls(
        &self,
        authority: &crate::authority::Authority,
    ) -> Result<crate::tls::broker::SigningBroker> {
        let signer = authority.tls_signer();
        let root = self.0.authority_root.clone();
        tokio::task::spawn_blocking(move || {
            let certificate = crate::tls::certificate_with_signer(signer)?;
            crate::secure_file::write_private_export(
                &root.join(crate::tls::CERT_FILE),
                certificate.as_bytes(),
            )
        })
        .await??;
        crate::tls::broker::SigningBroker::bind(
            &self.0.authority_root.join("tls.sock"),
            authority.tls_signer(),
        )
    }
}

impl Owner {
    fn record(&self) -> Result<Option<Record>> {
        let path = self.directory.join("state.json");
        if !present(&path)? {
            return Ok(None);
        }
        let record: Record = crate::secure_file::read_snapshot(&path)?;
        ensure!(
            record.version == 1
                && record.host_id == self.host_id
                && record.environment == self.environment,
            "Host custody identity mismatch"
        );
        Ok(Some(record))
    }

    fn save(&self, phase: Phase) -> Result<()> {
        let record = Record {
            version: 1,
            host_id: self.host_id.clone(),
            environment: self.environment,
            phase,
        };
        crate::secure_file::write_private_export(
            &self.directory.join("state.json"),
            &serde_json::to_vec(&record)?,
        )
    }

    fn prepare(self: Arc<Self>) -> Result<(Arc<dyn P256Signer>, crate::authority::StateAccess)> {
        use crate::authority::StateAccess;
        ensure!(
            !present(&self.authority_root.join("host-key.pem"))?,
            "Legacy Host private-key export requires an explicit reset"
        );
        let identity_exists = present(&self.authority_root.join("identity.json"))?;
        let reference = CredentialRef::new(NAMESPACE, KEY_NAME)?;
        let record = self.record()?;
        let phase = match record {
            Some(record) => record.phase,
            None => {
                ensure!(
                    !identity_exists,
                    "Host custody journal is missing; refusing to replace identity"
                );
                match self.store.open(&reference) {
                    Err(CustodyError::NotFound) => {}
                    Ok(_) => anyhow::bail!(
                        "Host key exists without its journal; explicit reset required"
                    ),
                    Err(error) => return Err(error.into()),
                }
                self.save(Phase::Creating)?;
                Phase::Creating
            }
        };
        let signer = match &phase {
            Phase::Creating => {
                ensure!(
                    !identity_exists,
                    "Host identity exists before custody initialization"
                );
                match self.store.open(&reference) {
                    Ok(signer) => signer,
                    Err(CustodyError::NotFound) => self.store.create(&reference)?,
                    Err(error) => return Err(error.into()),
                }
            }
            Phase::Initializing { .. } | Phase::Ready { .. } => self.store.open(&reference)?,
        };
        let public = p256::ecdsa::VerifyingKey::from_sec1_bytes(&signer.public_key_sec1())?;
        let key_id = crate::signatures::key_id(&public);
        let access = match phase {
            Phase::Creating => {
                self.save(Phase::Initializing { key_id })?;
                StateAccess::Initialize
            }
            Phase::Initializing { key_id: expected } => {
                ensure!(key_id == expected, "Host custody key mismatch");
                if identity_exists {
                    StateAccess::Open
                } else {
                    StateAccess::Initialize
                }
            }
            Phase::Ready { key_id: expected } => {
                ensure!(
                    key_id == expected && identity_exists,
                    "Committed Host identity is missing or changed; explicit reset required"
                );
                StateAccess::Open
            }
        };
        prepare_directory(&self.authority_root)?;
        Ok((
            Arc::new(OwnedSigner {
                signer,
                _owner: self,
            }),
            access,
        ))
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux", windows)))]
mod tests {
    use super::*;

    fn try_acquire(path: &Path) -> Result<HostIdentity> {
        try_acquire_as(path, "host-fixture", RuntimeEnv::Dev)
    }

    fn try_acquire_as(path: &Path, id: &str, env: RuntimeEnv) -> Result<HostIdentity> {
        #[cfg(windows)]
        {
            HostIdentity::acquire_windows(path, id, env)
        }

        #[cfg(unix)]
        HostIdentity::acquire(path, id, env, |directory| {
            Ok(Arc::new(
                mhome_crypto::service_account::ServiceAccountStore::open_directory(directory)?,
            ))
        })
    }

    struct Fixture(tempfile::TempDir);
    impl Fixture {
        fn path(&self) -> &Path {
            self.0.path()
        }
    }
    #[cfg(windows)]
    impl Drop for Fixture {
        fn drop(&mut self) {
            // The Windows key lives in the user's KSP, outside the tempdir.
            let directory = self.path().join("security/host-custody/credentials");
            if directory.is_dir() {
                windows::HostKey::for_directory(&directory)
                    .unwrap()
                    .delete_namespace(NAMESPACE)
                    .unwrap();
            }
        }
    }

    fn acquire(path: &Path) -> HostIdentity {
        try_acquire(path).unwrap()
    }

    async fn authority(owner: &HostIdentity) -> Arc<crate::authority::Authority> {
        owner
            .authority(HostMode::Admin, "https://example.invalid", PathBuf::new())
            .await
            .unwrap()
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_key_is_nonreplaceable_and_reset_is_scoped_to_one_installation() {
        let a = Fixture(tempfile::tempdir().unwrap());
        let b = Fixture(tempfile::tempdir().unwrap());
        let owner = acquire(a.path());
        let other = acquire(b.path());
        let reference = CredentialRef::new(NAMESPACE, KEY_NAME).unwrap();
        let authority_a = authority(&owner).await;
        let key_a = authority_a.public_key();
        let key_b = authority(&other).await.public_key();
        assert_ne!(key_a, key_b);
        assert_eq!(
            authority_a.tls_signer().protection_level(),
            ProtectionLevel::OperatingSystem
        );
        assert!(matches!(
            owner.0.store.create(&reference),
            Err(CustodyError::AlreadyExists)
        ));
        assert!(owner.reset_sync().is_err());
        drop(authority_a);
        owner.reset_sync().unwrap();
        owner.reset_sync().unwrap();
        assert!(matches!(
            owner.0.store.open(&reference),
            Err(CustodyError::NotFound)
        ));
        assert_eq!(authority(&other).await.public_key(), key_b);
    }

    #[tokio::test]
    async fn same_directory_rejects_another_host_or_environment_without_changing_the_key() {
        let dir = Fixture(tempfile::tempdir().unwrap());
        let original = authority(&acquire(dir.path())).await.public_key();
        for (host_id, environment) in [
            ("different-host", RuntimeEnv::Dev),
            ("host-fixture", RuntimeEnv::Prod),
        ] {
            let owner = try_acquire_as(dir.path(), host_id, environment).unwrap();
            assert!(owner.0.clone().prepare().is_err());
        }
        assert_eq!(authority(&acquire(dir.path())).await.public_key(), original);
    }

    #[cfg(feature = "appliance")]
    #[tokio::test]
    async fn appliance_reopens_the_same_installed_key_without_a_client_file() {
        let dir = Fixture(tempfile::tempdir().unwrap());
        let cloud = "https://example.invalid";
        let screen = || anyhow::bail!("no screen attached");
        let owner = acquire(dir.path());
        let driver = owner.appliance(cloud, screen).await.unwrap();
        let first = driver.authority();
        assert!(first.runtime_policy().is_err());
        let key = first.public_key();
        drop(driver);
        drop(owner);
        assert!(try_acquire(dir.path()).is_err());
        drop(first);
        let owner = acquire(dir.path());
        assert!(owner
            .authority(HostMode::SpaceDep, cloud, dir.path().join("screen"))
            .await
            .is_err());
        let reopened = owner.appliance(cloud, screen).await.unwrap();
        assert_eq!(reopened.authority().public_key(), key);
        assert!(reopened.authority().runtime_policy().is_err());
    }

    #[tokio::test]
    async fn restarts_keep_identity_and_write_only_public_authority_state() {
        let dir = Fixture(tempfile::tempdir().unwrap());
        let owner = acquire(dir.path());
        let first = authority(&owner).await;
        let key = first.public_key();
        let identity: serde_json::Value =
            crate::secure_file::read_snapshot(&dir.path().join("security/host/identity.json"))
                .unwrap();
        assert!(identity.get("private_key").is_none());
        assert!(identity.get("host_key_id").is_some());
        assert!(!dir.path().join("security/host/host-key.pem").exists());
        drop(first);
        drop(owner);
        let next = acquire(dir.path());
        assert_eq!(authority(&next).await.public_key(), key);
    }

    #[tokio::test]
    async fn child_tls_uses_the_host_broker_without_private_key_exports() {
        let dir = Fixture(tempfile::tempdir().unwrap());
        let owner = acquire(dir.path());
        let authority = authority(&owner).await;
        let broker = owner.start_tls(&authority).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let listener = crate::tls::Listener::new(
            listener,
            crate::tls::server_config_with_signing_key(
                &std::fs::read(owner.0.authority_root.join(crate::tls::CERT_FILE)).unwrap(),
                Arc::new(
                    crate::tls::broker::TlsServerSigningKey::new(
                        &owner.0.authority_root.join("tls.sock"),
                        &authority.public_key(),
                    )
                    .unwrap(),
                ),
            )
            .unwrap(),
        );
        let stopped = tokio_util::sync::CancellationToken::new();
        let shutdown = stopped.clone();
        let server = tokio::spawn(async move {
            axum::serve(
                listener,
                axum::Router::new().route("/ready", axum::routing::get(|| async { "ready" })),
            )
            .with_graceful_shutdown(shutdown.cancelled_owned())
            .await
            .unwrap();
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .use_preconfigured_tls(
                crate::tls::PeerPin::trusted(authority.public_key())
                    .unwrap()
                    .config(),
            )
            .build()
            .unwrap();
        assert_eq!(
            client
                .get(format!("https://{address}/ready"))
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
            "ready"
        );
        assert!(!owner.0.authority_root.join("host-key.pem").exists());
        assert!(crate::tls::load_server(&owner.0.authority_root).is_err());
        drop(client);
        stopped.cancel();
        server.await.unwrap();
        broker.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn committed_identity_never_recovers_from_missing_or_replaced_key_or_state() {
        for damage in [
            "key",
            "replacement",
            "identity",
            "journal",
            "corrupt",
            "null",
        ] {
            let dir = Fixture(tempfile::tempdir().unwrap());
            let owner = acquire(dir.path());
            let first = authority(&owner).await;
            drop(first);
            let key = CredentialRef::new(NAMESPACE, KEY_NAME).unwrap();
            match damage {
                "key" => owner.0.store.delete(&key).unwrap(),
                "replacement" => {
                    owner.0.store.delete(&key).unwrap();
                    owner.0.store.create(&key).unwrap();
                }
                "identity" => {
                    std::fs::remove_file(dir.path().join("security/host/identity.json")).unwrap()
                }
                "journal" => std::fs::remove_file(owner.0.directory.join("state.json")).unwrap(),
                "corrupt" => {
                    std::fs::write(owner.0.directory.join("state.json"), b"broken").unwrap()
                }
                "null" => std::fs::write(owner.0.directory.join("state.json"), b"null").unwrap(),
                _ => unreachable!(),
            }
            assert!(
                owner
                    .authority(HostMode::Admin, "https://example.invalid", PathBuf::new())
                    .await
                    .is_err(),
                "{damage}"
            );
        }
    }

    #[tokio::test]
    async fn initialization_resumes_with_the_same_key_before_and_after_authority_commit() {
        for after_authority in [false, true] {
            let dir = Fixture(tempfile::tempdir().unwrap());
            let owner = acquire(dir.path());
            let (signer, access) = owner.0.clone().prepare().unwrap();
            let key = signer.public_key_sec1();
            if after_authority {
                crate::authority::Authority::open(
                    owner.0.authority_root.clone(),
                    "host-fixture".into(),
                    HostMode::Admin,
                    RuntimeEnv::Dev,
                    "https://example.invalid",
                    signer.clone(),
                    access,
                )
                .await
                .unwrap();
            }
            drop(signer);
            drop(owner);
            let next = acquire(dir.path());
            assert_eq!(authority(&next).await.tls_signer().public_key_sec1(), key);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reset_requires_all_key_handles_to_drain_and_preserves_other_purposes() {
        let dir = Fixture(tempfile::tempdir().unwrap());
        let owner = acquire(dir.path());
        let other = CredentialRef::new("other-purpose", "fixture").unwrap();
        let other_key = owner.0.store.create(&other).unwrap().public_key_sec1();
        let first = authority(&owner).await;
        let old_key = first.public_key();
        let signer = first.tls_signer();
        drop(first);
        assert!(owner.reset_sync().is_err());
        drop(signer);
        owner.reset_sync().unwrap();
        // The durable factory-reset owner clears Authority only after custody.
        std::fs::remove_dir_all(&owner.0.authority_root).unwrap();
        assert_eq!(
            owner.0.store.open(&other).unwrap().public_key_sec1(),
            other_key
        );
        assert_ne!(authority(&owner).await.public_key(), old_key);
    }

    #[test]
    fn signer_lifetime_retains_installation_ownership_after_owner_drop() {
        let dir = Fixture(tempfile::tempdir().unwrap());
        let owner = acquire(dir.path());
        let (signer, _) = owner.0.clone().prepare().unwrap();
        drop(owner);
        assert!(try_acquire(dir.path()).is_err());
        assert!(signer.sign_es256(b"pending signing worker").is_ok());
        drop(signer);
        acquire(dir.path());
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_lease_and_directory_are_rejected_without_repair() {
        let dir = Fixture(tempfile::tempdir().unwrap());
        let owner = acquire(dir.path());
        let directory = owner.0.directory.clone();
        drop(owner);
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(try_acquire(dir.path()).is_err());
        assert_eq!(std::fs::metadata(&directory).unwrap().mode() & 0o777, 0o755);
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = directory.join("owner.lock");
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(dir.path().join("missing"), &path).unwrap();
        assert!(try_acquire(dir.path()).is_err());
        assert!(!dir.path().join("missing").exists());
    }
}
