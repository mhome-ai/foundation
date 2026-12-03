//! Explicit Android Keystore P-256 custody. The owner supplies the VM, stable
//! installation ID and one private lock directory shared by every process of
//! that installation. No Client login/session state is consulted or reset.
use crate::custody::{
    validate_namespace, CredentialRef, CustodyError, P256KeyStore, P256Signer, ProtectionLevel,
    Result,
};
use fs2::FileExt;
use jni::{
    objects::{GlobalRef, JByteArray, JObject, JValue},
    JNIEnv, JavaVM,
};
use p256::pkcs8::DecodePublicKey;
use rustix::fs::{self, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
};

pub struct AndroidKeyStore {
    vm: Arc<JavaVM>,
    installation: String,
    directory: File,
    lock: Mutex<File>,
}

impl AndroidKeyStore {
    /// This adapter opens an existing 0700 installation directory. The stable
    /// lock file is never unlinked: check-then-generate must be serialized across
    /// processes because Android's key generator otherwise replaces an alias.
    pub fn open(vm: Arc<JavaVM>, installation: &str, directory: &Path) -> Result<Self> {
        validate_namespace(installation)?;
        let directory: File = fs::open(
            directory,
            OFlags::RDONLY
                | OFlags::DIRECTORY
                | OFlags::NOFOLLOW
                | OFlags::CLOEXEC
                | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(unavailable)?
        .into();
        let metadata = directory.metadata().map_err(unavailable)?;
        if !metadata.is_dir()
            || metadata.uid() != rustix::process::geteuid().as_raw()
            || metadata.mode() & 0o7777 != 0o700
            || metadata.nlink() == 0
        {
            return Err(CustodyError::Unavailable);
        }
        let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        let fd = match fs::openat(
            &directory,
            "android-keystore.lock",
            flags | OFlags::CREATE | OFlags::EXCL,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(fd) => {
                // Only our just-created inode is chmod'ed; never repair existing records.
                fs::fchmod(&fd, Mode::RUSR | Mode::WUSR).map_err(unavailable)?;
                fd
            }
            Err(rustix::io::Errno::EXIST) => {
                fs::openat(&directory, "android-keystore.lock", flags, Mode::empty())
                    .map_err(unavailable)?
            }
            Err(error) => return Err(unavailable(error)),
        };
        let file = File::from(fd);
        let metadata = file.metadata().map_err(unavailable)?;
        if !metadata.is_file()
            || metadata.uid() != rustix::process::geteuid().as_raw()
            || metadata.mode() & 0o7777 != 0o600
            || metadata.nlink() != 1
        {
            return Err(CustodyError::Unavailable);
        }
        Ok(Self {
            vm,
            installation: installation.to_owned(),
            directory,
            lock: Mutex::new(file),
        })
    }

    fn namespace_prefix(&self, namespace: &str) -> String {
        // Fixed ASCII length, including on Keystore1 filesystem-backed aliases.
        format!("{}{}.", self.installation_prefix(), hex_digest(namespace))
    }
    fn installation_prefix(&self) -> String {
        format!("mhome.p256.{}.", hex_digest(&self.installation))
    }
    fn alias(&self, reference: &CredentialRef) -> String {
        format!(
            "{}{}",
            self.namespace_prefix(reference.namespace()),
            hex_digest(reference.name())
        )
    }

    fn check_lock(&self, file: &File) -> Result<()> {
        let metadata = file.metadata().map_err(unavailable)?;
        let actual = fs::fstat(file).map_err(unavailable)?;
        let path = fs::statat(
            &self.directory,
            "android-keystore.lock",
            fs::AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(unavailable)?;
        let directory = self.directory.metadata().map_err(unavailable)?;
        if metadata.nlink() != 1
            || metadata.mode() & 0o7777 != 0o600
            || actual.st_dev != path.st_dev
            || actual.st_ino != path.st_ino
            || directory.nlink() == 0
            || directory.mode() & 0o7777 != 0o700
        {
            return Err(CustodyError::Unavailable);
        }
        Ok(())
    }

    fn with_store<T>(
        &self,
        operation: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> Result<T>,
    ) -> Result<T> {
        let file = self.lock.lock().map_err(unavailable)?;
        file.lock_exclusive().map_err(unavailable)?;
        struct Unlock<'a>(&'a File);
        impl Drop for Unlock<'_> {
            fn drop(&mut self) {
                let _ = FileExt::unlock(self.0);
            }
        }
        let _unlock = Unlock(&file);
        self.check_lock(&file)?;
        let mut env = self.vm.attach_current_thread().map_err(unavailable)?;
        let result = with_frame(&mut env, 64, |env| {
            let provider = env.new_string("AndroidKeyStore").map_err(unavailable)?;
            let store = env
                .call_static_method(
                    "java/security/KeyStore",
                    "getInstance",
                    "(Ljava/lang/String;)Ljava/security/KeyStore;",
                    &[JValue::Object(&provider)],
                )
                .and_then(|v| v.l())
                .map_err(unavailable)?;
            env.call_method(
                &store,
                "load",
                "(Ljava/security/KeyStore$LoadStoreParameter;)V",
                &[JValue::Object(&JObject::null())],
            )
            .map_err(unavailable)?;
            operation(env, &store)
        });
        // Never carry a pending Java exception into an unrelated caller. Error
        // messages/exception objects are not returned through public diagnostics.
        if env.exception_check().unwrap_or(true) {
            let _ = env.exception_clear();
        }
        result
    }

    fn contains(env: &mut JNIEnv<'_>, store: &JObject<'_>, alias: &str) -> Result<bool> {
        let alias = env.new_string(alias).map_err(unavailable)?;
        env.call_method(
            store,
            "containsAlias",
            "(Ljava/lang/String;)Z",
            &[JValue::Object(&alias)],
        )
        .and_then(|v| v.z())
        .map_err(unavailable)
    }

    fn read(
        &self,
        env: &mut JNIEnv<'_>,
        store: &JObject<'_>,
        alias: &str,
    ) -> Result<Arc<dyn P256Signer>> {
        if !Self::contains(env, store, alias)? {
            return Err(CustodyError::NotFound);
        }
        let name = env.new_string(alias).map_err(unavailable)?;
        let private = env
            .call_method(
                store,
                "getKey",
                "(Ljava/lang/String;[C)Ljava/security/Key;",
                &[JValue::Object(&name), JValue::Object(&JObject::null())],
            )
            .and_then(|v| v.l())
            .map_err(unavailable)?;
        let certificate = env
            .call_method(
                store,
                "getCertificate",
                "(Ljava/lang/String;)Ljava/security/cert/Certificate;",
                &[JValue::Object(&name)],
            )
            .and_then(|v| v.l())
            .map_err(unavailable)?;
        if private.is_null() || certificate.is_null() {
            return Err(CustodyError::Corrupt);
        }
        if !env
            .is_instance_of(&private, "java/security/PrivateKey")
            .map_err(unavailable)?
        {
            return Err(CustodyError::Corrupt);
        }
        // Android provider keys must never expose PKCS#8 through this adapter.
        let encoded = env
            .call_method(&private, "getEncoded", "()[B", &[])
            .and_then(|v| v.l())
            .map_err(unavailable)?;
        if !encoded.is_null() {
            return Err(CustodyError::Corrupt);
        }
        let public = env
            .call_method(
                certificate,
                "getPublicKey",
                "()Ljava/security/PublicKey;",
                &[],
            )
            .and_then(|v| v.l())
            .map_err(unavailable)?;
        let bytes = env
            .call_method(public, "getEncoded", "()[B", &[])
            .and_then(|v| v.l())
            .map_err(unavailable)?;
        let spki = bounded_bytes(env, bytes, 256)?;
        let public =
            crate::VerifyingKey::from_public_key_der(&spki).map_err(|_| CustodyError::Corrupt)?;
        Ok(Arc::new(AndroidSigner {
            vm: self.vm.clone(),
            key: env.new_global_ref(private).map_err(unavailable)?,
            public: public
                .to_sec1_point(false)
                .as_bytes()
                .try_into()
                .map_err(|_| CustodyError::Corrupt)?,
        }))
    }
}

impl P256KeyStore for AndroidKeyStore {
    fn create(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>> {
        self.with_store(|env, store| {
            let alias = self.alias(reference);
            if Self::contains(env, store, &alias)? { return Err(CustodyError::AlreadyExists); }
            let alias_value = env.new_string(&alias).map_err(unavailable)?;
            // KeyProperties.PURPOSE_SIGN | PURPOSE_VERIFY, API 23+.
            let builder = env.new_object("android/security/keystore/KeyGenParameterSpec$Builder",
                "(Ljava/lang/String;I)V", &[JValue::Object(&alias_value), JValue::Int(12)]).map_err(unavailable)?;
            let curve = env.new_string("secp256r1").map_err(unavailable)?;
            let parameters = env.new_object("java/security/spec/ECGenParameterSpec", "(Ljava/lang/String;)V",
                &[JValue::Object(&curve)]).map_err(unavailable)?;
            env.call_method(&builder, "setAlgorithmParameterSpec", "(Ljava/security/spec/AlgorithmParameterSpec;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
                &[JValue::Object(&parameters)]).map_err(unavailable)?;
            let digest = env.new_string("SHA-256").map_err(unavailable)?;
            let digests = env.new_object_array(1, "java/lang/String", &digest).map_err(unavailable)?;
            env.call_method(&builder, "setDigests", "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
                &[JValue::Object(&digests)]).map_err(unavailable)?;
            // Unattended Host/Hub identity: no biometric/PIN prompt per signature.
            env.call_method(&builder, "setUserAuthenticationRequired", "(Z)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
                &[JValue::Bool(0)]).map_err(unavailable)?;
            let spec = env.call_method(&builder, "build", "()Landroid/security/keystore/KeyGenParameterSpec;", &[])
                .and_then(|v| v.l()).map_err(unavailable)?;
            let algorithm = env.new_string("EC").map_err(unavailable)?;
            let provider = env.new_string("AndroidKeyStore").map_err(unavailable)?;
            let generator = env.call_static_method("java/security/KeyPairGenerator", "getInstance",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/security/KeyPairGenerator;",
                &[JValue::Object(&algorithm), JValue::Object(&provider)]).and_then(|v| v.l()).map_err(unavailable)?;
            env.call_method(&generator, "initialize", "(Ljava/security/spec/AlgorithmParameterSpec;)V",
                &[JValue::Object(&spec)]).map_err(unavailable)?;
            env.call_method(generator, "generateKeyPair", "()Ljava/security/KeyPair;", &[]).map_err(unavailable)?;
            // A failure after creation is uncertain, never an automatic delete or
            // replacement. The product owner's durable journal reconciles it.
            self.read(env, store, &alias)
        })
    }
    fn open(&self, reference: &CredentialRef) -> Result<Arc<dyn P256Signer>> {
        self.with_store(|env, store| self.read(env, store, &self.alias(reference)))
    }
    fn delete(&self, reference: &CredentialRef) -> Result<()> {
        self.with_store(|env, store| delete(env, store, &self.alias(reference)))
    }
    fn delete_namespace(&self, namespace: &str) -> Result<()> {
        validate_namespace(namespace)?;
        self.delete_prefix(&self.namespace_prefix(namespace))
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::OperatingSystem
    }
}

impl crate::custody::InstallationReset for AndroidKeyStore {
    fn delete_installation(&self) -> Result<()> {
        self.delete_prefix(&self.installation_prefix())
    }
}

impl AndroidKeyStore {
    fn delete_prefix(&self, prefix: &str) -> Result<()> {
        self.with_store(|env, store| {
            loop {
                let names = with_frame(env, 16, |env| {
                    let aliases = env
                        .call_method(store, "aliases", "()Ljava/util/Enumeration;", &[])
                        .and_then(|v| v.l())
                        .map_err(unavailable)?;
                    let mut names = Vec::new();
                    while names.len() < 128
                        && env
                            .call_method(&aliases, "hasMoreElements", "()Z", &[])
                            .and_then(|v| v.z())
                            .map_err(unavailable)?
                    {
                        let name: String = with_frame(env, 8, |env| {
                            let name = env
                                .call_method(&aliases, "nextElement", "()Ljava/lang/Object;", &[])
                                .and_then(|v| v.l())
                                .map_err(unavailable)?;
                            env.get_string(&name.into())
                                .map(Into::into)
                                .map_err(unavailable)
                        })?;
                        if name.starts_with(prefix) {
                            names.push(name);
                        }
                    }
                    Ok(names)
                })?;
                if names.is_empty() {
                    break;
                }
                for name in names {
                    with_frame(env, 8, |env| {
                        delete(env, store, &name)?;
                        if Self::contains(env, store, &name)? {
                            return Err(CustodyError::Unavailable);
                        }
                        Ok(())
                    })?;
                }
            }
            Ok(())
        })
    }
}

struct AndroidSigner {
    key: GlobalRef,
    vm: Arc<JavaVM>,
    public: [u8; 65],
}
impl P256Signer for AndroidSigner {
    fn public_key_sec1(&self) -> [u8; 65] {
        self.public
    }
    fn sign_es256(&self, message: &[u8]) -> Result<[u8; 64]> {
        if message.len() > crate::MAX_COMPACT_BYTES {
            return Err(CustodyError::InvalidInput);
        }
        let mut env = self.vm.attach_current_thread().map_err(unavailable)?;
        let result = with_frame(&mut env, 16, |env| {
            let algorithm = env.new_string("SHA256withECDSA").map_err(unavailable)?;
            let signature = env
                .call_static_method(
                    "java/security/Signature",
                    "getInstance",
                    "(Ljava/lang/String;)Ljava/security/Signature;",
                    &[JValue::Object(&algorithm)],
                )
                .and_then(|v| v.l())
                .map_err(unavailable)?;
            if env
                .call_method(
                    &signature,
                    "initSign",
                    "(Ljava/security/PrivateKey;)V",
                    &[JValue::Object(self.key.as_obj())],
                )
                .is_err()
            {
                // Generic InvalidKeyException also covers temporary authentication
                // failures; only the explicit permanent subclass is Corrupt.
                let exception = env.exception_occurred().map_err(unavailable)?;
                env.exception_clear().map_err(unavailable)?;
                let permanent = !exception.is_null()
                    && env
                        .is_instance_of(
                            &exception,
                            "android/security/keystore/KeyPermanentlyInvalidatedException",
                        )
                        .map_err(unavailable)?;
                return Err(if permanent {
                    CustodyError::Corrupt
                } else {
                    CustodyError::Unavailable
                });
            }
            let input = env.byte_array_from_slice(message).map_err(unavailable)?;
            env.call_method(&signature, "update", "([B)V", &[JValue::Object(&input)])
                .map_err(unavailable)?;
            let der = env
                .call_method(signature, "sign", "()[B", &[])
                .and_then(|v| v.l())
                .map_err(unavailable)?;
            crate::signature_from_der(&bounded_bytes(env, der, 72)?)
                .map_err(|_| CustodyError::Corrupt)
        });
        if env.exception_check().unwrap_or(true) {
            let _ = env.exception_clear();
        }
        result
    }
    fn protection_level(&self) -> ProtectionLevel {
        ProtectionLevel::OperatingSystem
    }
}

fn delete(env: &mut JNIEnv<'_>, store: &JObject<'_>, name: &str) -> Result<()> {
    let name = env.new_string(name).map_err(unavailable)?;
    env.call_method(
        store,
        "deleteEntry",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&name)],
    )
    .map_err(unavailable)?;
    Ok(())
}
fn bounded_bytes(env: &mut JNIEnv<'_>, object: JObject<'_>, limit: usize) -> Result<Vec<u8>> {
    if object.is_null() {
        return Err(CustodyError::Corrupt);
    }
    let array = JByteArray::from(object);
    if env.get_array_length(&array).map_err(unavailable)? as usize > limit {
        return Err(CustodyError::Corrupt);
    }
    env.convert_byte_array(array).map_err(unavailable)
}
fn unavailable(_: impl std::fmt::Debug) -> CustodyError {
    CustodyError::Unavailable
}
fn hex_digest(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// jni requires its frame error type to accept JNI errors; keep that bridge
// private and expose only the platform custody error taxonomy.
enum FrameError {
    Custody(CustodyError),
    Jni,
}
impl From<jni::errors::Error> for FrameError {
    fn from(_: jni::errors::Error) -> Self {
        Self::Jni
    }
}
fn with_frame<T>(
    env: &mut JNIEnv<'_>,
    capacity: i32,
    work: impl FnOnce(&mut JNIEnv<'_>) -> Result<T>,
) -> Result<T> {
    env.with_local_frame(capacity, |env| work(env).map_err(FrameError::Custody))
        .map_err(|error| match error {
            FrameError::Custody(error) => error,
            FrameError::Jni => CustodyError::Unavailable,
        })
}
