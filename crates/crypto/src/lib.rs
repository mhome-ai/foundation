//! MeowLink's ES256 encoding profile. This crate does not decide authorization,
//! token lifetimes, trusted issuers, key custody or onboarding transitions.
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::{
    ecdsa::{signature::Verifier, Signature},
    pkcs8::{DecodePrivateKey, EncodePrivateKey},
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(all(feature = "android-keystore", target_os = "android"))]
pub mod android_keystore;
#[cfg(all(
    feature = "apple-keychain",
    any(target_os = "macos", target_os = "ios")
))]
pub mod apple_keychain;
pub mod custody;
#[cfg(all(
    feature = "service-account",
    any(target_os = "linux", target_os = "macos")
))]
pub mod service_account;
#[cfg(feature = "tls")]
pub mod tls;
mod unique_json;
pub use p256::ecdsa::{SigningKey, VerifyingKey};

pub const MAX_COMPACT_BYTES: usize = 16_384;
pub const MAX_HEADER_BYTES: usize = 512;
pub const MAX_PURPOSE_BYTES: usize = 128;

pub fn encode_key(key: &SigningKey) -> Result<String> {
    Ok(B64.encode(key.to_pkcs8_der()?.as_bytes()))
}

pub fn decode_key(value: &str) -> Result<SigningKey> {
    ensure!(value.len() <= 2048, "private key encoding too large");
    Ok(SigningKey::from_pkcs8_der(&B64.decode(value)?)?)
}

pub fn public_coordinates(key: &VerifyingKey) -> (String, String) {
    let point = key.to_sec1_point(false);
    (
        B64.encode(point.x().expect("finite P-256 key")),
        B64.encode(point.y().expect("finite P-256 key")),
    )
}

pub fn verifying_key(x: &str, y: &str) -> Result<VerifyingKey> {
    ensure!(x.len() == 43 && y.len() == 43, "invalid P-256 coordinates");
    let mut point = [0u8; 65];
    point[0] = 4;
    ensure!(
        B64.decode_slice(x, &mut point[1..33])? == 32,
        "invalid x coordinate"
    );
    ensure!(
        B64.decode_slice(y, &mut point[33..])? == 32,
        "invalid y coordinate"
    );
    Ok(VerifyingKey::from_sec1_bytes(&point)?)
}

/// RFC 7638 SHA-256 thumbprint. A key ID is not a durable product/Host/Pod ID.
pub fn key_id(key: &VerifyingKey) -> String {
    let (x, y) = public_coordinates(key);
    let canonical = format!("{{\"crv\":\"P-256\",\"kty\":\"EC\",\"x\":\"{x}\",\"y\":\"{y}\"}}");
    B64.encode(Sha256::digest(canonical.as_bytes()))
}

/// KMS/ASN.1 boundary only. DER is never accepted as a compact JWS signature.
pub fn signature_from_der(der: &[u8]) -> Result<[u8; 64]> {
    ensure!(der.len() <= 72, "P-256 DER signature too large");
    Ok(Signature::from_der(der)?.to_bytes().into())
}

pub fn signature_to_der(raw: &[u8]) -> Result<Vec<u8>> {
    Ok(Signature::from_slice(raw)?.to_der().as_bytes().to_vec())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Header {
    alg: String,
    typ: String,
    kid: String,
}

fn validate_purpose(purpose: &str) -> Result<()> {
    ensure!(
        !purpose.is_empty()
            && purpose.len() <= MAX_PURPOSE_BYTES
            && purpose.bytes().all(|b| b.is_ascii_graphic()),
        "invalid JWS purpose"
    );
    Ok(())
}

struct Compact<'a> {
    header: Header,
    signed: &'a str,
    payload: &'a str,
    signature: Signature,
}

fn parse_compact(value: &str) -> Result<Compact<'_>> {
    ensure!(value.len() <= MAX_COMPACT_BYTES, "signed message too large");
    let mut parts = value.split('.');
    let header = parts.next().context("missing JWS header")?;
    let payload = parts.next().context("missing JWS payload")?;
    let signature = parts.next().context("missing JWS signature")?;
    ensure!(
        parts.next().is_none() && !payload.is_empty(),
        "invalid compact JWS"
    );
    ensure!(
        header.len() <= MAX_HEADER_BYTES.div_ceil(3) * 4,
        "JWS header too large"
    );
    let header_bytes = B64.decode(header)?;
    ensure!(
        header_bytes.len() <= MAX_HEADER_BYTES,
        "JWS header too large"
    );
    let header: Header = serde_json::from_slice(&header_bytes)?;
    ensure!(header.alg == "ES256", "unexpected JWS algorithm");
    validate_purpose(&header.typ)?;
    ensure!(
        header.kid.len() == 43 && B64.decode(&header.kid)?.len() == 32,
        "invalid key ID"
    );
    ensure!(signature.len() == 86, "invalid ES256 signature length");
    let signature = Signature::from_slice(&B64.decode(signature)?)?;
    Ok(Compact {
        header,
        signed: value.rsplit_once('.').context("invalid compact JWS")?.0,
        payload,
        signature,
    })
}

/// Signs JSON bytes once; verifiers never reserialize the signed input.
pub fn sign_jws(key: &SigningKey, purpose: &str, payload: &impl Serialize) -> Result<String> {
    sign_jws_with(key, purpose, payload)
}

/// Signs through a platform handle without exporting or reconstructing its key.
pub fn sign_jws_with(
    key: &dyn custody::P256Signer,
    purpose: &str,
    payload: &impl Serialize,
) -> Result<String> {
    validate_purpose(purpose)?;
    let public_key = VerifyingKey::from_sec1_bytes(&key.public_key_sec1())?;
    let payload = serde_json::to_vec(payload)?;
    ensure!(
        payload.len() <= MAX_COMPACT_BYTES,
        "signed message too large"
    );
    unique_json::validate(&payload)?;
    let header = Header {
        alg: "ES256".into(),
        typ: purpose.into(),
        kid: key_id(&public_key),
    };
    let data = format!(
        "{}.{}",
        B64.encode(serde_json::to_vec(&header)?),
        B64.encode(payload)
    );
    ensure!(
        data.len() + 1 + 86 <= MAX_COMPACT_BYTES,
        "signed message too large"
    );
    let signature = key.sign_es256(data.as_bytes())?;
    Signature::from_slice(&signature)?;
    Ok(format!("{data}.{}", B64.encode(signature)))
}

/// Checks encoding, key, purpose and signature. The caller MUST then check the
/// protocol's issuer, audience, target, nonce, time and authorization rules.
pub fn verify_jws<T: DeserializeOwned>(
    key: &VerifyingKey,
    purpose: &str,
    value: &str,
) -> Result<T> {
    let compact = parse_compact(value)?;
    ensure!(
        compact.header.typ == purpose && compact.header.kid == key_id(key),
        "unexpected JWS key or purpose"
    );
    key.verify(compact.signed.as_bytes(), &compact.signature)?;
    decode_payload(compact.payload)
}

/// Unauthenticated key-selection hint after bounded ES256/purpose parsing.
/// Resolve it only in the caller's trusted directory, then call `verify_jws`.
/// This does not authenticate the key ID, payload, signature or token lifetime.
pub fn inspect_unverified_key_id(value: &str, purpose: &str) -> Result<String> {
    let compact = parse_compact(value)?;
    ensure!(compact.header.typ == purpose, "unexpected JWS purpose");
    Ok(compact.header.kid)
}

fn decode_payload<T: DeserializeOwned>(encoded: &str) -> Result<T> {
    let bytes = B64.decode(encoded)?;
    unique_json::validate(&bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Unauthenticated inspection for key selection/bootstrap only. NEVER use this
/// result as proof of identity, permission or trusted time; verify before use.
pub fn inspect_unverified_payload(value: &str) -> Result<serde_json::Value> {
    decode_payload(parse_compact(value)?.payload)
}
