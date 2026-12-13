//! Pre-connection routing for standalone Wave. Inputs are untrusted observations
//! from one peripheral and one live scan. No connection or authorization here.
use crate::{NetworkOwner, Product, Role};

pub const WIFI_SETUP: &str = "5aa10010-1c4e-4a9a-9d19-7fc69305c87e";
pub const BLE_ONBOARD: &str = "5aa10020-1c4e-4a9a-9d19-7fc69305c87e";
pub const OPERATING: &str = "5aa10030-1c4e-4a9a-9d19-7fc69305c87e";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radio {
    Client,
    HubRelay,
}

/// A display correlation hint, valid only within a scan. Never a device identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Candidate {
    WifiSetup([u8; 8]),
    BleOnboard([u8; 8]),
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
    /// Consume normalized advertising UUIDs and service payloads (UUID omitted).
    /// Ignore unrelated services. Never guess a purpose from a partial packet.
    pub fn parse(services: &[&str], service_data: &[(&str, &[u8])]) -> Option<Self> {
        let mut markers = services.iter().filter_map(|uuid| purpose(uuid));
        let marker = markers.next()?;
        if markers.any(|other| other != marker) {
            return None;
        }
        let mut fields = service_data
            .iter()
            .filter_map(|(uuid, bytes)| Some((purpose(uuid)?, *bytes)));
        if marker == OPERATING {
            return fields.next().is_none().then_some(Self::Operating);
        }
        let (service, bytes) = fields.next()?;
        if service != marker || fields.next().is_some() {
            return None;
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
