#![cfg(all(
    feature = "service-account",
    any(target_os = "linux", target_os = "macos")
))]

use mhome_crypto::{
    custody::{
        CredentialRef, CustodyError, InstallationReset, P256KeyStore, ProtectionLevel, SecretStore,
        MAX_SECRET_BYTES,
    },
    service_account::ServiceAccountStore,
    sign_jws_with, verify_jws, VerifyingKey,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    sync::{Arc, Barrier},
};

fn fixture() -> (tempfile::TempDir, ServiceAccountStore, CredentialRef) {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let store = ServiceAccountStore::open_directory(dir.path()).unwrap();
    (
        dir,
        store,
        CredentialRef::new("hub-identity", "hub-a").unwrap(),
    )
}

#[test]
fn installation_reset_clears_unknown_purposes_corruption_and_partial_writes_but_keeps_leases() {
    let (dir, store, reference) = fixture();
    let (other_dir, other, _) = fixture();
    other.put(&reference, b"other installation").unwrap();
    fs::write(dir.path().join("owner.lock"), b"stable lease inode").unwrap();
    fs::write(dir.path().join("metadata.json"), b"owner metadata").unwrap();
    for i in 0..260 {
        let reference = CredentialRef::new(&format!("unknown-purpose-{i}"), "credential").unwrap();
        raw(
            dir.path(),
            &reference,
            if i % 2 == 0 { "key" } else { "secret" },
            b"corrupt",
        );
    }
    let partial = format!("{}.tmp-{}", filename(&reference, "secret"), "1".repeat(32));
    fs::write(dir.path().join(partial), b"interrupted secret write").unwrap();
    let external = other_dir.path().join("external");
    fs::write(&external, b"external file").unwrap();
    symlink(&external, dir.path().join(filename(&reference, "key"))).unwrap();
    store.delete_installation().unwrap();
    store.delete_installation().unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert_eq!(
        fs::read(dir.path().join("owner.lock")).unwrap(),
        b"stable lease inode"
    );
    assert_eq!(fs::read(&external).unwrap(), b"external file");
    assert_eq!(
        other.get(&reference).unwrap().unwrap().as_slice(),
        b"other installation"
    );
}

#[test]
fn installation_reset_reports_partial_failure_and_retry_does_not_require_readable_values() {
    let (dir, store, reference) = fixture();
    store.put(&reference, b"secret").unwrap();
    let damaged = dir.path().join(filename(&reference, "key"));
    fs::create_dir(&damaged).unwrap();
    assert_eq!(store.delete_installation(), Err(CustodyError::Unavailable));
    fs::remove_dir(damaged).unwrap();
    store.delete_installation().unwrap();
    assert!(store.get(&reference).unwrap().is_none());
}
fn filename(reference: &CredentialRef, kind: &str) -> String {
    format!(
        "{:x}.{kind}.{:x}",
        Sha256::digest(reference.namespace()),
        Sha256::digest(reference.name())
    )
}
fn raw(dir: &Path, reference: &CredentialRef, kind: &str, bytes: &[u8]) {
    let path = dir.join(filename(reference, kind));
    fs::write(&path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn persistent_key_handles_sign_without_export_and_never_rotate_on_open() {
    let (dir, store, reference) = fixture();
    assert!(matches!(
        store.open(&reference),
        Err(CustodyError::NotFound)
    ));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    let key = store.create(&reference).unwrap();
    let public = key.public_key_sec1();
    let token = sign_jws_with(
        key.as_ref(),
        "meow-test",
        &serde_json::json!({"nonce":"once"}),
    )
    .unwrap();
    assert_eq!(key.protection_level(), ProtectionLevel::ServiceAccount);
    drop(key);
    drop(store);
    let reopened = ServiceAccountStore::open_directory(dir.path()).unwrap();
    let key = reopened.open(&reference).unwrap();
    assert_eq!(public, key.public_key_sec1());
    let payload: serde_json::Value = verify_jws(
        &VerifyingKey::from_sec1_bytes(&public).unwrap(),
        "meow-test",
        &token,
    )
    .unwrap();
    assert_eq!(payload["nonce"], "once");
    assert!(matches!(
        reopened.create(&reference),
        Err(CustodyError::AlreadyExists)
    ));
    assert_eq!(reopened.open(&reference).unwrap().public_key_sec1(), public);
    P256KeyStore::delete(&reopened, &reference).unwrap();
    P256KeyStore::delete(&reopened, &reference).unwrap();
    assert!(matches!(
        reopened.open(&reference),
        Err(CustodyError::NotFound)
    ));
}

#[test]
fn concurrent_independent_creators_publish_exactly_one_complete_identity() {
    let (dir, _, reference) = fixture();
    let gate = Arc::new(Barrier::new(16));
    let jobs: Vec<_> = (0..16)
        .map(|_| {
            let gate = gate.clone();
            let path = dir.path().to_owned();
            let reference = reference.clone();
            std::thread::spawn(move || {
                let store = ServiceAccountStore::open_directory(&path).unwrap();
                gate.wait();
                store.create(&reference).map(|key| key.public_key_sec1())
            })
        })
        .collect();
    let outcomes: Vec<_> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
    let keys: Vec<_> = outcomes.iter().filter_map(|o| o.as_ref().ok()).collect();
    assert_eq!(keys.len(), 1);
    assert_eq!(
        outcomes
            .iter()
            .filter(|o| matches!(o, Err(CustodyError::AlreadyExists)))
            .count(),
        15
    );
    let store = ServiceAccountStore::open_directory(dir.path()).unwrap();
    assert_eq!(&store.open(&reference).unwrap().public_key_sec1(), keys[0]);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn secret_snapshots_are_atomic_under_concurrent_independent_writers_and_readers() {
    let (dir, store, reference) = fixture();
    let a = vec![0xa5; 32768];
    SecretStore::put(&store, &reference, &a).unwrap();
    let jobs: Vec<_> = (0..6)
        .map(|i| {
            let path = dir.path().to_owned();
            let reference = reference.clone();
            std::thread::spawn(move || {
                let store = ServiceAccountStore::open_directory(&path).unwrap();
                for _ in 0..24 {
                    if i % 2 == 0 {
                        store.put(&reference, &vec![i; 32768]).unwrap();
                    }
                    let bytes = store.get(&reference).unwrap().unwrap();
                    assert_eq!(bytes.len(), 32768);
                    assert!(bytes.iter().all(|b| *b == bytes[0]));
                }
            })
        })
        .collect();
    for job in jobs {
        job.join().unwrap();
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn absent_empty_maximum_and_corrupt_secret_are_distinct_and_invalid_put_preserves_data() {
    let (dir, store, reference) = fixture();
    assert!(store.get(&reference).unwrap().is_none());
    store.put(&reference, b"").unwrap();
    assert!(store.get(&reference).unwrap().unwrap().is_empty());
    store.put(&reference, &vec![7; MAX_SECRET_BYTES]).unwrap();
    assert_eq!(
        store.get(&reference).unwrap().unwrap().len(),
        MAX_SECRET_BYTES
    );
    assert_eq!(
        store.put(&reference, &vec![8; MAX_SECRET_BYTES + 1]),
        Err(CustodyError::InvalidInput)
    );
    assert_eq!(store.get(&reference).unwrap().unwrap()[0], 7);
    raw(
        dir.path(),
        &reference,
        "secret",
        &vec![9; MAX_SECRET_BYTES + 1],
    );
    assert!(matches!(store.get(&reference), Err(CustodyError::Corrupt)));
    SecretStore::delete(&store, &reference).unwrap();
    assert!(store.get(&reference).unwrap().is_none());
}

#[test]
fn corrupt_keys_are_not_repaired_or_overwritten_but_can_be_explicitly_deleted() {
    let (dir, store, reference) = fixture();
    raw(dir.path(), &reference, "key", b"not a key");
    assert!(matches!(store.open(&reference), Err(CustodyError::Corrupt)));
    assert!(matches!(
        store.create(&reference),
        Err(CustodyError::AlreadyExists)
    ));
    assert_eq!(
        fs::read(dir.path().join(filename(&reference, "key"))).unwrap(),
        b"not a key"
    );
    P256KeyStore::delete(&store, &reference).unwrap();
    store.create(&reference).unwrap();
}

#[test]
fn unsafe_roots_and_entries_fail_without_repair_or_path_following() {
    let (dir, store, reference) = fixture();
    let parent = tempfile::tempdir().unwrap();
    let link = parent.path().join("alias");
    symlink(dir.path(), &link).unwrap();
    assert!(matches!(
        ServiceAccountStore::open_directory(&link),
        Err(CustodyError::Unavailable)
    ));
    assert!(matches!(
        ServiceAccountStore::open_directory(&parent.path().join("absent")),
        Err(CustodyError::Unavailable)
    ));
    assert!(!parent.path().join("absent").exists());
    store.put(&reference, b"preserved").unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(
        store.get(&reference),
        Err(CustodyError::Unavailable)
    ));
    assert_eq!(
        store.put(&reference, b"wrong"),
        Err(CustodyError::Unavailable)
    );
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(&*store.get(&reference).unwrap().unwrap(), b"preserved");
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o1700)).unwrap();
    assert!(matches!(
        store.get(&reference),
        Err(CustodyError::Unavailable)
    ));
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.path().join(filename(&reference, "secret"));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o4600)).unwrap();
    assert!(matches!(store.get(&reference), Err(CustodyError::Corrupt)));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(store.get(&reference), Err(CustodyError::Corrupt)));
    fs::remove_file(&path).unwrap();
    let victim = parent.path().join("victim");
    fs::write(&victim, b"untouched").unwrap();
    symlink(&victim, &path).unwrap();
    assert!(matches!(store.get(&reference), Err(CustodyError::Corrupt)));
    SecretStore::delete(&store, &reference).unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"untouched");
    fs::hard_link(&victim, &path).unwrap();
    assert!(matches!(store.get(&reference), Err(CustodyError::Corrupt)));
    SecretStore::delete(&store, &reference).unwrap();
    assert!(std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .unwrap()
        .success());
    assert!(matches!(store.get(&reference), Err(CustodyError::Corrupt)));
    SecretStore::delete(&store, &reference).unwrap();
}

#[test]
fn reset_is_kind_and_namespace_scoped_including_corrupt_and_interrupted_writes() {
    let (dir, store, reference) = fixture();
    let other = CredentialRef::new("another-namespace", reference.name()).unwrap();
    store.create(&reference).unwrap();
    let other_key = store.create(&other).unwrap().public_key_sec1();
    store.put(&reference, b"retain secret").unwrap();
    raw(dir.path(), &reference, "key", b"corrupt");
    fs::write(
        dir.path()
            .join(format!("{}.tmp-interrupted", filename(&reference, "key"))),
        b"unfinished",
    )
    .unwrap();
    assert_eq!(
        P256KeyStore::delete_namespace(&store, "../"),
        Err(CustodyError::InvalidInput)
    );
    P256KeyStore::delete_namespace(&store, reference.namespace()).unwrap();
    P256KeyStore::delete_namespace(&store, reference.namespace()).unwrap();
    assert!(matches!(
        store.open(&reference),
        Err(CustodyError::NotFound)
    ));
    assert_eq!(store.open(&other).unwrap().public_key_sec1(), other_key);
    assert_eq!(&*store.get(&reference).unwrap().unwrap(), b"retain secret");
    SecretStore::delete_namespace(&store, reference.namespace()).unwrap();
    assert!(store.get(&reference).unwrap().is_none());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn bounded_filenames_and_pinned_directory_keep_installations_separate() {
    let (dir, store, _) = fixture();
    let reference = CredentialRef::new(&"a".repeat(128), &"b".repeat(128)).unwrap();
    store.put(&reference, b"original installation").unwrap();
    let parent = tempfile::tempdir().unwrap();
    let relocated = parent.path().join("relocated");
    fs::rename(dir.path(), &relocated).unwrap();
    fs::create_dir(dir.path()).unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let second = ServiceAccountStore::open_directory(dir.path()).unwrap();
    assert!(second.get(&reference).unwrap().is_none());
    second.put(&reference, b"second installation").unwrap();
    assert_eq!(
        &*store.get(&reference).unwrap().unwrap(),
        b"original installation"
    );
    assert_eq!(
        &*second.get(&reference).unwrap().unwrap(),
        b"second installation"
    );
}

#[test]
fn reset_reports_partial_failure_and_retries_without_clearing_another_namespace() {
    let (dir, store, reference) = fixture();
    let broken = CredentialRef::new(reference.namespace(), "broken-entry").unwrap();
    let other = CredentialRef::new("another-namespace", "retain").unwrap();
    store.put(&reference, b"remove").unwrap();
    store.put(&other, b"retain").unwrap();
    let broken_path = dir.path().join(filename(&broken, "secret"));
    fs::create_dir(&broken_path).unwrap();
    assert_eq!(
        SecretStore::delete_namespace(&store, reference.namespace()),
        Err(CustodyError::Unavailable)
    );
    assert!(store.get(&reference).unwrap().is_none());
    assert_eq!(&*store.get(&other).unwrap().unwrap(), b"retain");
    fs::remove_dir(&broken_path).unwrap();
    SecretStore::delete_namespace(&store, reference.namespace()).unwrap();
    assert_eq!(&*store.get(&other).unwrap().unwrap(), b"retain");
}

#[test]
fn namespace_reset_spans_directory_buffers_without_skipping_entries() {
    let (dir, store, reference) = fixture();
    for i in 0..600 {
        let r = CredentialRef::new(reference.namespace(), &format!("key-{i}")).unwrap();
        raw(dir.path(), &r, "key", b"damaged key");
        fs::write(
            dir.path()
                .join(format!("{}.tmp-interrupted", filename(&r, "key"))),
            b"partial",
        )
        .unwrap();
    }
    let other = CredentialRef::new("another-namespace", "retain").unwrap();
    raw(dir.path(), &other, "key", b"retain corrupt state");
    store.put(&reference, b"retain secret").unwrap();
    P256KeyStore::delete_namespace(&store, reference.namespace()).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert_eq!(
        fs::read(dir.path().join(filename(&other, "key"))).unwrap(),
        b"retain corrupt state"
    );
    assert_eq!(&*store.get(&reference).unwrap().unwrap(), b"retain secret");
}
