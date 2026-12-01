use anyhow::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use core_api::host::auth::PublicKey;
use elliptic_curve::Generate;
use p256::ecdsa::{SigningKey, VerifyingKey};
use rand::{rngs::OsRng, RngCore};

pub fn random_id() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
pub fn new_key() -> SigningKey {
    SigningKey::generate()
}
// The shared crypto crate is the sole implementation of the wire profile.
pub use mhome_crypto::{decode_key, encode_key, key_id, sign_jws, verify_jws};

pub fn public_key(key: &VerifyingKey) -> PublicKey {
    let (x, y) = mhome_crypto::public_coordinates(key);
    PublicKey { x, y }
}
pub fn verifying_key(key: &PublicKey) -> Result<VerifyingKey> {
    mhome_crypto::verifying_key(&key.x, &key.y)
}
/// Unverified bootstrap inspection only; verify the proof before trusting it.
pub fn jws_payload_json(value: &str) -> Result<serde_json::Value> {
    mhome_crypto::inspect_unverified_payload(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jws_cannot_cross_purpose_and_private_key_roundtrips() {
        let key = new_key();
        let value = serde_json::json!({"probeId":random_id()});
        let proof = sign_jws(&key, "meow-host-challenge+jwt", &value).unwrap();
        let decoded: serde_json::Value =
            verify_jws(key.verifying_key(), "meow-host-challenge+jwt", &proof).unwrap();
        assert_eq!(decoded, value);
        assert!(verify_jws::<serde_json::Value>(
            key.verifying_key(),
            "meow-host-claim-receipt+jwt",
            &proof
        )
        .is_err());
        assert_eq!(
            key_id(
                decode_key(&encode_key(&key).unwrap())
                    .unwrap()
                    .verifying_key()
            ),
            key_id(key.verifying_key())
        );
        assert_eq!(
            key_id(&verifying_key(&public_key(key.verifying_key())).unwrap()),
            key_id(key.verifying_key())
        );
    }
}
