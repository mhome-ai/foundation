//! First local Hub on a paired Host with an integrated display.
use crate::{Hub, Identity, Plan, Product, Role};
use serde::{Deserialize, Serialize};

pub const CHALLENGE_PATH: &str = "/onboard/authority/host/challenge";
pub const REGISTER_PATH: &str = "/onboard/authority/host/register";

impl Product {
    /// Installed roles only. A supported Plugin is never an installed component.
    pub fn appliance_host(&self) -> Result<&Identity, &'static str> {
        self.validate()?;
        let component = |role| self.components.iter().find(|c| c.role == role);
        let host = &component(Role::Host)
            .ok_or("missing appliance Host")?
            .identity;
        let pod = &component(Role::Pod)
            .ok_or("missing appliance display")?
            .identity;
        if !self.can_host_hub
            || !self.network.lan
            || self.components.len() != 2
            || host.key_id != self.identity.key_id
            || host.key_id == pod.key_id
        {
            return Err("invalid first-Hub appliance");
        }
        Ok(host)
    }
}

/// Proofs are live, borrowed and deliberately not Debug or persistent.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostChallenge<'a> {
    pub product: &'a Product,
    pub authorization_proof: &'a str,
    pub device_nonce: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeReply {
    pub challenge: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterHost<'a> {
    pub product: &'a Product,
    pub authorization_proof: &'a str,
    pub nonce: &'a str,
    pub possession_proof: &'a str,
}

/// Acknowledgement from the authenticated issuer. Not a bearer credential,
/// binding source, or permission to run a Host without the device engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostRegistration {
    pub host: Identity,
    pub plan: Plan,
}

impl HostRegistration {
    pub fn validate(&self, product: &Product, plan: &Plan) -> Result<(), &'static str> {
        plan.validate(product)?;
        if plan.hub != Hub::First || &self.plan != plan || &self.host != product.appliance_host()? {
            return Err("Host registration does not match the first-Hub installation");
        }
        Ok(())
    }
}
