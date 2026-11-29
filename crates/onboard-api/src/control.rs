//! Structural control-session binding, not signature or TLS authentication.
use crate::authority::OperationGrant;
use crate::{hex, key, Environment, Hub, Identity, Plan, Product, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};

pub const CONTROL_PROOF_TYPE: &str = "meow-onboard-control+jws";
pub const HUB_CONTROL_PROOF_TYPE: &str = "meow-onboard-hub-control+jws";
pub const CONTROL_FRAME_LIMIT: usize = 16_384;
pub const CONTROL_CLIENT_HELLO_BYTES: usize = 4 + 1 + 1 + 16 + 65 + 32 + 16;
pub const CONTROL_SERVER_HELLO_BYTES: usize =
    4 + CONTROL_CLIENT_HELLO_BYTES + 16 + 65 + 32 + 16 + 16;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlBinding {
    pub device_nonce: String,
    pub caller_key_id: String,
    pub channel_digest: String,
}

impl ControlBinding {
    /// Derive the expected binding from the actual protected connection. Never
    /// use a second copy supplied by the same request as the expected value.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !hex(&self.device_nonce, 32)
            || !key(&self.caller_key_id)
            || !hex(&self.channel_digest, 64)
        {
            return Err("invalid control connection binding");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ControlAccess {
    Observe,
    Continue,
}

/// A separate Cloud signature purpose from the operation grant. The signed
/// target repeats the exact operation claims; it is not an operating credential.
/// No Debug implementation: an authorization proof must not reach diagnostics.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlGrant {
    pub operation: OperationGrant,
    pub binding: ControlBinding,
    pub access: ControlAccess,
}

impl ControlGrant {
    /// Call only after checking the JWS signature AND CONTROL_PROOF_TYPE. This
    /// also cannot establish current Owner authority; issuance owns that check.
    pub fn validate(
        &self,
        product: &Product,
        plan: &Plan,
        connection: &ControlBinding,
        required: ControlAccess,
        now_ms: u64,
    ) -> Result<(), &'static str> {
        connection.validate()?;
        self.binding.validate()?;
        self.operation.validate(product, plan, now_ms)?;
        if self.binding != *connection
            || (required == ControlAccess::Continue && self.access != ControlAccess::Continue)
        {
            return Err("unauthorized control connection or access");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubControlProof {
    pub protocol_version: u32,
    pub environment: Environment,
    pub product: Identity,
    pub plan: Plan,
    pub binding: ControlBinding,
}

impl HubControlProof {
    /// Verify the ES256 purpose/signature and actual peer point first. This
    /// standalone-Wave boundary accepts only an already admitted explicit Hub.
    /// Future first-Hub adapters require their authenticated durable resolution.
    pub fn validate(
        &self,
        product: &Product,
        plan: &Plan,
        connection: &ControlBinding,
    ) -> Result<(), &'static str> {
        plan.validate(product)?;
        connection.validate()?;
        if self.protocol_version != PROTOCOL_VERSION
            || self.environment != product.environment
            || self.product != product.identity
            || self.plan != *plan
            || self.binding != *connection
            || !matches!(&plan.hub, Hub::Join { key_id, .. } if *key_id == connection.caller_key_id)
        {
            return Err("substituted Hub control proof or connection");
        }
        Ok(())
    }
}
