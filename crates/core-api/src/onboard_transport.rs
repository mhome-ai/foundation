//! Direct Client-to-Core protocol. The session selects a single authorized
//! byte stream. There are deliberately no Node, device address or GATT fields.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};

pub const OPEN: &str = "/onboard/ble/open";
pub const EXCHANGE: &str = "/onboard/ble/exchange";
pub const CLOSE: &str = "/onboard/ble/close";
pub const MAX_BYTES: usize = 4096;
pub const MAX_REQUEST_BYTES: usize = 6144;

pub fn is_transport(target: &str) -> bool {
    matches!(target, OPEN | EXCHANGE | CLOSE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Channel {
    Public,
    Control,
}

/// Instantiate with onboard_api::wave_discovery::Candidate. Keep the Core
/// wire package independent of the device cryptography implementation.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Open<T> {
    pub candidate: T,
    pub channel: Channel,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Session {
    pub session_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Exchange {
    pub session_id: String,
    pub sequence: u32,
    pub data: Chunk,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Received {
    pub sequence: u32,
    pub data: Chunk,
    pub eof: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Closed {
    pub released: bool,
}

/// Empty data is a bounded read. Only opaque bytes are permitted. No Debug.
#[derive(Default)]
pub struct Chunk(Vec<u8>);

impl Chunk {
    pub fn new(bytes: Vec<u8>) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("onboarding chunk exceeds limit");
        }
        Ok(Self(bytes))
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}
impl Serialize for Chunk {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&URL_SAFE_NO_PAD.encode(&self.0))
    }
}
impl<'de> Deserialize<'de> for Chunk {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        if text.len() > (MAX_BYTES * 4).div_ceil(3) {
            return Err(serde::de::Error::custom("onboarding chunk exceeds limit"));
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(text)
            .map_err(|_| serde::de::Error::custom("invalid onboarding chunk"))?;
        Self::new(bytes).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};
    #[test]
    fn transport_is_closed_and_bounded() {
        for target in [OPEN, EXCHANGE, CLOSE] {
            assert!(is_transport(target));
        }
        for target in [
            "/node/ble/v1/open",
            "/app/onboard/attach",
            "/onboard/ble/write",
            "/onboard/ble/open/",
        ] {
            assert!(!is_transport(target));
        }
        assert!(from_value::<Session>(json!({"sessionId":"x","hubId":"other"})).is_err());
        assert!(from_value::<Exchange>(
            json!({"sessionId":"x","sequence":1,"data":"","nodeId":"other"})
        )
        .is_err());
        assert!(from_value::<Open<String>>(
            json!({"candidate":"id","channel":"control","characteristic":"anything"})
        )
        .is_err());
        assert!(
            from_value::<Open<String>>(json!({"candidate":"id","channel":"operating"})).is_err()
        );
        for n in [0, 1, MAX_BYTES] {
            let msg = Exchange {
                session_id: "a".repeat(32),
                sequence: u32::MAX,
                data: Chunk::new(vec![255; n]).unwrap(),
            };
            let body = serde_json::to_string(&msg).unwrap();
            assert!(body.len() <= MAX_REQUEST_BYTES);
            assert_eq!(
                serde_json::from_str::<Exchange>(&body)
                    .unwrap()
                    .data
                    .into_bytes(),
                vec![255; n]
            );
        }
        assert!(Chunk::new(vec![0; MAX_BYTES + 1]).is_err());
        for value in [
            json!("QQ=="),
            json!("+?"),
            json!(URL_SAFE_NO_PAD.encode(vec![0; MAX_BYTES + 1])),
        ] {
            assert!(from_value::<Chunk>(value).is_err());
        }
    }
}
