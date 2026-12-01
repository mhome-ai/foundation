//! Fictional public interoperability vector, never production key material.
use mhome_crypto::{key_id, public_coordinates, sign_jws, SigningKey};
use serde_json::json;
fn main() {
    let key = SigningKey::from_slice(&[7; 32]).unwrap();
    let (x, y) = public_coordinates(key.verifying_key());
    let payload = json!({"nonce":"fictional", "nested":{"spaceId":"test-space"},"sequence":9_007_199_254_740_991u64});
    println!(
        "{}",
        json!({"jwk":{"kty":"EC","crv":"P-256","x":x,"y":y},"kid":key_id(key.verifying_key()),"jws":sign_jws(&key,"meow-crypto-conformance+jwt",&payload).unwrap()})
    );
}
