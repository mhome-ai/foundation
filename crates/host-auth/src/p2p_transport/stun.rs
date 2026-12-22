//! Strict STUN URL validation, RFC 7983 demux classifiers, and RFC 5389 Binding client.
//!
//! Deliberately separate from `is::stun::StunMessage::parse`, which requires `MESSAGE-INTEGRITY`
//! for authenticated ICE connectivity checks whereas public STUN servers return unauthenticated
//! Binding Success responses for server-reflexive (`srflx`) candidate gathering.

use super::{P2pDiagnosticCode, P2pError};
use ring::rand::{SecureRandom, SystemRandom};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// RFC 5389 STUN magic cookie (`0x2112A442`).
pub const STUN_MAGIC_COOKIE: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
/// Default UDP STUN port (RFC 5389).
pub const DEFAULT_STUN_PORT: u16 = 3478;

const STUN_HEADER_LEN: usize = 20;
const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_SUCCESS: u16 = 0x0101;
const ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// Validated UDP STUN server endpoint (`stun:host[:port]` only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StunServerSpec {
    pub host: String,
    pub port: u16,
}

impl StunServerSpec {
    pub fn lookup_target(&self) -> (&str, u16) {
        (self.host.as_str(), self.port)
    }
}

/// Fill an array using the OS cryptographic RNG (`ring::rand::SystemRandom`).
pub(crate) fn csprng_bytes<const N: usize>() -> Result<[u8; N], P2pError> {
    let mut out = [0u8; N];
    SystemRandom::new().fill(&mut out).map_err(|_| {
        P2pError::new(
            P2pDiagnosticCode::SignalingUnavailable,
            "OS cryptographic RNG failed",
        )
    })?;
    Ok(out)
}

/// Strict RFC 7983 STUN datagram classifier:
/// - Minimum 20-byte header
/// - Most significant two bits of byte 0 MUST be `00` (`buf[0] & 0xC0 == 0x00`)
/// - Bytes 4..8 MUST equal the RFC 5389 magic cookie `0x2112A442`.
#[inline]
pub fn is_rfc7983_stun(buf: &[u8]) -> bool {
    buf.len() >= STUN_HEADER_LEN && (buf[0] & 0xC0) == 0x00 && buf[4..8] == STUN_MAGIC_COOKIE
}

/// Positive QUIC fixed-bit check (RFC 9000 §17.2 / §17.3 with `grease_quic_bit(false)`):
/// bit 6 (`0x40`) of byte 0 MUST be `1`, which guarantees `(buf[0] & 0xC0) != 0x00` and is
/// therefore mathematically disjoint from `is_rfc7983_stun(buf)` regardless of bytes 4..8.
#[inline]
pub fn has_quic_fixed_bit(buf: &[u8]) -> bool {
    !buf.is_empty() && (buf[0] & 0x40) == 0x40
}

/// Validate raw STUN-only ICE server URL strings before any DNS resolution or lossy parsing.
///
/// Rejects fail-closed:
/// - Empty strings, leading/trailing/embedded whitespace or control characters
/// - Any scheme other than `stun:` (e.g., `turn:`, `turns:`, `stuns:`, `https:`)
/// - Any userinfo (`@`), path (`/`), query (`?`), or fragment (`#`)
/// - Empty host, malformed IPv6 brackets, or port `0` / invalid port.
pub fn validate_stun_urls(raw_urls: &[String]) -> Result<Vec<StunServerSpec>, P2pError> {
    let mut parsed = Vec::with_capacity(raw_urls.len());
    for raw in raw_urls {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "ICE server URL must not be empty",
            ));
        }
        if trimmed != raw
            || trimmed
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "STUN URL must not contain whitespace or control characters",
            ));
        }
        let Some((scheme, rest)) = trimmed.split_once(':') else {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "ICE server URL missing scheme",
            ));
        };
        if !scheme.eq_ignore_ascii_case("stun") {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                format!(
                    "only stun: URLs are permitted for pure-P2P transport (rejected scheme {scheme})"
                ),
            ));
        }
        if rest.is_empty() || rest.starts_with("//") {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "STUN URL must use RFC 7064 stun:host[:port] syntax without '//'",
            ));
        }
        if rest.contains('@') {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "STUN URLs must not include userinfo or relay credentials",
            ));
        }
        if rest.contains('?') || rest.contains('#') || rest.contains('/') || rest.contains('\\') {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "STUN URLs must not include query parameters, fragments, or paths",
            ));
        }

        let (host, port) = if let Some(after_open) = rest.strip_prefix('[') {
            let Some((ipv6_host, after_close)) = after_open.split_once(']') else {
                return Err(P2pError::new(
                    P2pDiagnosticCode::SignalingUnavailable,
                    "malformed IPv6 literal in STUN URL",
                ));
            };
            if ipv6_host.parse::<Ipv6Addr>().is_err() {
                return Err(P2pError::new(
                    P2pDiagnosticCode::SignalingUnavailable,
                    "invalid IPv6 address in STUN URL",
                ));
            }
            let port = if after_close.is_empty() {
                DEFAULT_STUN_PORT
            } else if let Some(port_str) = after_close.strip_prefix(':') {
                parse_nonzero_port(port_str)?
            } else {
                return Err(P2pError::new(
                    P2pDiagnosticCode::SignalingUnavailable,
                    "unexpected trailing characters after IPv6 STUN host",
                ));
            };
            (ipv6_host.to_string(), port)
        } else {
            let (host_part, port) = match rest.rsplit_once(':') {
                Some((h, p)) => {
                    if h.contains(':') {
                        return Err(P2pError::new(
                            P2pDiagnosticCode::SignalingUnavailable,
                            "unbracketed IPv6 address in STUN URL",
                        ));
                    }
                    (h, parse_nonzero_port(p)?)
                }
                None => (rest, DEFAULT_STUN_PORT),
            };
            validate_hostname_or_ipv4(host_part)?;
            (host_part.to_string(), port)
        };

        parsed.push(StunServerSpec { host, port });
    }
    Ok(parsed)
}

fn parse_nonzero_port(port_str: &str) -> Result<u16, P2pError> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(P2pError::new(
            P2pDiagnosticCode::SignalingUnavailable,
            "invalid port in STUN URL",
        ));
    }
    let port = port_str.parse::<u16>().map_err(|_| {
        P2pError::new(
            P2pDiagnosticCode::SignalingUnavailable,
            "STUN URL port out of range",
        )
    })?;
    if port == 0 {
        return Err(P2pError::new(
            P2pDiagnosticCode::SignalingUnavailable,
            "STUN URL port must be non-zero",
        ));
    }
    Ok(port)
}

fn validate_hostname_or_ipv4(host: &str) -> Result<(), P2pError> {
    if host.is_empty() || host.len() > 253 {
        return Err(P2pError::new(
            P2pDiagnosticCode::SignalingUnavailable,
            "STUN URL must contain a non-empty host",
        ));
    }
    if host.parse::<Ipv4Addr>().is_ok() {
        return Ok(());
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return Err(P2pError::new(
            P2pDiagnosticCode::SignalingUnavailable,
            "invalid hostname in STUN URL",
        ));
    }
    for label in host.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(P2pError::new(
                P2pDiagnosticCode::SignalingUnavailable,
                "invalid hostname label in STUN URL",
            ));
        }
    }
    Ok(())
}

/// Build a 20-byte RFC 5389 STUN Binding Request with a caller-supplied CSPRNG transaction ID.
pub fn build_binding_request(txn_id: [u8; 12]) -> [u8; STUN_HEADER_LEN] {
    let mut pkt = [0u8; STUN_HEADER_LEN];
    pkt[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    pkt[2..4].copy_from_slice(&0u16.to_be_bytes());
    pkt[4..8].copy_from_slice(&STUN_MAGIC_COOKIE);
    pkt[8..20].copy_from_slice(&txn_id);
    pkt
}

/// Parse an RFC 5389 STUN Binding Success Response (`0x0101`) and return the mapped socket address.
///
/// Validates:
/// - RFC 7983 top-2-bit zero prefix & magic cookie
/// - Exact message length alignment (`msg_len % 4 == 0` and `20 + msg_len == buf.len()`)
/// - Exact 96-bit transaction ID match
/// - TLV attribute bounds & 4-byte padding alignment
/// - `XOR-MAPPED-ADDRESS` (preferred) with `MAPPED-ADDRESS` fallback for IPv4 & IPv6.
pub fn parse_binding_success_response(
    buf: &[u8],
    expected_txn_id: &[u8; 12],
) -> Option<SocketAddr> {
    if !is_rfc7983_stun(buf) {
        return None;
    }
    let msg_type = u16::from_be_bytes([buf[0], buf[1]]);
    if msg_type != STUN_BINDING_SUCCESS {
        return None;
    }
    let msg_len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
    if !msg_len.is_multiple_of(4) || STUN_HEADER_LEN.checked_add(msg_len)? != buf.len() {
        return None;
    }
    if &buf[8..20] != expected_txn_id {
        return None;
    }

    let mut offset = STUN_HEADER_LEN;
    let mut xor_mapped = None;
    let mut mapped_fallback = None;
    // Walk the complete TLV attribute stream to exact end-of-message so malformed trailing
    // attributes are never silently accepted after an earlier `XOR-MAPPED-ADDRESS`.
    while offset < buf.len() {
        if offset + 4 > buf.len() {
            return None;
        }
        let attr_type = u16::from_be_bytes([buf[offset], buf[offset + 1]]);
        let attr_len = u16::from_be_bytes([buf[offset + 2], buf[offset + 3]]) as usize;
        offset += 4;
        if offset.checked_add(attr_len)? > buf.len() {
            return None;
        }
        let value = &buf[offset..offset + attr_len];
        let padded_len = (attr_len + 3) & !3;
        if offset.checked_add(padded_len)? > buf.len() {
            return None;
        }
        offset += padded_len;

        match attr_type {
            ATTR_XOR_MAPPED_ADDRESS => {
                let addr = decode_address_attr(value, true, expected_txn_id)?;
                if xor_mapped.is_none() {
                    xor_mapped = Some(addr);
                }
            }
            ATTR_MAPPED_ADDRESS => {
                let addr = decode_address_attr(value, false, expected_txn_id)?;
                if mapped_fallback.is_none() {
                    mapped_fallback = Some(addr);
                }
            }
            _ => {}
        }
    }
    xor_mapped.or(mapped_fallback)
}

fn decode_address_attr(value: &[u8], xored: bool, txn_id: &[u8; 12]) -> Option<SocketAddr> {
    if value.len() < 4 || value[0] != 0x00 {
        return None;
    }
    let family = value[1];
    let raw_port = u16::from_be_bytes([value[2], value[3]]);
    let port = if xored {
        raw_port ^ u16::from_be_bytes([STUN_MAGIC_COOKIE[0], STUN_MAGIC_COOKIE[1]])
    } else {
        raw_port
    };
    if port == 0 {
        return None;
    }
    match family {
        0x01 => {
            if value.len() != 8 {
                return None;
            }
            let mut octets = [value[4], value[5], value[6], value[7]];
            if xored {
                for i in 0..4 {
                    octets[i] ^= STUN_MAGIC_COOKIE[i];
                }
            }
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(octets)), port))
        }
        0x02 => {
            if value.len() != 20 {
                return None;
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&value[4..20]);
            if xored {
                let mut mask = [0u8; 16];
                mask[0..4].copy_from_slice(&STUN_MAGIC_COOKIE);
                mask[4..16].copy_from_slice(txn_id);
                for i in 0..16 {
                    octets[i] ^= mask[i];
                }
            }
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port))
        }
        _ => None,
    }
}
