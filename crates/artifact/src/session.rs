//! Hub-authoritative Artifact playback/read session control contracts:
//! - `/app/artifact/session/renew`
//! - `/app/artifact/session/close`
//! - `/app/artifact/session/signal` (bounded Trickle ICE signaling mailbox)

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::MAX_SAFE_INTEGER;

/// Maximum ICE candidates carried in one signaling request or response batch.
pub const MAX_SESSION_SIGNAL_CANDIDATES: usize = 32;
/// Maximum UTF-8 byte length of one serialized SDP ICE candidate string.
pub const MAX_SESSION_SIGNAL_CANDIDATE_BYTES: usize = 1_024;
const MAX_SESSION_ID_LEN: usize = 128;
const MAX_HUB_TOKEN_LEN: usize = 128;
const MAX_LEASE_LEN: usize = 2_048;
const MIN_ICE_UFRAG_LEN: usize = 4;
const MAX_ICE_UFRAG_LEN: usize = 256;
const MIN_ICE_PWD_LEN: usize = 22;
const MAX_ICE_PWD_LEN: usize = 256;

object_message! {
@manual_debug
pub struct RenewArtifactSessionRequest {
    pub session_id: String,
    pub hub_id: String,
    pub hub_generation: String,
    pub lease: String,
    /// Fresh 16-byte random identifier, hex encoded once per logical renewal.
    pub renewal_id: String,
}
}

impl fmt::Debug for RenewArtifactSessionRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenewArtifactSessionRequest")
            .field("session_id", &self.session_id)
            .field("hub_id", &self.hub_id)
            .field("hub_generation", &self.hub_generation)
            .field("lease", &"<redacted>")
            .field("renewal_id", &"<redacted>")
            .finish()
    }
}

impl RenewArtifactSessionRequest {
    pub fn validate(&self) -> Result<(), SessionContractValidationError> {
        validate_session_id(&self.session_id)?;
        validate_hub_id(&self.hub_id)?;
        validate_hub_generation(&self.hub_generation)?;
        validate_lease_token(&self.lease)?;
        if self.renewal_id.len() != 32
            || !self
                .renewal_id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid("renewalId must be 32 lowercase hex digits"));
        }
        Ok(())
    }
}

object_message! {
@manual_debug
pub struct RenewArtifactSessionResponse {
    pub session_id: String,
    pub lease: String,
    pub expires_at_unix_ms: u64,
    pub renew_after_unix_ms: u64,
    pub hub_id: String,
    pub hub_generation: String,
}
}

impl fmt::Debug for RenewArtifactSessionResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenewArtifactSessionResponse")
            .field("session_id", &self.session_id)
            .field("lease", &"<redacted>")
            .field("expires_at_unix_ms", &self.expires_at_unix_ms)
            .field("renew_after_unix_ms", &self.renew_after_unix_ms)
            .field("hub_id", &self.hub_id)
            .field("hub_generation", &self.hub_generation)
            .finish()
    }
}

impl RenewArtifactSessionResponse {
    pub fn validate(&self) -> Result<(), SessionContractValidationError> {
        validate_session_id(&self.session_id)?;
        validate_lease_token(&self.lease)?;
        validate_lease_window(self.renew_after_unix_ms, self.expires_at_unix_ms)?;
        validate_hub_id(&self.hub_id)?;
        validate_hub_generation(&self.hub_generation)
    }
}

object_message! {
pub struct CloseArtifactSessionRequest {
    pub session_id: String,
    pub hub_id: String,
    pub hub_generation: String,
}
}

impl CloseArtifactSessionRequest {
    pub fn validate(&self) -> Result<(), SessionContractValidationError> {
        validate_session_id(&self.session_id)?;
        validate_hub_id(&self.hub_id)?;
        validate_hub_generation(&self.hub_generation)
    }
}

object_message! {
pub struct CloseArtifactSessionResponse {}
}

#[allow(clippy::derivable_impls)]
impl Default for CloseArtifactSessionResponse {
    fn default() -> Self {
        Self {}
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum ArtifactSessionSignalAction {
    /// Start a new ICE generation with the client's ICE credentials and optional initial candidates.
    Offer {
        ufrag: String,
        pwd: String,
        #[serde(default)]
        candidates: Vec<String>,
        #[serde(default, rename = "endOfCandidates")]
        end_of_candidates: bool,
    },
    /// Trickle additional direct UDP ICE candidates or end-of-candidates for an active generation.
    Candidate {
        #[serde(default)]
        candidates: Vec<String>,
        #[serde(default, rename = "endOfCandidates")]
        end_of_candidates: bool,
    },
    /// Poll the Hub's bounded signaling mailbox for remote ICE credentials and candidates after
    /// `ackSequence`.
    Poll {
        #[serde(rename = "ackSequence")]
        ack_sequence: u64,
    },
}

impl fmt::Debug for ArtifactSessionSignalAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offer {
                candidates,
                end_of_candidates,
                ..
            } => f
                .debug_struct("Offer")
                .field("ufrag", &"<redacted>")
                .field("pwd", &"<redacted>")
                .field("candidate_count", &candidates.len())
                .field("end_of_candidates", end_of_candidates)
                .finish(),
            Self::Candidate {
                candidates,
                end_of_candidates,
            } => f
                .debug_struct("Candidate")
                .field("candidate_count", &candidates.len())
                .field("end_of_candidates", end_of_candidates)
                .finish(),
            Self::Poll { ack_sequence } => f
                .debug_struct("Poll")
                .field("ack_sequence", ack_sequence)
                .finish(),
        }
    }
}

object_message! {
@manual_debug
pub struct SignalArtifactSessionRequest {
    pub session_id: String,
    pub hub_id: String,
    pub hub_generation: String,
    pub ice_generation: u32,
    pub sequence: u64,
    pub action: ArtifactSessionSignalAction,
}
}

impl fmt::Debug for SignalArtifactSessionRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignalArtifactSessionRequest")
            .field("session_id", &self.session_id)
            .field("hub_id", &self.hub_id)
            .field("hub_generation", &self.hub_generation)
            .field("ice_generation", &self.ice_generation)
            .field("sequence", &self.sequence)
            .field("action", &self.action)
            .finish()
    }
}

impl SignalArtifactSessionRequest {
    pub fn validate(&self) -> Result<(), SessionContractValidationError> {
        validate_session_id(&self.session_id)?;
        validate_hub_id(&self.hub_id)?;
        validate_hub_generation(&self.hub_generation)?;
        if self.ice_generation == 0 {
            return Err(invalid("iceGeneration must be at least 1"));
        }
        if self.sequence == 0 || self.sequence > MAX_SAFE_INTEGER {
            return Err(invalid("sequence must be a positive safe integer"));
        }
        match &self.action {
            ArtifactSessionSignalAction::Offer {
                ufrag,
                pwd,
                candidates,
                ..
            } => {
                validate_ice_ufrag(ufrag)?;
                validate_ice_pwd(pwd)?;
                validate_candidate_batch(candidates)?;
            }
            ArtifactSessionSignalAction::Candidate {
                candidates,
                end_of_candidates,
            } => {
                if candidates.is_empty() && !*end_of_candidates {
                    return Err(invalid(
                        "CANDIDATE action requires at least one candidate or endOfCandidates",
                    ));
                }
                validate_candidate_batch(candidates)?;
            }
            ArtifactSessionSignalAction::Poll { ack_sequence } => {
                if *ack_sequence > MAX_SAFE_INTEGER {
                    return Err(invalid("ackSequence exceeds safe integer range"));
                }
            }
        }
        Ok(())
    }
}

object_message! {
@manual_debug
pub struct SignalArtifactSessionResponse {
    pub session_id: String,
    pub hub_id: String,
    pub hub_generation: String,
    pub ice_generation: u32,
    pub last_sequence: u64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub remote_ufrag: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub remote_pwd: Option<String>,
    #[serde(default)]
    pub candidates: Vec<String>,
    #[serde(default)]
    pub end_of_candidates: bool,
}
}

impl fmt::Debug for SignalArtifactSessionResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignalArtifactSessionResponse")
            .field("session_id", &self.session_id)
            .field("hub_id", &self.hub_id)
            .field("hub_generation", &self.hub_generation)
            .field("ice_generation", &self.ice_generation)
            .field("last_sequence", &self.last_sequence)
            .field("has_remote_credentials", &self.remote_ufrag.is_some())
            .field("candidate_count", &self.candidates.len())
            .field("end_of_candidates", &self.end_of_candidates)
            .finish()
    }
}

impl SignalArtifactSessionResponse {
    pub fn validate(&self) -> Result<(), SessionContractValidationError> {
        validate_session_id(&self.session_id)?;
        validate_hub_id(&self.hub_id)?;
        validate_hub_generation(&self.hub_generation)?;
        if self.ice_generation == 0 {
            return Err(invalid("iceGeneration must be at least 1"));
        }
        if self.last_sequence > MAX_SAFE_INTEGER {
            return Err(invalid("lastSequence exceeds safe integer range"));
        }
        match (&self.remote_ufrag, &self.remote_pwd) {
            (Some(ufrag), Some(pwd)) => {
                validate_ice_ufrag(ufrag)?;
                validate_ice_pwd(pwd)?;
            }
            (None, None) => {}
            _ => {
                return Err(invalid(
                    "remoteUfrag and remotePwd must be provided together",
                ));
            }
        }
        validate_candidate_batch(&self.candidates)
    }
}

pub(crate) fn validate_session_id(value: &str) -> Result<(), SessionContractValidationError> {
    if value.is_empty()
        || value.len() > MAX_SESSION_ID_LEN
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(invalid("sessionId is invalid"));
    }
    Ok(())
}

pub(crate) fn validate_hub_id(value: &str) -> Result<(), SessionContractValidationError> {
    if value.is_empty()
        || value.chars().count() > MAX_HUB_TOKEN_LEN
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(invalid("hubId is invalid"));
    }
    Ok(())
}

pub(crate) fn validate_hub_generation(value: &str) -> Result<(), SessionContractValidationError> {
    if value.is_empty()
        || value.len() > MAX_HUB_TOKEN_LEN
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
    {
        return Err(invalid("hubGeneration is invalid"));
    }
    Ok(())
}

pub(crate) fn validate_lease_token(value: &str) -> Result<(), SessionContractValidationError> {
    if value.is_empty()
        || value.len() > MAX_LEASE_LEN
        || value
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7f || !b.is_ascii())
    {
        return Err(invalid("lease token is invalid"));
    }
    Ok(())
}

pub(crate) fn validate_lease_window(
    renew_after_unix_ms: u64,
    expires_at_unix_ms: u64,
) -> Result<(), SessionContractValidationError> {
    if renew_after_unix_ms == 0
        || expires_at_unix_ms == 0
        || renew_after_unix_ms > MAX_SAFE_INTEGER
        || expires_at_unix_ms > MAX_SAFE_INTEGER
        || renew_after_unix_ms >= expires_at_unix_ms
    {
        return Err(invalid(
            "lease renewAfterUnixMs must be less than expiresAtUnixMs",
        ));
    }
    Ok(())
}

fn validate_ice_ufrag(value: &str) -> Result<(), SessionContractValidationError> {
    if value.len() < MIN_ICE_UFRAG_LEN
        || value.len() > MAX_ICE_UFRAG_LEN
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
    {
        return Err(invalid("ICE ufrag is invalid"));
    }
    Ok(())
}

fn validate_ice_pwd(value: &str) -> Result<(), SessionContractValidationError> {
    if value.len() < MIN_ICE_PWD_LEN
        || value.len() > MAX_ICE_PWD_LEN
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
    {
        return Err(invalid("ICE pwd is invalid"));
    }
    Ok(())
}

fn validate_candidate_batch(candidates: &[String]) -> Result<(), SessionContractValidationError> {
    if candidates.len() > MAX_SESSION_SIGNAL_CANDIDATES {
        return Err(invalid("ICE candidate batch exceeds maximum size"));
    }
    for candidate in candidates {
        let trimmed = candidate.trim();
        if trimmed.is_empty()
            || trimmed != candidate
            || candidate.len() > MAX_SESSION_SIGNAL_CANDIDATE_BYTES
            || candidate.bytes().any(|b| !(0x20..=0x7e).contains(&b))
        {
            return Err(invalid("ICE candidate string is invalid"));
        }
        // Reject relay candidates, non-component-1 candidates, and non-UDP transports fail-closed
        // at the signaling boundary.
        let tokens: Vec<&str> = candidate.split(' ').collect();
        if tokens.len() < 8 || tokens.iter().any(|t| t.is_empty()) {
            return Err(invalid("ICE candidate string is malformed"));
        }
        let Some(foundation) = tokens[0].strip_prefix("candidate:") else {
            return Err(invalid("ICE candidate must start with candidate:"));
        };
        if foundation.is_empty()
            || foundation.len() > 32
            || !foundation
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
        {
            return Err(invalid("ICE candidate foundation is invalid"));
        }
        if tokens[1] != "1" {
            return Err(invalid("only component-1 ICE candidates are permitted"));
        }
        if !tokens[2].eq_ignore_ascii_case("udp") {
            return Err(invalid("only direct UDP ICE candidates are permitted"));
        }
        if !tokens[3].bytes().all(|b| b.is_ascii_digit())
            || tokens[3].starts_with('0')
            || tokens[3].parse::<u32>().map_or(true, |p| p == 0)
        {
            return Err(invalid("ICE candidate priority is invalid"));
        }
        if (tokens[4].contains(':') && tokens[4].contains('.'))
            || tokens[4].parse::<std::net::IpAddr>().is_err()
        {
            return Err(invalid("ICE candidate address must be an IP literal"));
        }
        if !tokens[5].bytes().all(|b| b.is_ascii_digit())
            || tokens[5].starts_with('0')
            || tokens[5].parse::<u16>().map_or(true, |port| port == 0)
        {
            return Err(invalid("ICE candidate port is invalid"));
        }
        if tokens[6] != "typ" {
            return Err(invalid("ICE candidate is missing typ attribute"));
        }
        if !matches!(tokens[7], "host" | "srflx" | "prflx") {
            return Err(invalid(
                "relay or unknown ICE candidate types are forbidden",
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionContractValidationError(&'static str);

impl fmt::Display for SessionContractValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for SessionContractValidationError {}

fn invalid(message: &'static str) -> SessionContractValidationError {
    SessionContractValidationError(message)
}
