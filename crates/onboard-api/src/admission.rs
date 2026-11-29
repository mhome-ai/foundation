//! Wave role possession/candidate/receipt claims. These checks do not replace
//! actual signatures, pinned carriers, online approval or durable credential IO.
use crate::{hex, key, Hub, Identity, Plan, Product, Role, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const WAVE_POSSESSION_TYPE: &str = "meow-onboard-wave-possession+jws";
pub const WAVE_CANDIDATE_TYPE: &str = "meow-onboard-wave-candidate+jws";
pub const WAVE_COMMITTED_TYPE: &str = "meow-onboard-wave-committed+jws";

fn operation_proof(proof: &str) -> bool {
    !proof.is_empty() && proof.len() <= 8192 && proof.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// Device request before it has a native grant. Actual Cloud approval and root
/// possession precede candidate creation. Deliberately not Debug: contains proof.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaveBegin {
    pub product: Product,
    pub operation_proof: String,
    pub device_nonce: String,
    pub profile: String,
}

impl WaveBegin {
    pub fn validate(&self, authenticated_product: &Product) -> Result<(), &'static str> {
        authenticated_product.validate()?;
        if self.product != *authenticated_product
            || !operation_proof(&self.operation_proof)
            || !hex(&self.device_nonce, 32)
            || !hex(&self.profile, 64)
        {
            return Err("invalid Wave begin request or authenticated product");
        }
        Ok(())
    }
}

/// The one idempotent confirmation command, also used after explicit recovery.
/// Shape validation is not authority. Core must check the current proof online,
/// actual pinned product/Plan and its complete durable candidate before mutation.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaveCommit {
    pub operation_proof: String,
    pub grant_id: String,
    pub attempt_id: String,
    pub device_nonce: String,
    pub profile: String,
}

impl WaveCommit {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !operation_proof(&self.operation_proof)
            || !hex(&self.grant_id, 32)
            || !hex(&self.attempt_id, 32)
            || !hex(&self.device_nonce, 32)
            || !hex(&self.profile, 64)
        {
            return Err("invalid Wave confirmation request");
        }
        Ok(())
    }
}

/// Expected facts from the actual operation and authenticated Core connection.
/// For first-Hub products, admitted_hub is the authenticated durable resolution,
/// not a replacement Plan or a caller-supplied success boolean.
pub struct AdmissionContext<'a> {
    pub product: &'a Product,
    pub plan: &'a Plan,
    pub admitted_hub: &'a Identity,
    pub nonce: &'a str,
    pub channel_digest: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WavePossession {
    pub protocol_version: u32,
    pub environment: crate::Environment,
    pub product: Identity,
    pub plan: Plan,
    pub component: Identity,
    pub hub: Identity,
    pub nonce: String,
    pub channel_digest: String,
}

fn target(
    protocol: u32,
    environment: crate::Environment,
    product: &Identity,
    plan: &Plan,
    component: &Identity,
    hub: &Identity,
    context: &AdmissionContext<'_>,
) -> Result<(), &'static str> {
    context.plan.validate(context.product)?;
    context.admitted_hub.validate()?;
    if protocol != PROTOCOL_VERSION
        || environment != context.product.environment
        || *product != context.product.identity
        || plan != context.plan
        || hub != context.admitted_hub
        || !context
            .product
            .components
            .iter()
            .any(|c| c.role == Role::Wave && c.identity == *component)
        || matches!(&plan.hub, Hub::Join { hub_id, key_id } if hub.id != *hub_id || hub.key_id != *key_id)
    {
        return Err("substituted Wave admission target");
    }
    Ok(())
}

impl WavePossession {
    pub fn validate(&self, context: &AdmissionContext<'_>) -> Result<(), &'static str> {
        target(
            self.protocol_version,
            self.environment,
            &self.product,
            &self.plan,
            &self.component,
            &self.hub,
            context,
        )?;
        if !hex(context.nonce, 32)
            || self.nonce != context.nonce
            || !hex(context.channel_digest, 64)
            || self.channel_digest != context.channel_digest
        {
            return Err("substituted Wave possession challenge or channel");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdmissionFact {
    pub protocol_version: u32,
    pub environment: crate::Environment,
    pub product: Identity,
    pub plan: Plan,
    pub component: Identity,
    pub hub: Identity,
    pub grant_id: String,
    pub attempt_id: String,
    pub candidate_key_id: String,
    pub device_nonce: String,
    pub channel_digest: String,
}

impl AdmissionFact {
    pub fn validate(&self, context: &AdmissionContext<'_>) -> Result<(), &'static str> {
        target(
            self.protocol_version,
            self.environment,
            &self.product,
            &self.plan,
            &self.component,
            &self.hub,
            context,
        )?;
        if !hex(&self.grant_id, 32)
            || !hex(&self.attempt_id, 32)
            || !key(&self.candidate_key_id)
            || self.candidate_key_id == context.product.identity.key_id
            || self.candidate_key_id == context.admitted_hub.key_id
            || context
                .product
                .components
                .iter()
                .any(|c| c.identity.key_id == self.candidate_key_id)
            || !hex(context.nonce, 32)
            || self.device_nonce != context.nonce
            || !hex(context.channel_digest, 64)
            || self.channel_digest != context.channel_digest
        {
            return Err("invalid candidate identity or reflected nonce/channel");
        }
        Ok(())
    }

    /// After validating both claims and signatures, compare the immutable tuple
    /// with the actual saved candidate. Only freshness changes on reconciliation.
    pub fn same_candidate(&self, saved: &Self) -> bool {
        self.protocol_version == saved.protocol_version
            && self.environment == saved.environment
            && self.product == saved.product
            && self.plan == saved.plan
            && self.component == saved.component
            && self.hub == saved.hub
            && self.grant_id == saved.grant_id
            && self.attempt_id == saved.attempt_id
            && self.candidate_key_id == saved.candidate_key_id
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaveCandidateProof {
    pub fact: AdmissionFact,
    pub public_point: String,
}

impl WaveCandidateProof {
    /// Actual P-256 on-curve parsing, candidate ES256 signature and authenticated
    /// Hub authorization are mandatory in the crypto adapter beyond this shape.
    pub fn validate(&self, context: &AdmissionContext<'_>) -> Result<(), &'static str> {
        self.fact.validate(context)?;
        if !hex(&self.public_point, 130) || !self.public_point.starts_with("04") {
            return Err("invalid uncompressed candidate point encoding");
        }
        let nibble = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
        let point: Vec<_> = self
            .public_point
            .as_bytes()
            .chunks_exact(2)
            .map(|p| nibble(p[0]) * 16 + nibble(p[1]))
            .collect();
        let digest: String = Sha256::digest(&point)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if self.fact.candidate_key_id != format!("p256:{digest}") {
            return Err("candidate point does not match its fingerprint");
        }
        Ok(())
    }
}
