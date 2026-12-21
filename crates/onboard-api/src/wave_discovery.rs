//! Pre-connection routing for standalone Wave. Inputs are untrusted observations
//! from one peripheral and one live scan. No connection or authorization here.
use crate::{NetworkOwner, Product, Role};
use serde::{Deserialize, Serialize};

pub const WIFI_SETUP: &str = "5aa10010-1c4e-4a9a-9d19-7fc69305c87e";
pub const BLE_ONBOARD: &str = "5aa10020-1c4e-4a9a-9d19-7fc69305c87e";
pub const OPERATING: &str = "5aa10030-1c4e-4a9a-9d19-7fc69305c87e";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radio {
    Client,
    HubRelay,
}

/// A display correlation hint, valid only within a scan. Never a device identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "purpose",
    content = "discoveryId",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum Candidate {
    WifiSetup(#[serde(with = "discovery_id")] [u8; 8]),
    BleOnboard(#[serde(with = "discovery_id")] [u8; 8]),
}

/// Public projection of a single Hub scan. Node, adapter and link references
/// stay with their owner. A matching hint on another Relay adds no new row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayDiscovery {
    pub candidates: std::collections::BTreeSet<Candidate>,
}

mod discovery_id {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8; 8], serializer: S) -> Result<S::Ok, S::Error> {
        if *bytes == [0; 8] {
            return Err(serde::ser::Error::custom("zero discovery ID"));
        }
        serializer.serialize_str(&format!("{:016x}", u64::from_be_bytes(*bytes)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 8], D::Error> {
        let id = String::deserialize(deserializer)?;
        if !crate::hex(&id, 16) || id == "0000000000000000" {
            return Err(serde::de::Error::custom("invalid discovery ID"));
        }
        u64::from_str_radix(&id, 16)
            .map(u64::to_be_bytes)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advertisement {
    Add(Candidate),
    Operating,
}

fn purpose(uuid: &str) -> Option<&'static str> {
    [WIFI_SETUP, BLE_ONBOARD, OPERATING]
        .into_iter()
        .find(|marker| marker.eq_ignore_ascii_case(uuid))
}

impl Advertisement {
    /// Only Service Data observed from this peripheral in the current scan
    /// carries purpose. An OS service list can be cached or synthesized.
    pub fn parse(service_data: &[(&str, &[u8])]) -> Option<Self> {
        let mut fields = service_data
            .iter()
            .filter_map(|(uuid, bytes)| Some((purpose(uuid)?, *bytes)));
        let (marker, bytes) = fields.next()?;
        if fields.next().is_some() {
            return None;
        }
        if marker == OPERATING {
            return (bytes == [1]).then_some(Self::Operating);
        }
        let [1, id @ ..] = bytes else { return None };
        let id: [u8; 8] = id.try_into().ok()?;
        if id == [0; 8] {
            return None;
        }
        Some(Self::Add(match marker {
            WIFI_SETUP => Candidate::WifiSetup(id),
            BLE_ONBOARD => Candidate::BleOnboard(id),
            _ => return None,
        }))
    }
}

impl Candidate {
    /// Only count fresh, usable routes which observed this exact candidate.
    /// The caller must still reserve the selected link before connecting.
    pub fn select_radio(self, client: bool, relay: bool) -> Option<Radio> {
        if client && matches!(self, Self::WifiSetup(_)) {
            Some(Radio::Client)
        } else if relay {
            Some(Radio::HubRelay)
        } else {
            None
        }
    }

    /// Check static product facts after pairing. Firmware still owns dynamic
    /// window, pending-operation and first-network eligibility checks.
    pub fn validate_product(self, product: &Product) -> Result<(), &'static str> {
        product.validate()?;
        let network = &product.network;
        let matches_purpose = match self {
            Self::WifiSetup(_) => network.lan && network.owner == NetworkOwner::Product,
            Self::BleOnboard(_) => !network.lan && network.owner == NetworkOwner::None,
        };
        if product.components.len() != 1
            || product.components[0].role != Role::Wave
            || !network.ble
            || !matches_purpose
        {
            return Err("Wave discovery purpose conflicts with product");
        }
        Ok(())
    }
}
