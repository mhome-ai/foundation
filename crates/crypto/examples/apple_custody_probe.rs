//! Run only with an explicitly selected test installation/access group. Wrap
//! and sign this executable with the group's provisioning profile for positive
//! acceptance. A normal Cargo run without those entitlements must fail closed.

#[cfg(all(
    feature = "apple-keychain",
    any(target_os = "macos", target_os = "ios")
))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use mhome_crypto::{
        apple_keychain::AppleKeychainStore,
        custody::{CredentialRef, CustodyError, P256KeyStore, ProtectionLevel, SecretStore},
        sign_jws_with, verify_jws, VerifyingKey,
    };
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 || !["create", "check", "reset"].contains(&args[1].as_str()) {
        return Err(
            "usage: apple_custody_probe create|check|reset TEST_INSTALLATION ACCESS_GROUP".into(),
        );
    }
    let store = AppleKeychainStore::new(&args[2], &args[3])?;
    let reference = CredentialRef::new("crypto-probe", "identity")?;
    let second = CredentialRef::new("crypto-probe", "second")?;
    let empty = CredentialRef::new("crypto-probe", "empty")?;
    let other = CredentialRef::new("crypto-probe-other", "identity")?;
    match args[1].as_str() {
        "create" => {
            store.create(&reference)?;
            assert!(matches!(
                store.create(&reference),
                Err(CustodyError::AlreadyExists)
            ));
            store.put(&reference, b"initial secret")?;
            store.put(&reference, b"probe secret")?; // SecItemUpdate
            store.create(&second)?;
            store.put(&second, b"second secret")?;
            store.put(&empty, b"")?;
            store.create(&other)?;
            store.put(&other, b"other namespace")?;
            let scratch = CredentialRef::new("crypto-probe", "delete-probe")?;
            store.create(&scratch)?;
            store.put(&scratch, b"delete me")?;
            SecretStore::delete(&store, &scratch)?;
            SecretStore::delete(&store, &scratch)?;
            assert!(store.get(&scratch)?.is_none());
            store.open(&scratch)?; // Deleting a secret must preserve its key.
            P256KeyStore::delete(&store, &scratch)?;
            P256KeyStore::delete(&store, &scratch)?;
            assert!(matches!(store.open(&scratch), Err(CustodyError::NotFound)));
        }
        "reset" => {
            let saved_secrets = [&reference, &second, &empty]
                .map(|r| store.get(r))
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?;
            let other_key = match store.open(&other) {
                Ok(key) => Some(key.public_key_sec1()),
                Err(CustodyError::NotFound) => None,
                Err(error) => return Err(error.into()),
            };
            let other_secret = store.get(&other)?;
            P256KeyStore::delete_namespace(&store, reference.namespace())?;
            for (r, expected) in [&reference, &second, &empty].into_iter().zip(saved_secrets) {
                assert!(matches!(store.open(r), Err(CustodyError::NotFound)));
                assert_eq!(store.get(r)?, expected); // kind isolation
            }
            SecretStore::delete_namespace(&store, reference.namespace())?;
            for r in [&reference, &second, &empty] {
                assert!(store.get(r)?.is_none());
            }
            if let Some(public) = other_key {
                assert_eq!(store.open(&other)?.public_key_sec1(), public);
            }
            assert_eq!(store.get(&other)?, other_secret); // namespace isolation
            P256KeyStore::delete_namespace(&store, other.namespace())?;
            SecretStore::delete_namespace(&store, other.namespace())?;
            assert!(matches!(store.open(&other), Err(CustodyError::NotFound)));
            assert!(store.get(&other)?.is_none());
            println!("probe namespace reset");
            return Ok(());
        }
        _ => {}
    }
    store.open(&second)?;
    store.open(&other)?;
    assert_eq!(
        &*store.get(&second)?.ok_or("second secret missing")?,
        b"second secret"
    );
    assert_eq!(
        &*store.get(&other)?.ok_or("other secret missing")?,
        b"other namespace"
    );
    assert!(store.get(&empty)?.ok_or("empty secret missing")?.is_empty());
    let key = store.open(&reference)?;
    assert_eq!(key.protection_level(), ProtectionLevel::OperatingSystem);
    assert_eq!(
        &*store.get(&reference)?.ok_or("probe secret missing")?,
        b"probe secret"
    );
    let public = VerifyingKey::from_sec1_bytes(&key.public_key_sec1())?;
    let token = sign_jws_with(
        key.as_ref(),
        "meow-crypto-probe",
        &serde_json::json!({"probe":true}),
    )?;
    let value: serde_json::Value = verify_jws(&public, "meow-crypto-probe", &token)?;
    assert_eq!(value, serde_json::json!({"probe":true}));
    println!("keyId={}", mhome_crypto::key_id(&public));
    Ok(())
}

#[cfg(not(all(
    feature = "apple-keychain",
    any(target_os = "macos", target_os = "ios")
)))]
fn main() {
    eprintln!(
        "apple_custody_probe requires Apple Security.framework and the apple-keychain feature"
    );
    std::process::exit(2);
}
