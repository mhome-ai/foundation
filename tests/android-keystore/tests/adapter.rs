use jni::{objects::JValue, InitArgsBuilder, JNIVersion, JavaVM};
use mhome_crypto_android_test::{
    android_keystore::AndroidKeyStore,
    custody::{CredentialRef, CustodyError, InstallationReset, P256KeyStore, ProtectionLevel},
};
use std::{os::unix::fs::PermissionsExt, sync::Arc};

#[test]
fn jni_boundary_preserves_keys_serializes_creation_and_distinguishes_failures() {
    let classes = tempfile::tempdir().unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture");
    assert!(std::process::Command::new("javac")
        .arg("-d")
        .arg(classes.path())
        .arg(fixture.join("android/security/keystore/KeyGenParameterSpec.java"))
        .arg(fixture.join("fixture/ProviderFixture.java"))
        .arg(fixture.join("android/security/keystore/KeyPermanentlyInvalidatedException.java"))
        .status()
        .unwrap()
        .success());
    let classpath = format!("-Djava.class.path={}", classes.path().display());
    let vm = Arc::new(
        JavaVM::new(
            InitArgsBuilder::new()
                .version(JNIVersion::V8)
                .option(&classpath)
                .build()
                .unwrap(),
        )
        .unwrap(),
    );
    let mut env = vm.attach_current_thread().unwrap();
    env.call_static_method("fixture/ProviderFixture", "install", "()V", &[])
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    reject_unsafe_lock_paths(&vm);
    let other_installation =
        AndroidKeyStore::open(vm.clone(), "other-installation", directory.path()).unwrap();
    let a = Arc::new(AndroidKeyStore::open(vm.clone(), "core-fixture", directory.path()).unwrap());
    let b = Arc::new(AndroidKeyStore::open(vm.clone(), "core-fixture", directory.path()).unwrap());
    let reference = CredentialRef::new("hub-identity", "one").unwrap();
    assert!(matches!(a.open(&reference), Err(CustodyError::NotFound)));
    let jobs = (0..12)
        .map(|i| {
            let store = if i % 2 == 0 { a.clone() } else { b.clone() };
            let reference = reference.clone();
            std::thread::spawn(move || store.create(&reference))
        })
        .collect::<Vec<_>>();
    let mut successes = 0;
    for job in jobs {
        match job.join().unwrap() {
            Ok(_) => successes += 1,
            Err(e) => assert_eq!(e, CustodyError::AlreadyExists),
        }
    }
    assert_eq!(successes, 1);
    assert_eq!(
        env.call_static_method("fixture/ProviderFixture", "creations", "()I", &[])
            .unwrap()
            .i()
            .unwrap(),
        1
    );
    assert!(matches!(
        other_installation.open(&reference),
        Err(CustodyError::NotFound)
    ));
    let foreign = other_installation
        .create(&reference)
        .unwrap()
        .public_key_sec1();
    let signer = a.open(&reference).unwrap();
    assert_eq!(signer.protection_level(), ProtectionLevel::OperatingSystem);
    let public = signer.public_key_sec1();
    let signature = signer.sign_es256(b"actual JVM signature").unwrap();
    use p256::ecdsa::signature::Verifier;
    mhome_crypto::VerifyingKey::from_sec1_bytes(&public)
        .unwrap()
        .verify(
            b"actual JVM signature",
            &p256::ecdsa::Signature::from_slice(&signature).unwrap(),
        )
        .unwrap();
    assert!(signer
        .sign_es256(&vec![0; mhome_crypto::MAX_COMPACT_BYTES + 1])
        .is_err());
    env.call_static_method(
        "fixture/ProviderFixture",
        "setFailLoad",
        "(Z)V",
        &[JValue::Bool(1)],
    )
    .unwrap();
    assert!(matches!(a.open(&reference), Err(CustodyError::Unavailable)));
    // The exception has been cleared before control returns to Java/Rust callers.
    assert!(!env.exception_check().unwrap());
    env.call_static_method(
        "fixture/ProviderFixture",
        "setFailLoad",
        "(Z)V",
        &[JValue::Bool(0)],
    )
    .unwrap();
    for mode in 1..=4 {
        env.call_static_method(
            "fixture/ProviderFixture",
            "setKeyMode",
            "(I)V",
            &[JValue::Int(mode)],
        )
        .unwrap();
        assert!(matches!(a.open(&reference), Err(CustodyError::Corrupt)));
        assert!(!env.exception_check().unwrap());
    }
    env.call_static_method(
        "fixture/ProviderFixture",
        "setKeyMode",
        "(I)V",
        &[JValue::Int(0)],
    )
    .unwrap();
    for (mode, expected) in [
        (1, CustodyError::Corrupt),
        (2, CustodyError::Unavailable),
        (3, CustodyError::Unavailable),
    ] {
        env.call_static_method(
            "fixture/ProviderFixture",
            "setSignError",
            "(I)V",
            &[JValue::Int(mode)],
        )
        .unwrap();
        assert_eq!(signer.sign_es256(b"failure"), Err(expected));
        assert!(!env.exception_check().unwrap());
    }
    env.call_static_method(
        "fixture/ProviderFixture",
        "setSignError",
        "(I)V",
        &[JValue::Int(0)],
    )
    .unwrap();
    let held = signer.clone();
    drop(signer);
    drop(a);
    drop(b);
    let threads = (0..8)
        .map(|_| {
            let signer = held.clone();
            std::thread::spawn(move || {
                let proof = mhome_crypto::sign_jws_with(
                    signer.as_ref(),
                    "fixture",
                    &serde_json::json!({"value": 42}),
                )
                .unwrap();
                let public =
                    mhome_crypto::VerifyingKey::from_sec1_bytes(&signer.public_key_sec1()).unwrap();
                let claims: serde_json::Value =
                    mhome_crypto::verify_jws(&public, "fixture", &proof).unwrap();
                assert_eq!(claims["value"], 42);
            })
        })
        .collect::<Vec<_>>();
    for thread in threads {
        thread.join().unwrap();
    }
    drop(held);
    let reopened = AndroidKeyStore::open(vm.clone(), "core-fixture", directory.path()).unwrap();
    assert_eq!(reopened.open(&reference).unwrap().public_key_sec1(), public);
    let other = CredentialRef::new("wave-controller", "two").unwrap();
    reopened.create(&other).unwrap();
    env.call_static_method("fixture/ProviderFixture", "corruptLast", "()V", &[])
        .unwrap();
    assert!(matches!(reopened.open(&other), Err(CustodyError::Corrupt)));
    assert!(matches!(
        reopened.create(&other),
        Err(CustodyError::AlreadyExists)
    ));
    reopened.delete_namespace("wave-controller").unwrap();
    assert!(matches!(reopened.open(&other), Err(CustodyError::NotFound)));
    assert_eq!(reopened.open(&reference).unwrap().public_key_sec1(), public);
    let maximum = CredentialRef::new(&"n".repeat(128), &"k".repeat(128)).unwrap();
    reopened.create(&maximum).unwrap();
    assert_eq!(
        env.call_static_method("fixture/ProviderFixture", "aliasLength", "()I", &[])
            .unwrap()
            .i()
            .unwrap(),
        205
    );
    env.call_static_method(
        "fixture/ProviderFixture",
        "seedCopies",
        "(I)V",
        &[JValue::Int(4100)],
    )
    .unwrap();
    reopened.delete_namespace(maximum.namespace()).unwrap();
    assert!(matches!(
        reopened.open(&maximum),
        Err(CustodyError::NotFound)
    ));
    assert_eq!(reopened.open(&reference).unwrap().public_key_sec1(), public);
    reopened.delete(&reference).unwrap();
    reopened.delete(&reference).unwrap();
    assert!(matches!(
        reopened.open(&reference),
        Err(CustodyError::NotFound)
    ));
    assert_eq!(
        other_installation
            .open(&reference)
            .unwrap()
            .public_key_sec1(),
        foreign
    );
    let orphan = CredentialRef::new("purpose-absent-from-database", "orphan").unwrap();
    reopened.create(&orphan).unwrap();
    reopened.create(&other).unwrap();
    env.call_static_method("fixture/ProviderFixture", "corruptLast", "()V", &[])
        .unwrap();
    env.call_static_method(
        "fixture/ProviderFixture",
        "seedCopies",
        "(I)V",
        &[JValue::Int(260)],
    )
    .unwrap();
    reopened.delete_installation().unwrap();
    reopened.delete_installation().unwrap();
    assert!(matches!(
        reopened.open(&orphan),
        Err(CustodyError::NotFound)
    ));
    assert!(matches!(reopened.open(&other), Err(CustodyError::NotFound)));
    assert_eq!(
        other_installation
            .open(&reference)
            .unwrap()
            .public_key_sec1(),
        foreign
    );
    assert!(directory.path().join("android-keystore.lock").is_file());
    other_installation.delete_namespace("hub-identity").unwrap();
    assert!(matches!(
        other_installation.open(&reference),
        Err(CustodyError::NotFound)
    ));
}

fn reject_unsafe_lock_paths(vm: &Arc<JavaVM>) {
    use std::{fs, os::unix::fs::symlink};
    let root = tempfile::tempdir().unwrap();
    let private = root.path().join("private");
    fs::create_dir(&private).unwrap();
    fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).unwrap();
    let open = |path: &std::path::Path| AndroidKeyStore::open(vm.clone(), "path-fixture", path);
    assert!(open(&root.path().join("missing")).is_err());
    assert!(!root.path().join("missing").exists());
    let link = root.path().join("link");
    symlink(&private, &link).unwrap();
    assert!(open(&link).is_err());
    fs::set_permissions(&private, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(open(&private).is_err());
    fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).unwrap();
    let lock = private.join("android-keystore.lock");
    let target = root.path().join("unchanged");
    fs::write(&target, "unchanged").unwrap();
    symlink(&target, &lock).unwrap();
    assert!(open(&private).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "unchanged");
    fs::remove_file(&lock).unwrap();
    fs::hard_link(&target, &lock).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(open(&private).is_err());
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    assert!(open(&private).is_err());
    fs::remove_dir(&lock).unwrap();
    fs::write(&lock, "").unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(open(&private).is_err());
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
    let old = open(&private).unwrap();
    fs::remove_file(&lock).unwrap();
    let replacement = open(&private).unwrap();
    assert!(matches!(
        old.open(&CredentialRef::new("identity", "one").unwrap()),
        Err(CustodyError::Unavailable)
    ));
    drop(old);
    drop(replacement);
    assert!(
        lock.is_file(),
        "dropping a store must preserve the stable lock inode"
    );
}

#[test]
fn restrictive_umask_lock_creation_runs_in_isolated_process() {
    // Keep process-global umask out of the concurrent JVM regression process.
    if !std::env::args().any(|value| value == "--test-threads=1") {
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "restrictive_umask_lock_creation_runs_in_isolated_process",
                "--test-threads=1"
            ])
            .status()
            .unwrap()
            .success());
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let vm = Arc::new(
        JavaVM::new(
            InitArgsBuilder::new()
                .version(JNIVersion::V8)
                .build()
                .unwrap(),
        )
        .unwrap(),
    );
    let previous = rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o777));
    let result = AndroidKeyStore::open(vm, "restrictive-mask", directory.path());
    rustix::process::umask(previous);
    drop(result.unwrap());
    assert_eq!(
        std::fs::metadata(directory.path().join("android-keystore.lock"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777,
        0o600
    );
}
