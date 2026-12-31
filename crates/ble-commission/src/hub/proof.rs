use super::*;

pub(super) fn verify(
    value: &Value,
    peer: &PublicKey,
    candidate: &Candidate,
    nonce: &str,
) -> Result<(), String> {
    if value["fingerprint"] != candidate.fingerprint || value["publicKey"] != candidate.public_key {
        return Err("Hub challenge does not match the selected device".into());
    }
    host_protocol::commission::verify_core_challenge(
        value,
        peer,
        &candidate.host_id,
        RuntimeEnv::current(),
        &candidate.runtime_space_policy,
        nonce,
    )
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
