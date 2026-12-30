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

/// The control service must answer the cloud's exact probe under the paired TLS key.
/// Current membership and trusted directory checks belong to the cloud.
pub(super) fn verify_host(
    compact: &str,
    peer: &PublicKey,
    host_id: &str,
    probe_id: &str,
) -> Result<(), String> {
    use core_api::host::access::{HostChallenge, CHALLENGE_TYPE};
    use host_protocol::{access, signatures};
    let key = signatures::verifying_key(peer).map_err(|e| e.to_string())?;
    let proof: HostChallenge = signatures::verify_jws(&key, CHALLENGE_TYPE, compact)
        .map_err(|_| "Invalid Host signature")?;
    if proof.host_public_key != *peer
        || proof.status.host_id != host_id
        || proof.status.env != RuntimeEnv::current()
        || proof.probe_id != probe_id
        || proof.exchange_key_hash.is_some()
    {
        return Err("HOST_IDENTITY_CHANGED".into());
    }
    access::validate_challenge(&proof, (now_ms() / 1000) as u64).map_err(|e| e.to_string())
}
