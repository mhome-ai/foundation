//! Transport attachment, independent of role effects and Integration readiness.
use crate::{control::PublicDescription, hex, NetworkOwner, Plan, Product, Role};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Transport {
    Lan { address: SocketAddr },
    BleRelay { session_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attachment {
    pub description: PublicDescription,
    pub plan: Plan,
    pub transport: Transport,
}

impl Attachment {
    pub fn validate(&self) -> Result<[u8; 65], &'static str> {
        let root = self.description.root_point()?;
        let product = &self.description.product;
        self.plan.validate(product)?;
        let network = &product.network;
        let valid = match &self.transport {
            Transport::Lan { address } => {
                let local = match address.ip() {
                    std::net::IpAddr::V4(ip) => {
                        ip.is_private() || ip.is_link_local() || ip.is_loopback()
                    }
                    std::net::IpAddr::V6(ip) => {
                        ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_loopback()
                    }
                };
                network.lan && address.port() != 0 && local
            }
            Transport::BleRelay { session_id } => {
                network.ble
                    && !network.lan
                    && network.owner == NetworkOwner::None
                    && product.components.len() == 1
                    && product.components[0].role == Role::Wave
                    && hex(session_id, 32)
                    && !session_id.bytes().all(|c| c == b'0')
            }
        };
        if !valid {
            return Err("transport conflicts with product or locator");
        }
        Ok(root)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResultQuery {
    pub product: Product,
    pub plan: Plan,
}

/// Preparation acknowledgment only. Device Status is the operation outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentReady {
    pub operation_id: String,
    pub prepared: bool,
}
