//! Proofs for one user-approved movement of an existing Plugin Node.
//!
//! The Hub builds the plan from its enrollment and pinned Host discovery. Never
//! let a client select verification keys or assert the requesting user's role.
//! The Hub owns the live Space membership check and the durable decision.
//! These proofs cannot authorize a Host management command or Node login.
use crate::signatures::{random_id, verify_jws, verifying_key};
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use core_api::{host::auth::PublicKey, runtime_space::SpaceIdentity, RuntimeEnv};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The Hub may select a shorter deadline. Reopening a job never renews it.
pub const MAX_DURATION_SECONDS: u64 = 30 * 60;
const CHECK_SECONDS: u64 = 30;
pub(crate) const PURPOSE: &str = "meow-host-plugin-move-check+jwt";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Endpoint {
    pub host_id: String,
    pub host_key: PublicKey,
    pub generation: String,
    pub service_instance_id: String,
    /// Local installation revision including its release and service identity.
    pub revision: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    pub attempt_id: String,
    pub env: RuntimeEnv,
    pub user_id: String,
    pub space: SpaceIdentity,
    pub space_epoch: String,
    pub hub_id: String,
    pub hub_key: PublicKey,
    pub node_type: String,
    pub node_id: String,
    pub service_id: String,
    pub source: Endpoint,
    pub target: Endpoint,
    pub issued_at: u64,
    pub expires_at: u64,
}

impl Plan {
    pub(crate) fn validate(&self, now: u64) -> Result<()> {
        self.space.validate().map_err(anyhow::Error::msg)?;
        ensure!(
            self.issued_at > 0
                && self.issued_at <= now.saturating_add(5)
                && self.expires_at > now
                && self.expires_at > self.issued_at
                && self.expires_at - self.issued_at <= MAX_DURATION_SECONDS,
            "Plugin move is outside its authorization window"
        );
        for field in [
            &self.attempt_id,
            &self.user_id,
            &self.space_epoch,
            &self.hub_id,
            &self.node_type,
            &self.node_id,
            &self.service_id,
            &self.source.host_id,
            &self.source.generation,
            &self.source.service_instance_id,
            &self.source.revision,
            &self.target.host_id,
            &self.target.generation,
            &self.target.service_instance_id,
            &self.target.revision,
        ] {
            ensure!(
                !field.is_empty()
                    && field.len() <= 256
                    && field.trim() == field
                    && !field.chars().any(char::is_control),
                "Invalid Plugin move identity"
            );
        }
        verifying_key(&self.hub_key)?;
        let source = verifying_key(&self.source.host_key)?;
        let target = verifying_key(&self.target.host_key)?;
        ensure!(
            self.source.host_id != self.target.host_id
                && source != target
                && self.source.service_instance_id != self.target.service_instance_id,
            "Plugin move requires two distinct Hosts and installations"
        );
        ensure!(
            serde_json::to_vec(self)?.len() <= 4096,
            "Plugin move is too large"
        );
        Ok(())
    }

    fn digest(&self) -> Result<[u8; 32]> {
        Ok(Sha256::digest(serde_json::to_vec(self)?).into())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Checkpoint {
    BeforePause,
    BeforeTransfer,
    BeforeCommit,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Proof {
    digest: String,
    nonce: String,
    checkpoint: Checkpoint,
    checked_at: u64,
}

/// A single round-trip, consumed on verification. Discard it on restart.
/// Send the nonce and checkpoint to both Hosts over their pinned channels.
pub struct Challenge {
    plan: Plan,
    checkpoint: Checkpoint,
    nonce: String,
    started: Instant,
}

impl Challenge {
    pub fn begin(plan: &Plan, checkpoint: Checkpoint) -> Result<Self> {
        plan.validate(now()?)?;
        Ok(Self {
            plan: plan.clone(),
            checkpoint,
            nonce: random_id(),
            started: Instant::now(),
        })
    }

    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    /// Verify against the immutable original plan, never keys from the replies.
    /// The trusted coordinator must check its own current enrollment, owner and
    /// deadline before acting. Receipt of two proofs alone cannot commit a move.
    /// Persist the returned plan digest with the original deadline. Require
    /// the same digest on subsequent rounds, including after a restart.
    pub fn verify(self, source: &str, target: &str) -> Result<[u8; 32]> {
        let now = now()?;
        self.plan.validate(now)?;
        ensure!(
            self.started.elapsed().as_secs() < CHECK_SECONDS,
            "Plugin move check expired"
        );
        let digest = self.plan.digest()?;
        let expected = URL_SAFE_NO_PAD.encode(digest);
        for (endpoint, reply) in [(&self.plan.source, source), (&self.plan.target, target)] {
            ensure!(reply.len() <= 4096, "Oversized Plugin move proof");
            let proof: Proof = verify_jws(&verifying_key(&endpoint.host_key)?, PURPOSE, reply)?;
            ensure!(
                proof.nonce == self.nonce
                    && proof.checkpoint == self.checkpoint
                    && proof.digest == expected
                    && proof.checked_at <= now.saturating_add(5)
                    && proof.checked_at < self.plan.expires_at
                    && now.saturating_sub(proof.checked_at) < CHECK_SECONDS,
                "Stale or unrelated Plugin move proof"
            );
        }
        Ok(digest)
    }
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

#[cfg(feature = "authority")]
impl Proof {
    pub(crate) fn new(
        plan: &Plan,
        checkpoint: Checkpoint,
        nonce: &str,
        checked_at: u64,
    ) -> Result<Self> {
        ensure!(
            crate::access::valid_secret(nonce),
            "Invalid Plugin move probe"
        );
        Ok(Self {
            digest: URL_SAFE_NO_PAD.encode(plan.digest()?),
            nonce: nonce.into(),
            checkpoint,
            checked_at,
        })
    }
}
