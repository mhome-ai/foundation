//! Host JVM tests of the actual Android adapter source. Not an Android emulator.
//! This isolated, unpublished workspace keeps JDK requirements out of the SDK.
pub use mhome_crypto::*;
#[path = "../../../crates/crypto/src/android_keystore.rs"]
pub mod android_keystore;
