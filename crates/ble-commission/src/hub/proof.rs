use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use sha2::{Digest, Sha256};

pub(super) fn verify(
    value: &Value,
    peer: &PublicKey,
    candidate: &Candidate,
    nonce: &str,
) -> Result<(), String> {
    let env: RuntimeEnv =
        serde_json::from_value(value.get("env").cloned().ok_or("Missing Hub environment")?)
            .map_err(|e| e.to_string())?;
    let policy: RuntimeSpacePolicy =
        serde_json::from_value(value["runtimeSpacePolicy"].clone()).map_err(|e| e.to_string())?;
    policy.validate().map_err(str::to_owned)?;
    let host_key: PublicKey =
        serde_json::from_value(value["hostPublicKey"].clone()).map_err(|e| e.to_string())?;
    if env != RuntimeEnv::current()
        || policy != candidate.runtime_space_policy
        || host_key != *peer
        || value["nonce"] != nonce
        || value["hostId"] != candidate.host_id
        || value["fingerprint"] != candidate.fingerprint
        || value["publicKey"] != candidate.public_key
    {
        return Err(
            "Hub challenge does not match the selected device, Space policy or TLS peer".into(),
        );
    }
    if candidate.public_key.len() != 88 {
        return Err("Invalid Hub public key encoding".into());
    }
    let bytes = STANDARD
        .decode(&candidate.public_key)
        .map_err(|e| e.to_string())?;
    if bytes.len() != 65
        || bytes[0] != 4
        || STANDARD.encode(&bytes) != candidate.public_key
        || hex::encode(Sha256::digest(&bytes)) != candidate.fingerprint
    {
        return Err("Invalid Hub public key or fingerprint".into());
    }
    let key = VerifyingKey::from_sec1_bytes(&bytes).map_err(|e| e.to_string())?;
    for (name, payload) in [
        ("signature", nonce.as_bytes().to_vec()),
        (
            "hostTlsSignature",
            core_api::hub_commission_tls_payload(
                nonce,
                &candidate.host_id,
                &host_key,
                env,
                &policy,
            ),
        ),
    ] {
        let encoded = text(value, name)?;
        if encoded.len() != 88 {
            return Err("Invalid Hub signature encoding".into());
        }
        let raw = STANDARD.decode(&encoded).map_err(|e| e.to_string())?;
        if raw.len() != 64 || STANDARD.encode(&raw) != encoded {
            return Err("Invalid Hub signature encoding".into());
        }
        let signature = Signature::from_slice(&raw).map_err(|e| e.to_string())?;
        key.verify(&payload, &signature)
            .map_err(|_| "Invalid Hub identity proof".to_owned())?;
    }
    Ok(())
}
