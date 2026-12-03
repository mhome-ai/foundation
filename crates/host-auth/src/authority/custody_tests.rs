use super::*;
use mhome_crypto::custody::{CustodyError, ProtectionLevel};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Condvar, Mutex as StdMutex,
};

async fn open(
    root: &std::path::Path,
    signer: Arc<dyn P256Signer>,
    access: StateAccess,
) -> Result<Arc<Authority>> {
    Authority::open(
        root.into(),
        "fixture-host".into(),
        HostMode::Admin,
        RuntimeEnv::Prod,
        "https://127.0.0.1:1/api/v1",
        signer,
        access,
    )
    .await
}
fn request() -> ChallengeRequest {
    ChallengeRequest {
        probe_id: random_id(),
        exchange_key_hash: None,
    }
}

#[tokio::test]
async fn state_contains_only_public_identity_and_open_never_initializes() {
    let root = tempfile::tempdir().unwrap();
    let signer = Arc::new(new_key());
    assert!(open(root.path(), signer.clone(), StateAccess::Open)
        .await
        .is_err());
    assert!(!root.path().join("identity.json").exists());
    let host = open(root.path(), signer.clone(), StateAccess::Initialize)
        .await
        .unwrap();
    let bytes = std::fs::read(root.path().join("identity.json")).unwrap();
    let state: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(state["host_key_id"], key_id(signer.verifying_key()));
    assert!(state.get("private_key").is_none());
    assert!(!root.path().join(crate::tls::KEY_FILE).exists());
    assert!(!root.path().join(crate::tls::CERT_FILE).exists());
    assert!(open(root.path(), signer.clone(), StateAccess::Initialize)
        .await
        .is_err());
    assert!(open(root.path(), Arc::new(new_key()), StateAccess::Open)
        .await
        .is_err());
    let resumed = open(root.path(), signer, StateAccess::Open).await.unwrap();
    assert_eq!(resumed.status().unwrap(), host.status().unwrap());
    assert_eq!(
        std::fs::read(root.path().join("identity.json")).unwrap(),
        bytes
    );
}

#[tokio::test]
async fn damaged_or_legacy_state_is_preserved_and_never_converted() {
    for raw in [
        b"null".as_slice(),
        b"{",
        br#"{"host_id":"fixture-host","private_key":"old"}"#,
    ] {
        let root = tempfile::tempdir().unwrap();
        crate::secure_file::write_private_export(&root.path().join("identity.json"), raw).unwrap();
        for access in [StateAccess::Initialize, StateAccess::Open] {
            assert!(open(root.path(), Arc::new(new_key()), access)
                .await
                .is_err());
            assert_eq!(
                std::fs::read(root.path().join("identity.json")).unwrap(),
                raw
            );
        }
    }
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join(crate::tls::KEY_FILE),
        "retained old export",
    )
    .unwrap();
    assert!(
        open(root.path(), Arc::new(new_key()), StateAccess::Initialize)
            .await
            .is_err()
    );
    assert!(!root.path().join("identity.json").exists());
    assert_eq!(
        std::fs::read_to_string(root.path().join(crate::tls::KEY_FILE)).unwrap(),
        "retained old export"
    );
}

struct Handle {
    key: mhome_crypto::SigningKey,
    fail: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}
impl P256Signer for Handle {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.key.public_key_sec1()
    }
    fn sign_es256(&self, message: &[u8]) -> mhome_crypto::custody::Result<[u8; 64]> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            return Err(CustodyError::Unavailable);
        }
        self.key.sign_es256(message)
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::Ephemeral
    }
}

#[tokio::test]
async fn actual_proofs_use_the_injected_handle_and_failure_does_not_replace_identity() {
    let root = tempfile::tempdir().unwrap();
    let fail = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let handle = Arc::new(Handle {
        key: new_key(),
        fail: fail.clone(),
        calls: calls.clone(),
    });
    let public = VerifyingKey::from_sec1_bytes(&handle.public_key_sec1()).unwrap();
    let host = open(root.path(), handle, StateAccess::Initialize)
        .await
        .unwrap();
    let status = host.status().unwrap();
    let bytes = std::fs::read(root.path().join("identity.json")).unwrap();
    let proof = host.challenge("fixture".into(), request()).await.unwrap();
    let decoded: HostChallenge = verify_jws(&public, CHALLENGE_TYPE, &proof).unwrap();
    assert_eq!(decoded.status, status);
    use core_api::plugin_preview::{PluginPreviewProof, PLUGIN_PREVIEW_PROOF_TYPE};
    let proof = host.plugin_preview_proof("a".repeat(64)).await.unwrap();
    let decoded: PluginPreviewProof =
        verify_jws(&public, PLUGIN_PREVIEW_PROOF_TYPE, &proof).unwrap();
    assert_eq!(decoded.host_id, "fixture-host");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    fail.store(true, Ordering::SeqCst);
    assert!(host.challenge("fixture".into(), request()).await.is_err());
    assert!(host.plugin_preview_proof("a".repeat(64)).await.is_err());
    assert_eq!(host.status().unwrap(), status);
    assert_eq!(
        std::fs::read(root.path().join("identity.json")).unwrap(),
        bytes
    );
    assert!(!root.path().join(crate::tls::KEY_FILE).exists());
}

struct BlockedHandle {
    key: mhome_crypto::SigningKey,
    entered: Arc<AtomicBool>,
    release: Arc<(StdMutex<bool>, Condvar)>,
    dropped: Arc<AtomicBool>,
}
impl Drop for BlockedHandle {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}
impl P256Signer for BlockedHandle {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.key.public_key_sec1()
    }
    fn sign_es256(&self, message: &[u8]) -> mhome_crypto::custody::Result<[u8; 64]> {
        self.entered.store(true, Ordering::SeqCst);
        let (lock, changed) = &*self.release;
        let ready = lock.lock().unwrap();
        let ready = changed
            .wait_timeout_while(ready, std::time::Duration::from_secs(5), |ready| !*ready)
            .unwrap();
        if !*ready.0 {
            return Err(CustodyError::Unavailable);
        }
        self.key.sign_es256(message)
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::Ephemeral
    }
}

#[tokio::test(flavor = "current_thread")]
async fn cancelled_signing_keeps_the_key_owner_alive_without_blocking_the_executor() {
    let root = tempfile::tempdir().unwrap();
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new((StdMutex::new(false), Condvar::new()));
    let dropped = Arc::new(AtomicBool::new(false));
    let host = open(
        root.path(),
        Arc::new(BlockedHandle {
            key: new_key(),
            entered: entered.clone(),
            release: release.clone(),
            dropped: dropped.clone(),
        }),
        StateAccess::Initialize,
    )
    .await
    .unwrap();
    let worker = tokio::spawn(async move { host.challenge("fixture".into(), request()).await });
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while !entered.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    assert!(!dropped.load(Ordering::SeqCst));
    *release.0.lock().unwrap() = true;
    release.1.notify_all();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while !dropped.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn cancelled_acl_mutation_retains_the_owner_until_durable_commit() {
    let root = tempfile::tempdir().unwrap();
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new((StdMutex::new(false), Condvar::new()));
    let dropped = Arc::new(AtomicBool::new(false));
    let host = open(
        root.path(),
        Arc::new(BlockedHandle {
            key: new_key(),
            entered: entered.clone(),
            release: release.clone(),
            dropped: dropped.clone(),
        }),
        StateAccess::Initialize,
    )
    .await
    .unwrap();
    let worker_entered = entered.clone();
    let worker_release = release.clone();
    let worker = tokio::spawn(async move {
        host.mutate(move |state| {
            worker_entered.store(true, Ordering::SeqCst);
            let (lock, changed) = &*worker_release;
            let ready = changed
                .wait_timeout_while(
                    lock.lock().unwrap(),
                    std::time::Duration::from_secs(5),
                    |ready| !*ready,
                )
                .unwrap();
            ensure!(*ready.0, "fixture release timed out");
            state.administrator_profiles.insert(
                "fixture".into(),
                AdministratorProfile {
                    display_name: "Finished after cancellation".into(),
                    email: "fixture@example.invalid".into(),
                },
            );
            Ok(())
        })
        .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while !entered.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    assert!(!dropped.load(Ordering::SeqCst));
    *release.0.lock().unwrap() = true;
    release.1.notify_all();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while !dropped.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let state: AuthorityState =
        crate::secure_file::read_snapshot(&root.path().join("identity.json")).unwrap();
    assert_eq!(
        state.administrator_profiles["fixture"].display_name,
        "Finished after cancellation"
    );
}
