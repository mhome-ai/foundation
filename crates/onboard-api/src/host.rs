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

pub const HUB_CHALLENGE_PATH: &str = "/onboard/authority/hub/challenge";
pub const HUB_INITIATE_PATH: &str = "/onboard/authority/hub/initiate";
pub const HUB_SETUP_PROOF_TYPE: &str = "meow-onboard-hub-setup+jws";

/// Supplied only by the trusted local Core adapter, never by the App.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCandidate {
    pub candidate_fingerprint: String,
    pub client_nonce: String,
    pub hub_type: String,
}

impl HubCandidate {
    pub fn validate(&self) -> Result<(), &'static str> {
        let mut parts = self.client_nonce.split('-');
        if !crate::hex(&self.candidate_fingerprint, 64)
            || !crate::id(&self.hub_type)
            || !parts.clone().map(str::len).eq([8, 4, 4, 4, 12])
            || !parts.all(|s| crate::hex(s, s.len()))
        {
            return Err("invalid local Hub candidate");
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupProof {
    pub protocol_version: u32,
    pub challenge_digest: String,
    #[serde(flatten)]
    pub candidate: HubCandidate,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitiateHub<'a> {
    pub product: &'a Product,
    pub authorization_proof: &'a str,
    pub nonce: &'a str,
    pub host_proof: &'a str,
}

/// Single-use Core handoff. Never serialize, persist, log or expose to a controller.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubPermit {
    pub hub_id: String,
    pub outcome: String,
    pub host_verified: bool,
    pub setup_token: String,
    pub expires_in: u64,
    pub commission_session_id: String,
    pub commission_session_secret: String,
}

impl Drop for HubPermit {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.setup_token.zeroize();
        self.commission_session_secret.zeroize();
    }
}

impl HubPermit {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !crate::id(&self.hub_id)
            || self.outcome != "AUTHORIZED"
            || !self.host_verified
            || self.expires_in == 0
            || self.setup_token.trim().is_empty()
            || self.commission_session_id.trim().is_empty()
            || self.commission_session_secret.trim().is_empty()
        {
            return Err("invalid first Hub permit");
        }
        Ok(())
    }
}
