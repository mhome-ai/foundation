//! Transport attachment, independent of role effects and Integration readiness.
use crate::{control::PublicDescription, Plan};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanAttachment {
    pub description: PublicDescription,
    pub plan: Plan,
    pub address: SocketAddr,
}

impl LanAttachment {
    pub fn validate(&self) -> Result<[u8; 65], &'static str> {
        let root = self.description.root_point()?;
        self.plan.validate(&self.description.product)?;
        if !self.description.product.network.lan || self.address.port() == 0 {
            return Err("invalid LAN attachment");
        }
        let local = match self.address.ip() {
            std::net::IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
            std::net::IpAddr::V6(ip) => {
                ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_loopback()
            }
        };
        if !local {
            return Err("LAN attachment requires a local address");
        }
        Ok(root)
    }
}

/// Preparation acknowledgment only. Device Status is the operation outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentReady {
    pub operation_id: String,
    pub prepared: bool,
}
