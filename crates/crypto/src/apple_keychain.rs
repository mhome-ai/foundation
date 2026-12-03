//! Data Protection Keychain custody for explicitly entitled Apple processes.
//!
//! Private keys are OS-protected generic-password records, loaded into zeroized
//! software signing handles. This is not a Secure Enclave/nonexportable hardware
//! implementation. No private key file export or file-keychain fallback exists.
use crate::custody::{
    validate_namespace, CredentialRef, CustodyError, P256KeyStore, P256Signer, ProtectionLevel,
    Result, SecretStore, MAX_SECRET_BYTES,
};
use core_foundation::{
    base::{CFType, TCFType},
    boolean::CFBoolean,
    data::CFData,
    dictionary::CFDictionary,
    string::{CFString, CFStringRef},
};
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use security_framework_sys::{
    access_control::kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
    base::{errSecDuplicateItem, errSecItemNotFound, errSecSuccess},
    item::*,
    keychain_item::{SecItemAdd, SecItemCopyMatching, SecItemDelete, SecItemUpdate},
};
use std::{ptr, sync::Arc};
use zeroize::Zeroizing;

// Public Security.framework constants omitted by security-framework-sys 2.15.
#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecUseAuthenticationUIFail: CFStringRef;
    static kSecAttrAccessible: CFStringRef;
    static kSecAttrGeneric: CFStringRef;
}

type Query = Vec<(CFString, CFType)>;

/// The caller supplies a stable installation ID and the exact signed keychain
/// access group. Dev/E2E/production use separate installation IDs. On macOS the
/// executable must run in a user login context with its authorized provisioning
/// profile; a raw unsigned CLI is not an alternative credential owner.
/// Missing entitlements, locked storage and service errors remain Unavailable.
pub struct AppleKeychainStore {
    installation: String,
    access_group: String,
}

impl AppleKeychainStore {
    pub fn new(installation: &str, access_group: &str) -> Result<Self> {
        validate_namespace(installation)?;
        if access_group.is_empty()
            || access_group.len() > 255
            || !access_group
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        {
            return Err(CustodyError::InvalidInput);
        }
        Ok(Self {
            installation: installation.into(),
            access_group: access_group.into(),
        })
    }

    fn query(&self, namespace: &str, kind: &str, name: Option<&str>) -> Query {
        let service = format!(
            "ai.mhome.custody.{}.{}.{}",
            self.installation, kind, namespace
        );
        let mut query = self.installation_query();
        query.push(unsafe { pair(kSecAttrService, CFString::new(&service).into_CFType()) });
        if let Some(name) = name {
            query.push(unsafe { pair(kSecAttrAccount, CFString::new(name).into_CFType()) });
        }
        query
    }

    fn installation_query(&self) -> Query {
        // A dedicated non-secret attribute makes whole-installation deletion an
        // exact OS query. It never relies on a list of namespaces from the DB.
        // All keys below are non-null immutable Security.framework constants.
        unsafe {
            vec![
                pair(kSecClass, symbol(kSecClassGenericPassword).into_CFType()),
                pair(
                    kSecUseDataProtectionKeychain,
                    CFBoolean::true_value().into_CFType(),
                ),
                pair(
                    kSecAttrSynchronizable,
                    CFBoolean::false_value().into_CFType(),
                ),
                pair(
                    kSecUseAuthenticationUI,
                    symbol(kSecUseAuthenticationUIFail).into_CFType(),
                ),
                pair(
                    kSecAttrAccessGroup,
                    CFString::new(&self.access_group).into_CFType(),
                ),
                pair(
                    kSecAttrGeneric,
                    CFData::from_buffer(self.installation.as_bytes()).into_CFType(),
                ),
            ]
        }
    }

    fn read(
        &self,
        reference: &CredentialRef,
        kind: &str,
        max: usize,
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let mut query = self.query(reference.namespace(), kind, Some(reference.name()));
        query.push(unsafe { pair(kSecReturnData, CFBoolean::true_value().into_CFType()) });
        let query = CFDictionary::from_CFType_pairs(&query);
        let mut raw = ptr::null();
        let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut raw) };
        if status == errSecItemNotFound {
            return Ok(None);
        }
        status_result(status)?;
        if raw.is_null() {
            return Err(CustodyError::Corrupt);
        }
        let value = unsafe { CFType::wrap_under_create_rule(raw) };
        let data = value
            .downcast_into::<CFData>()
            .ok_or(CustodyError::Corrupt)?;
        if data.len() < 0 || data.len() as usize > max {
            return Err(CustodyError::Corrupt);
        }
        // Check the OS-returned size before allocating a Rust secret copy.
        Ok(Some(Zeroizing::new(data.bytes().to_vec())))
    }

    fn write(
        &self,
        reference: &CredentialRef,
        kind: &str,
        value: &[u8],
        create: bool,
    ) -> Result<()> {
        let query = self.query(reference.namespace(), kind, Some(reference.name()));
        let data = secret_data(value);
        let mut add = query.clone();
        unsafe {
            add.push(pair(kSecValueData, data.as_CFType()));
            add.push(pair(
                kSecAttrAccessible,
                symbol(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly).into_CFType(),
            ));
        }
        let add = CFDictionary::from_CFType_pairs(&add);
        // Generic password uniqueness is enforced by SecItemAdd itself. Key
        // application tags alone do not offer this atomic no-replace guarantee.
        let status = unsafe { SecItemAdd(add.as_concrete_TypeRef(), ptr::null_mut()) };
        if status != errSecDuplicateItem || create {
            return status_result(status);
        }
        let query = CFDictionary::from_CFType_pairs(&query);
        let update = unsafe { [pair(kSecValueData, data.as_CFType())] };
        let update = CFDictionary::from_CFType_pairs(&update);
        // A concurrent explicit reset can remove the item before this update.
        // Return an error; never silently recreate it after reset.
        status_result(unsafe {
            SecItemUpdate(query.as_concrete_TypeRef(), update.as_concrete_TypeRef())
        })
    }

    fn remove(&self, namespace: &str, kind: &str, name: Option<&str>) -> Result<()> {
        validate_namespace(namespace)?;
        let query = CFDictionary::from_CFType_pairs(&self.query(namespace, kind, name));
        let status = unsafe { SecItemDelete(query.as_concrete_TypeRef()) };
        if status == errSecItemNotFound {
            Ok(())
        } else {
            status_result(status)
        }
    }
}

impl crate::custody::InstallationReset for AppleKeychainStore {
    fn delete_installation(&self) -> Result<()> {
        let query = CFDictionary::from_CFType_pairs(&self.installation_query());
        let status = unsafe { SecItemDelete(query.as_concrete_TypeRef()) };
        if status == errSecItemNotFound {
            Ok(())
        } else {
            status_result(status)
        }
    }
}

fn secret_data(value: &[u8]) -> CFData {
    if value.is_empty() {
        // CF may use a zero-length singleton without invoking a custom
        // allocator's deallocation callback. There are no secret bytes here.
        CFData::from_buffer(&[])
    } else {
        // CF owns this zeroizing copy until its last retain is released. Do not
        // create an extra unzeroized CF heap buffer under our control. Buffers
        // returned or retained internally by the OS remain the OS's boundary.
        CFData::from_arc(Arc::new(Zeroizing::new(value.to_vec())))
    }
}

unsafe fn symbol(value: CFStringRef) -> CFString {
    CFString::wrap_under_get_rule(value)
}
unsafe fn pair(key: CFStringRef, value: CFType) -> (CFString, CFType) {
    (symbol(key), value)
}

fn status_result(status: i32) -> Result<()> {
    if status == errSecSuccess {
        return Ok(());
    }
    if status == errSecDuplicateItem {
        return Err(CustodyError::AlreadyExists);
    }
    // NotFound is interpreted only by read/delete; a failed write is not
    // permission to initialize another key or select a weaker store.
    Err(CustodyError::Unavailable)
}

struct KeychainKey(crate::SigningKey);
impl P256Signer for KeychainKey {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.0.public_key_sec1()
    }
    fn sign_es256(&self, message: &[u8]) -> Result<[u8; 64]> {
        self.0.sign_es256(message)
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::OperatingSystem
    }
}

impl P256KeyStore for AppleKeychainStore {
    fn create(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>> {
        let mut scalar = Zeroizing::new([0u8; 32]);
        for _ in 0..16 {
            getrandom::fill(scalar.as_mut()).map_err(|_| CustodyError::Unavailable)?;
            if let Ok(key) = crate::SigningKey::from_slice(scalar.as_ref()) {
                let encoded = key.to_pkcs8_der().map_err(|_| CustodyError::Unavailable)?;
                self.write(reference, "key", encoded.as_bytes(), true)?;
                return Ok(Arc::new(KeychainKey(key)));
            }
        }
        Err(CustodyError::Unavailable)
    }
    fn open(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>> {
        let bytes = self
            .read(reference, "key", 512)?
            .ok_or(CustodyError::NotFound)?;
        let key = crate::SigningKey::from_pkcs8_der(&bytes).map_err(|_| CustodyError::Corrupt)?;
        Ok(Arc::new(KeychainKey(key)))
    }
    fn delete(&self, reference: &CredentialRef) -> Result<()> {
        self.remove(reference.namespace(), "key", Some(reference.name()))
    }
    fn delete_namespace(&self, namespace: &str) -> Result<()> {
        self.remove(namespace, "key", None)
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::OperatingSystem
    }
}

impl SecretStore for AppleKeychainStore {
    fn get(&self, reference: &CredentialRef) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.read(reference, "secret", MAX_SECRET_BYTES)
    }
    fn put(&self, reference: &CredentialRef, value: &[u8]) -> Result<()> {
        if value.len() > MAX_SECRET_BYTES {
            return Err(CustodyError::InvalidInput);
        }
        self.write(reference, "secret", value, false)
    }
    fn delete(&self, reference: &CredentialRef) -> Result<()> {
        self.remove(reference.namespace(), "secret", Some(reference.name()))
    }
    fn delete_namespace(&self, namespace: &str) -> Result<()> {
        self.remove(namespace, "secret", None)
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::OperatingSystem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_buffers_survive_cf_retains_and_release_the_rust_owner() {
        let bytes = Arc::new(Zeroizing::new(b"secret".to_vec()));
        let weak = Arc::downgrade(&bytes);
        let data = CFData::from_arc(bytes);
        let retained = data.clone();
        drop(data);
        assert_eq!(retained.bytes(), b"secret");
        assert!(weak.upgrade().is_some());
        drop(retained);
        assert!(weak.upgrade().is_none());
        assert!(secret_data(&[]).is_empty());
        assert_eq!(secret_data(b"value").bytes(), b"value");
    }

    fn value(query: &Query, key: CFStringRef) -> CFType {
        let key = unsafe { symbol(key) };
        query.iter().find(|(k, _)| *k == key).unwrap().1.clone()
    }

    #[test]
    fn signed_group_installation_kind_and_namespace_are_exact_query_boundaries() {
        let store = AppleKeychainStore::new("test-installation", "TEAM.ai.mhome.probe").unwrap();
        let a = store.query("hub-identity", "key", Some("host-a"));
        let reset = store.query("hub-identity", "key", None);
        let other_kind = store.query("hub-identity", "secret", Some("host-a"));
        unsafe {
            assert_eq!(
                value(&a, kSecAttrService)
                    .downcast::<CFString>()
                    .unwrap()
                    .to_string(),
                "ai.mhome.custody.test-installation.key.hub-identity"
            );
            assert_eq!(value(&a, kSecAttrService), value(&reset, kSecAttrService));
            assert_ne!(
                value(&a, kSecAttrService),
                value(&other_kind, kSecAttrService)
            );
            assert_eq!(
                value(&a, kSecAttrAccount)
                    .downcast::<CFString>()
                    .unwrap()
                    .to_string(),
                "host-a"
            );
            assert!(!reset.iter().any(|(k, _)| *k == symbol(kSecAttrAccount)));
            assert_eq!(
                value(&a, kSecAttrAccessGroup)
                    .downcast::<CFString>()
                    .unwrap()
                    .to_string(),
                "TEAM.ai.mhome.probe"
            );
            assert_eq!(
                value(&a, kSecUseDataProtectionKeychain),
                CFBoolean::true_value().into_CFType()
            );
            assert_eq!(
                value(&a, kSecAttrSynchronizable),
                CFBoolean::false_value().into_CFType()
            );
            assert_eq!(
                value(&a, kSecUseAuthenticationUI),
                symbol(kSecUseAuthenticationUIFail).into_CFType()
            );
        }
    }

    #[test]
    fn installation_reset_query_is_scoped_without_requesting_any_secret_values() {
        let store = AppleKeychainStore::new("core-a", "TEAM.ai.mhome.core").unwrap();
        let reset = store.installation_query();
        let record = store.query("hub-identity", "key", Some("primary"));
        let other = AppleKeychainStore::new("core-b", "TEAM.ai.mhome.core").unwrap();
        unsafe {
            assert_eq!(
                value(&reset, kSecAttrGeneric),
                value(&record, kSecAttrGeneric)
            );
            assert_ne!(
                value(&reset, kSecAttrGeneric),
                value(&other.installation_query(), kSecAttrGeneric)
            );
            assert_eq!(
                value(&reset, kSecAttrGeneric)
                    .downcast::<CFData>()
                    .unwrap()
                    .bytes(),
                b"core-a"
            );
            for key in [
                kSecAttrService,
                kSecAttrAccount,
                kSecReturnData,
                kSecValueData,
            ] {
                assert!(!reset.iter().any(|(k, _)| *k == symbol(key)));
            }
            assert_eq!(
                value(&reset, kSecAttrAccessGroup),
                value(&record, kSecAttrAccessGroup)
            );
        }
    }

    #[test]
    fn invalid_scope_and_write_failures_never_choose_a_weaker_store() {
        assert!(matches!(
            AppleKeychainStore::new("test.installation", "TEAM.probe"),
            Err(CustodyError::InvalidInput)
        ));
        assert!(matches!(
            AppleKeychainStore::new("installation", ""),
            Err(CustodyError::InvalidInput)
        ));
        assert_eq!(
            status_result(errSecDuplicateItem),
            Err(CustodyError::AlreadyExists)
        );
        for code in [-25300, -25308, -34018, -50, -26275] {
            assert_eq!(status_result(code), Err(CustodyError::Unavailable));
        }
    }
}
