//! Canonical Thread 1.3/1.4 Active Operational Dataset TLV codec, validator, and digest engine.
//!
//! Mirrors OpenThread's MeshCoP Dataset TLV wire layout so Core and ESP-IDF Border Routers
//! compute identical `datasetDigest` values regardless of OpenThread's internal TLV ordering.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;

pub const MAX_DATASET_BYTES: usize = 254;
pub const MAX_DATASET_HEX_LEN: usize = MAX_DATASET_BYTES * 2;
pub const MAX_NETWORK_NAME_BYTES: usize = 16;
pub const NETWORK_KEY_LEN: usize = 16;
pub const EXT_PAN_ID_LEN: usize = 8;
pub const MESH_LOCAL_PREFIX_LEN: usize = 8;
pub const ACTIVE_TIMESTAMP_LEN: usize = 8;
pub const MAX_PSKC_LEN: usize = 16;
pub const CHANNEL_PAGE_24GHZ: u8 = 0;
pub const MIN_24GHZ_CHANNEL: u8 = 11;
pub const MAX_24GHZ_CHANNEL: u8 = 26;
pub const BROADCAST_PAN_ID: u16 = 0xFFFF;
/// Default 2.4 GHz IEEE 802.15.4 channel mask (channels 11..=26) in big-endian bit order.
/// OpenThread bit 31 = channel 0, bit (31 - ch) = channel `ch`, so channels 11..=26 = 0x001fffe0.
pub const DEFAULT_24GHZ_CHANNEL_MASK: u32 = 0x001f_ffe0;

/// MeshCoP Operational Dataset TLV type IDs (`openthread/dataset.h`).
pub mod tlv_type {
    pub const CHANNEL: u8 = 0;
    pub const PAN_ID: u8 = 1;
    pub const EXT_PAN_ID: u8 = 2;
    pub const NETWORK_NAME: u8 = 3;
    pub const PSKC: u8 = 4;
    pub const NETWORK_KEY: u8 = 5;
    pub const MESH_LOCAL_PREFIX: u8 = 7;
    pub const SECURITY_POLICY: u8 = 12;
    pub const ACTIVE_TIMESTAMP: u8 = 14;
    pub const PENDING_TIMESTAMP: u8 = 51;
    pub const DELAY_TIMER: u8 = 52;
    pub const CHANNEL_MASK: u8 = 53;
    pub const WAKEUP_CHANNEL: u8 = 74;
}

/// Active Timestamp parsed from TLV type 14 (48-bit seconds, 15-bit ticks, 1-bit authoritative).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadActiveTimestamp {
    pub seconds: u64,
    pub ticks: u16,
    pub authoritative: bool,
}

impl ThreadActiveTimestamp {
    pub const MAX_SECONDS: u64 = (1u64 << 48) - 1;
    pub const MAX_TICKS: u16 = 0x7FFF;

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.seconds > Self::MAX_SECONDS {
            return Err("Thread Active Timestamp seconds exceeds 48-bit bound");
        }
        if self.ticks > Self::MAX_TICKS {
            return Err("Thread Active Timestamp ticks exceeds 15-bit bound");
        }
        Ok(())
    }

    pub fn to_bytes(self) -> Result<[u8; ACTIVE_TIMESTAMP_LEN], &'static str> {
        self.validate()?;
        let raw =
            (self.seconds << 16) | (u64::from(self.ticks) << 1) | u64::from(self.authoritative);
        Ok(raw.to_be_bytes())
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, &'static str> {
        let arr: [u8; ACTIVE_TIMESTAMP_LEN] = bytes
            .try_into()
            .map_err(|_| "Thread Active Timestamp TLV must be 8 bytes")?;
        let raw = u64::from_be_bytes(arr);
        Ok(Self {
            seconds: raw >> 16,
            ticks: ((raw >> 1) & 0x7FFF) as u16,
            authoritative: (raw & 1) != 0,
        })
    }
}

/// Sanitized non-secret summary of a Thread Active Operational Dataset.
/// Never carries `networkKey`, `pskc`, or raw TLV bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadDatasetSummary {
    pub network_name: String,
    pub extended_pan_id: String,
    pub pan_id: u16,
    pub channel: u8,
    pub mesh_local_prefix: String,
    pub active_timestamp: ThreadActiveTimestamp,
    /// Lowercase 64-hex SHA-256 over canonically sorted (ascending TLV type) active TLV bytes.
    pub dataset_digest: String,
    /// True when all 10 OpenThread FTD/Border Router active dataset TLVs are present.
    pub complete_for_border_router: bool,
}

impl ThreadDatasetSummary {
    pub fn validate(&self) -> Result<(), &'static str> {
        validate_network_name(&self.network_name)?;
        if !is_lower_hex_len(&self.extended_pan_id, EXT_PAN_ID_LEN * 2) {
            return Err("extendedPanId must be 16 lowercase hexadecimal characters");
        }
        if self.pan_id == BROADCAST_PAN_ID {
            return Err("panId must not be 0xffff");
        }
        if !(MIN_24GHZ_CHANNEL..=MAX_24GHZ_CHANNEL).contains(&self.channel) {
            return Err("channel must be in 11..=26");
        }
        validate_mesh_local_prefix_cidr(&self.mesh_local_prefix)?;
        self.active_timestamp.validate()?;
        if !is_lower_hex_len(&self.dataset_digest, 64) {
            return Err("datasetDigest must be 64 lowercase hexadecimal characters");
        }
        Ok(())
    }
}

/// Parsed Active Operational Dataset retaining canonical TLV bytes alongside sanitized summary.
/// Deliberately omits secret bytes from `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct ParsedActiveDataset {
    pub summary: ThreadDatasetSummary,
    canonical_bytes: Vec<u8>,
}

impl fmt::Debug for ParsedActiveDataset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedActiveDataset")
            .field("summary", &self.summary)
            .field("canonical_len", &self.canonical_bytes.len())
            .finish()
    }
}

impl ParsedActiveDataset {
    pub fn canonical_bytes(&self) -> &[u8] {
        &self.canonical_bytes
    }

    pub fn canonical_hex(&self) -> String {
        encode_lower_hex(&self.canonical_bytes)
    }
}

/// Complete inputs required to construct a canonical Thread Active Operational Dataset.
/// Deliberately redacts secret key fields in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct ActiveDatasetBuildInput {
    pub active_timestamp: ThreadActiveTimestamp,
    pub channel: u8,
    pub pan_id: u16,
    pub extended_pan_id: [u8; EXT_PAN_ID_LEN],
    pub network_name: String,
    pub network_key: [u8; NETWORK_KEY_LEN],
    pub pskc: [u8; MAX_PSKC_LEN],
    /// First byte MUST be `0xfd` (IPv6 ULA /64 mesh-local prefix).
    pub mesh_local_prefix: [u8; MESH_LOCAL_PREFIX_LEN],
    /// Default Thread 1.2+/1.3/1.4 security policy: rotation 672 hours + standard flags `[0xff, 0xf8]`.
    pub security_policy_rotation_hours: u16,
    pub security_policy_flags: [u8; 2],
    pub channel_mask_24ghz: u32,
}

impl fmt::Debug for ActiveDatasetBuildInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActiveDatasetBuildInput")
            .field("active_timestamp", &self.active_timestamp)
            .field("channel", &self.channel)
            .field("pan_id", &self.pan_id)
            .field("extended_pan_id", &encode_lower_hex(&self.extended_pan_id))
            .field("network_name", &self.network_name)
            .field("network_key", &"[REDACTED]")
            .field("pskc", &"[REDACTED]")
            .field(
                "mesh_local_prefix",
                &format_mesh_local_prefix(&self.mesh_local_prefix),
            )
            .finish()
    }
}

impl ActiveDatasetBuildInput {
    /// Standard Thread 1.3/1.4 default security policy: 672h rotation, `[0xff, 0xf8]`
    /// (ObtainNetworkKey, NativeCommissioning, Routers, ExternalCommissioning, Commercial=off,
    /// AutonomousEnrollment=off, NetworkKeyProvisioning=off, NonCcmRouters=on, VersionThreshold=0).
    pub const DEFAULT_ROTATION_HOURS: u16 = 672;
    pub const DEFAULT_SECURITY_FLAGS: [u8; 2] = [0xFF, 0xF8];

    pub fn build(&self) -> Result<ParsedActiveDataset, &'static str> {
        self.active_timestamp.validate()?;
        if !(MIN_24GHZ_CHANNEL..=MAX_24GHZ_CHANNEL).contains(&self.channel) {
            return Err("Thread channel must be in 11..=26");
        }
        if self.pan_id == BROADCAST_PAN_ID {
            return Err("Thread PAN ID must not be 0xffff");
        }
        validate_network_name(&self.network_name)?;
        if self.mesh_local_prefix[0] != 0xFD {
            return Err("Thread mesh-local prefix must start with 0xfd (ULA)");
        }
        let channel_bit = 1u32 << (31 - u32::from(self.channel));
        if (self.channel_mask_24ghz & channel_bit) == 0 {
            return Err("Thread channelMask must include the selected channel");
        }

        let mut tlvs: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
        let ch_bytes = u16::from(self.channel).to_be_bytes();
        tlvs.insert(
            tlv_type::CHANNEL,
            vec![CHANNEL_PAGE_24GHZ, ch_bytes[0], ch_bytes[1]],
        );
        tlvs.insert(tlv_type::PAN_ID, self.pan_id.to_be_bytes().to_vec());
        tlvs.insert(tlv_type::EXT_PAN_ID, self.extended_pan_id.to_vec());
        tlvs.insert(
            tlv_type::NETWORK_NAME,
            self.network_name.as_bytes().to_vec(),
        );
        tlvs.insert(tlv_type::PSKC, self.pskc.to_vec());
        tlvs.insert(tlv_type::NETWORK_KEY, self.network_key.to_vec());
        tlvs.insert(tlv_type::MESH_LOCAL_PREFIX, self.mesh_local_prefix.to_vec());
        let rot = self.security_policy_rotation_hours.to_be_bytes();
        tlvs.insert(
            tlv_type::SECURITY_POLICY,
            vec![
                rot[0],
                rot[1],
                self.security_policy_flags[0],
                self.security_policy_flags[1],
            ],
        );
        tlvs.insert(
            tlv_type::ACTIVE_TIMESTAMP,
            self.active_timestamp.to_bytes()?.to_vec(),
        );
        let mask = self.channel_mask_24ghz.to_be_bytes();
        tlvs.insert(
            tlv_type::CHANNEL_MASK,
            vec![CHANNEL_PAGE_24GHZ, 4, mask[0], mask[1], mask[2], mask[3]],
        );

        let canonical_bytes = serialize_canonical(&tlvs)?;
        parse_active_dataset_bytes(&canonical_bytes)
    }
}

/// Parse, validate, and canonicalize a hexadecimal Thread Active Operational Dataset.
pub fn parse_active_dataset_hex(hex: &str) -> Result<ParsedActiveDataset, &'static str> {
    let bytes = decode_dataset_hex(hex)?;
    parse_active_dataset_bytes(&bytes)
}

/// Parse, validate, and canonicalize raw Thread Active Operational Dataset TLV bytes.
pub fn parse_active_dataset_bytes(bytes: &[u8]) -> Result<ParsedActiveDataset, &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_DATASET_BYTES {
        return Err("Thread operational dataset must be 1..=254 bytes");
    }

    let mut tlvs: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        if cursor + 2 > bytes.len() {
            return Err("Truncated Thread dataset TLV header");
        }
        let kind = bytes[cursor];
        let len = bytes[cursor + 1];
        if len == 0xFF {
            return Err("Extended Thread dataset TLVs are not allowed");
        }
        let value_start = cursor + 2;
        let value_end = value_start + usize::from(len);
        if value_end > bytes.len() {
            return Err("Truncated Thread dataset TLV value");
        }
        if kind == tlv_type::PENDING_TIMESTAMP || kind == tlv_type::DELAY_TIMER {
            return Err("Pending dataset TLVs are not valid in an Active Operational Dataset");
        }
        let value = &bytes[value_start..value_end];
        if tlvs.contains_key(&kind) {
            return Err("Duplicate TLV type in Thread operational dataset");
        }
        validate_tlv_value(kind, value)?;
        tlvs.insert(kind, value.to_vec());
        cursor = value_end;
    }

    let channel_val = tlvs
        .get(&tlv_type::CHANNEL)
        .ok_or("Thread active dataset missing Channel TLV")?;
    let channel = parse_24ghz_channel(channel_val)?;
    if let Some(mask) = tlvs.get(&tlv_type::CHANNEL_MASK) {
        validate_channel_mask_entries(mask, channel)?;
    }

    let pan_val = tlvs
        .get(&tlv_type::PAN_ID)
        .ok_or("Thread active dataset missing PAN ID TLV")?;
    let pan_id = u16::from_be_bytes([pan_val[0], pan_val[1]]);

    let ext_pan_val = tlvs
        .get(&tlv_type::EXT_PAN_ID)
        .ok_or("Thread active dataset missing Extended PAN ID TLV")?;
    let extended_pan_id = encode_lower_hex(ext_pan_val);

    let name_val = tlvs
        .get(&tlv_type::NETWORK_NAME)
        .ok_or("Thread active dataset missing Network Name TLV")?;
    let network_name = std::str::from_utf8(name_val)
        .map_err(|_| "Thread Network Name TLV must be valid UTF-8")?
        .to_string();

    if !tlvs.contains_key(&tlv_type::NETWORK_KEY) {
        return Err("Thread active dataset missing Network Key TLV");
    }

    let prefix_val = tlvs
        .get(&tlv_type::MESH_LOCAL_PREFIX)
        .ok_or("Thread active dataset missing Mesh Local Prefix TLV")?;
    let mesh_local_prefix = format_mesh_local_prefix(prefix_val);

    let ts_val = tlvs
        .get(&tlv_type::ACTIVE_TIMESTAMP)
        .ok_or("Thread active dataset missing Active Timestamp TLV")?;
    let active_timestamp = ThreadActiveTimestamp::from_bytes(ts_val)?;

    let complete_for_border_router = tlvs.contains_key(&tlv_type::PSKC)
        && tlvs.contains_key(&tlv_type::SECURITY_POLICY)
        && tlvs.contains_key(&tlv_type::CHANNEL_MASK);

    let canonical_bytes = serialize_canonical(&tlvs)?;
    let digest = Sha256::digest(&canonical_bytes);
    let dataset_digest = encode_lower_hex(&digest);

    let summary = ThreadDatasetSummary {
        network_name,
        extended_pan_id,
        pan_id,
        channel,
        mesh_local_prefix,
        active_timestamp,
        dataset_digest,
        complete_for_border_router,
    };
    summary.validate()?;

    Ok(ParsedActiveDataset {
        summary,
        canonical_bytes,
    })
}

/// Validate a hexadecimal Active Operational Dataset suitable for pushing to a MeowLink
/// OpenThread Border Router (requires all 10 OpenThread FTD Active Dataset TLVs).
pub fn parse_border_router_active_dataset_hex(
    hex: &str,
) -> Result<ParsedActiveDataset, &'static str> {
    let parsed = parse_active_dataset_hex(hex)?;
    if !parsed.summary.complete_for_border_router {
        return Err(
            "Thread active dataset must include PSKc, Security Policy, and Channel Mask for Border Router operation",
        );
    }
    Ok(parsed)
}

fn serialize_canonical(tlvs: &BTreeMap<u8, Vec<u8>>) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    for (&kind, value) in tlvs {
        if value.len() >= 0xFF {
            return Err("Thread dataset TLV exceeds single-byte length");
        }
        out.push(kind);
        out.push(value.len() as u8);
        out.extend_from_slice(value);
    }
    if out.len() > MAX_DATASET_BYTES {
        return Err("Thread operational dataset exceeds 254 bytes");
    }
    Ok(out)
}

fn validate_tlv_value(kind: u8, value: &[u8]) -> Result<(), &'static str> {
    match kind {
        tlv_type::CHANNEL | tlv_type::WAKEUP_CHANNEL => {
            parse_24ghz_channel(value)?;
        }
        tlv_type::PAN_ID => {
            if value.len() != 2 {
                return Err("Thread PAN ID TLV must be 2 bytes");
            }
            let pan_id = u16::from_be_bytes([value[0], value[1]]);
            if pan_id == BROADCAST_PAN_ID {
                return Err("Thread PAN ID must not be 0xffff");
            }
        }
        tlv_type::EXT_PAN_ID if value.len() != EXT_PAN_ID_LEN => {
            return Err("Thread Extended PAN ID TLV must be 8 bytes");
        }
        tlv_type::NETWORK_NAME => {
            let name = std::str::from_utf8(value)
                .map_err(|_| "Thread Network Name TLV must be valid UTF-8")?;
            validate_network_name(name)?;
        }
        tlv_type::PSKC if value.len() != MAX_PSKC_LEN => {
            return Err("Thread PSKc TLV must be exactly 16 bytes");
        }
        tlv_type::NETWORK_KEY if value.len() != NETWORK_KEY_LEN => {
            return Err("Thread Network Key TLV must be 16 bytes");
        }
        tlv_type::MESH_LOCAL_PREFIX if value.len() != MESH_LOCAL_PREFIX_LEN => {
            return Err("Thread Mesh Local Prefix TLV must be 8 bytes");
        }
        tlv_type::SECURITY_POLICY if !(3..=4).contains(&value.len()) => {
            return Err("Thread Security Policy TLV must be 3 or 4 bytes");
        }
        tlv_type::ACTIVE_TIMESTAMP => {
            ThreadActiveTimestamp::from_bytes(value)?;
        }
        _ => {
            // Preserve unknown future Thread TLVs without rejecting forward-compatible datasets.
        }
    }
    Ok(())
}

fn parse_24ghz_channel(value: &[u8]) -> Result<u8, &'static str> {
    if value.len() != 3 {
        return Err("Thread Channel TLV must be 3 bytes");
    }
    let page = value[0];
    let channel = u16::from_be_bytes([value[1], value[2]]);
    if page != CHANNEL_PAGE_24GHZ {
        return Err("Only 2.4 GHz channel page 0 is supported");
    }
    if !(u16::from(MIN_24GHZ_CHANNEL)..=u16::from(MAX_24GHZ_CHANNEL)).contains(&channel) {
        return Err("Thread 2.4 GHz channel must be in 11..=26");
    }
    Ok(channel as u8)
}

fn validate_channel_mask_entries(value: &[u8], channel: u8) -> Result<(), &'static str> {
    if value.is_empty() {
        return Err("Thread Channel Mask TLV must not be empty");
    }
    let mut cursor = 0usize;
    let mut page_zero = None;
    while cursor < value.len() {
        if cursor + 2 > value.len() {
            return Err("Truncated Thread Channel Mask entry");
        }
        let page = value[cursor];
        let mask_len = usize::from(value[cursor + 1]);
        if mask_len == 0 || cursor + 2 + mask_len > value.len() {
            return Err("Invalid Thread Channel Mask entry length");
        }
        if page == CHANNEL_PAGE_24GHZ {
            let mask = value[cursor + 2..cursor + 2 + mask_len]
                .try_into()
                .map_err(|_| "Thread 2.4 GHz Channel Mask entry must have length 4")?;
            if page_zero.replace(u32::from_be_bytes(mask)).is_some() {
                return Err("Duplicate Thread 2.4 GHz Channel Mask entry");
            }
        }
        cursor += 2 + mask_len;
    }
    if page_zero.unwrap_or_default() & (1 << (31 - channel)) == 0 {
        return Err("Thread channelMask must include the selected channel");
    }
    Ok(())
}

pub fn validate_network_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > MAX_NETWORK_NAME_BYTES {
        return Err("Thread networkName must be 1..=16 UTF-8 bytes");
    }
    if name.bytes().any(|b| b == 0) {
        return Err("Thread networkName must not contain NUL bytes");
    }
    Ok(())
}

pub fn validate_mesh_local_prefix_cidr(prefix: &str) -> Result<(), &'static str> {
    let Some(addr) = prefix.strip_suffix("/64") else {
        return Err("meshLocalPrefix must end with /64");
    };
    let parsed: std::net::Ipv6Addr = addr
        .parse()
        .map_err(|_| "meshLocalPrefix must contain a valid IPv6 address")?;
    let octets = parsed.octets();
    if octets[8..].iter().any(|&b| b != 0) {
        return Err("meshLocalPrefix host bits must be zero");
    }
    Ok(())
}

pub fn format_mesh_local_prefix(prefix8: &[u8]) -> String {
    let mut octets = [0u8; 16];
    octets[..8].copy_from_slice(&prefix8[..8]);
    let addr = std::net::Ipv6Addr::from(octets);
    format!("{addr}/64")
}

pub fn decode_dataset_hex(hex: &str) -> Result<Vec<u8>, &'static str> {
    let trimmed = hex.trim();
    if trimmed.len() != hex.len() {
        return Err("Thread dataset hex must not have leading or trailing whitespace");
    }
    if hex.is_empty() || hex.len() > MAX_DATASET_HEX_LEN || !hex.len().is_multiple_of(2) {
        return Err("Thread dataset hex must be even-length hexadecimal, 1..=254 bytes");
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = decode_hex_nibble(pair[0])?;
        let lo = decode_hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn decode_hex_nibble(b: u8) -> Result<u8, &'static str> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err("Invalid hexadecimal character in Thread operational dataset"),
    }
}

pub fn encode_lower_hex(bytes: &[u8]) -> String {
    const TABLE: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(TABLE[(b >> 4) as usize] as char);
        out.push(TABLE[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn is_lower_hex_len(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input() -> ActiveDatasetBuildInput {
        ActiveDatasetBuildInput {
            active_timestamp: ThreadActiveTimestamp {
                seconds: 1,
                ticks: 0,
                authoritative: false,
            },
            channel: 15,
            pan_id: 0x1234,
            extended_pan_id: [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88],
            network_name: "MeowThread-1234".into(),
            network_key: [
                0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
                0xee, 0xff,
            ],
            pskc: [
                0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77,
                0x88, 0x99,
            ],
            mesh_local_prefix: [0xfd, 0xde, 0xad, 0x00, 0xbe, 0xef, 0x00, 0x00],
            security_policy_rotation_hours: ActiveDatasetBuildInput::DEFAULT_ROTATION_HOURS,
            security_policy_flags: ActiveDatasetBuildInput::DEFAULT_SECURITY_FLAGS,
            channel_mask_24ghz: DEFAULT_24GHZ_CHANNEL_MASK,
        }
    }

    #[test]
    fn builds_and_roundtrips_canonical_active_dataset() {
        let built = sample_input().build().unwrap();
        assert!(built.summary.complete_for_border_router);
        assert_eq!(built.summary.network_name, "MeowThread-1234");
        assert_eq!(built.summary.extended_pan_id, "1122334455667788");
        assert_eq!(built.summary.pan_id, 0x1234);
        assert_eq!(built.summary.channel, 15);
        assert_eq!(built.summary.mesh_local_prefix, "fdde:ad00:beef::/64");
        assert_eq!(built.summary.active_timestamp.seconds, 1);

        let parsed = parse_border_router_active_dataset_hex(&built.canonical_hex()).unwrap();
        assert_eq!(parsed, built);
    }

    #[test]
    fn default_channel_mask_accepts_every_24ghz_channel_11_through_26() {
        for ch in MIN_24GHZ_CHANNEL..=MAX_24GHZ_CHANNEL {
            let mut input = sample_input();
            input.channel = ch;
            let built = input.build().unwrap_or_else(|err| {
                panic!("channel {ch} must be allowed by DEFAULT_24GHZ_CHANNEL_MASK: {err}")
            });
            assert_eq!(built.summary.channel, ch);
        }
        assert_eq!(DEFAULT_24GHZ_CHANNEL_MASK.count_ones(), 16);
    }

    #[test]
    fn imports_require_exact_pskc_and_an_unambiguous_enabled_channel() {
        let hex = sample_input().build().unwrap().canonical_hex();
        let pskc = "0410aabbccddeeff00112233445566778899";
        for len in [0, 1, 15, 17] {
            let bad = hex.replace(pskc, &format!("04{len:02x}{}", "aa".repeat(len)));
            assert!(parse_active_dataset_hex(&bad).is_err());
        }
        let mask = "35060004001fffe0";
        for bad in [
            "35060004001effe0",
            "3503010101",
            "350c0004001fffe00004001effe0",
        ] {
            assert!(parse_active_dataset_hex(&hex.replace(mask, bad)).is_err());
        }
        assert!(parse_active_dataset_hex(&hex.replace(mask, "3509010101000400010000")).is_ok());
        assert!(
            !parse_active_dataset_hex(&hex.replace(mask, ""))
                .unwrap()
                .summary
                .complete_for_border_router
        );
    }

    #[test]
    fn canonical_digest_is_invariant_to_tlv_order() {
        let built = sample_input().build().unwrap();
        // Rebuild the exact same TLVs in reverse TLV-type order.
        let bytes = built.canonical_bytes();
        let mut entries = Vec::new();
        let mut cursor = 0;
        while cursor < bytes.len() {
            let len = usize::from(bytes[cursor + 1]);
            entries.push(bytes[cursor..cursor + 2 + len].to_vec());
            cursor += 2 + len;
        }
        entries.reverse();
        let reversed: Vec<u8> = entries.into_iter().flatten().collect();
        assert_ne!(reversed.as_slice(), bytes);

        let parsed_reversed = parse_active_dataset_bytes(&reversed).unwrap();
        assert_eq!(
            parsed_reversed.summary.dataset_digest,
            built.summary.dataset_digest
        );
        assert_eq!(parsed_reversed.canonical_bytes(), bytes);
    }

    #[test]
    fn debug_formatting_redacts_secrets() {
        let input = sample_input();
        let built = input.build().unwrap();
        let input_dbg = format!("{input:?}");
        let built_dbg = format!("{built:?}");
        assert!(!input_dbg.contains("00112233445566778899aabbccddeeff"));
        assert!(!built_dbg.contains("00112233445566778899aabbccddeeff"));
        assert!(!input_dbg.contains("aabbccddeeff00112233445566778899"));
    }

    #[test]
    fn rejects_pending_duplicate_invalid_and_incomplete_datasets() {
        let built = sample_input().build().unwrap();
        // Append Pending Timestamp TLV (51) -> rejected
        let mut with_pending = built.canonical_bytes().to_vec();
        with_pending.extend_from_slice(&[tlv_type::PENDING_TIMESTAMP, 8, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert!(parse_active_dataset_bytes(&with_pending).is_err());

        // Duplicate PAN ID TLV -> rejected
        let mut with_dup = built.canonical_bytes().to_vec();
        with_dup.extend_from_slice(&[tlv_type::PAN_ID, 2, 0x12, 0x34]);
        assert!(parse_active_dataset_bytes(&with_dup).is_err());

        // Strip PSKc -> still parseable as imported minimal dataset, but rejected for Border Router
        let bytes = built.canonical_bytes();
        let mut stripped = Vec::new();
        let mut cursor = 0;
        while cursor < bytes.len() {
            let kind = bytes[cursor];
            let len = usize::from(bytes[cursor + 1]);
            if kind != tlv_type::PSKC {
                stripped.extend_from_slice(&bytes[cursor..cursor + 2 + len]);
            }
            cursor += 2 + len;
        }
        let minimal = parse_active_dataset_bytes(&stripped).unwrap();
        assert!(!minimal.summary.complete_for_border_router);
        assert!(parse_border_router_active_dataset_hex(&minimal.canonical_hex()).is_err());
    }

    #[test]
    fn preserves_unknown_future_tlvs_in_canonical_order() {
        let built = sample_input().build().unwrap();
        let mut with_future = built.canonical_bytes().to_vec();
        // Add Thread 1.4 Wake-up Channel TLV (74): page 0, channel 20
        with_future.extend_from_slice(&[tlv_type::WAKEUP_CHANNEL, 3, 0, 0, 20]);
        let parsed = parse_active_dataset_bytes(&with_future).unwrap();
        assert_eq!(parsed.canonical_bytes(), with_future.as_slice());
        assert_ne!(parsed.summary.dataset_digest, built.summary.dataset_digest);
    }
}
