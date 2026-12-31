//! Checks shared by a selected LAN candidate and an installed local Core.
use base64::{engine::general_purpose::STANDARD, Engine};
use core_api::{host::auth::PublicKey, runtime_space::RuntimeSpacePolicy, RuntimeEnv};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Verify the live Core identity and its binding to this TLS peer and Space policy.
/// The caller also matches any previously selected candidate before use.
pub fn verify_core_challenge(
    value: &Value,
    peer: &PublicKey,
    host_id: &str,
    expected_env: RuntimeEnv,
    expected_policy: &RuntimeSpacePolicy,
    nonce: &str,
) -> Result<(), String> {
    let env: RuntimeEnv =
        serde_json::from_value(value.get("env").cloned().ok_or("Missing Hub environment")?)
            .map_err(|e| e.to_string())?;
    let public_key = value["publicKey"].as_str().ok_or("Missing Core key")?;
    let policy: RuntimeSpacePolicy =
        serde_json::from_value(value["runtimeSpacePolicy"].clone()).map_err(|e| e.to_string())?;
    policy.validate().map_err(str::to_owned)?;
    let host_key: PublicKey =
        serde_json::from_value(value["hostPublicKey"].clone()).map_err(|e| e.to_string())?;
    if env != expected_env
        || &policy != expected_policy
        || host_key != *peer
        || value["nonce"] != nonce
        || value["hostId"] != host_id
    {
        return Err(
            "Hub challenge does not match the selected device, Space policy or TLS peer".into(),
        );
    }
    if public_key.len() != 88 {
        return Err("Invalid Hub public key encoding".into());
    }
    let bytes = STANDARD.decode(public_key).map_err(|e| e.to_string())?;
    if bytes.len() != 65
        || bytes[0] != 4
        || STANDARD.encode(&bytes) != public_key
        || value["fingerprint"] != format!("{:x}", Sha256::digest(&bytes))
    {
        return Err("Invalid Hub public key or fingerprint".into());
    }
    let key = VerifyingKey::from_sec1_bytes(&bytes).map_err(|e| e.to_string())?;
    for (name, payload) in [
        ("signature", nonce.as_bytes().to_vec()),
        (
            "hostTlsSignature",
            core_api::hub_commission_tls_payload(nonce, host_id, &host_key, env, &policy),
        ),
    ] {
        let encoded = value[name].as_str().ok_or("Missing Hub signature")?;
        if encoded.len() != 88 {
            return Err("Invalid Hub signature encoding".into());
        }
        let raw = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
        if raw.len() != 64 || STANDARD.encode(&raw) != encoded {
            return Err("Invalid Hub signature encoding".into());
        }
        let signature = Signature::from_slice(&raw).map_err(|e| e.to_string())?;
        key.verify(&payload, &signature)
            .map_err(|_| "Invalid Hub identity proof".to_owned())?;
    }
    Ok(())
}
