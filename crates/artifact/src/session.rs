//! Hub-authoritative Artifact playback/read session control contracts:
//! - `/app/artifact/session/renew`
//! - `/app/artifact/session/close`

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::MAX_SAFE_INTEGER;

const MAX_SESSION_ID_LEN: usize = 128;
const MAX_HUB_TOKEN_LEN: usize = 128;
const MAX_LEASE_LEN: usize = 2_048;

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
