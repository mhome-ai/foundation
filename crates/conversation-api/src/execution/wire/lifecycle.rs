//! Deployment lifecycle controls, independent of conversation dispatches.
//!
//! Hosts carry these messages on their existing authenticated connection. This
//! module validates shape and correlation; it does not grant authority or prove
//! that a process, Space, or provider write has actually settled.

use super::ProtocolError;
use serde::{Deserialize, Serialize};

/// Lifecycle control protocol major version, independent of business envelopes.
pub const LIFECYCLE_VERSION: u16 = 1;
/// Largest integer represented exactly by all JSON consumers, including JavaScript.
pub const MAX_MAINTENANCE_GENERATION: u64 = 9_007_199_254_740_991;

/// One durable Space maintenance operation, not a conversation invocation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpaceMaintenance {
    pub tenant_id: String,
    pub space_id: String,
    pub operation_id: String,
    pub generation: u64,
}

/// A request or its terminal response on one authenticated connection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleMessage {
    pub version: u16,
    pub agent_session_id: String,
    pub request_id: String,
    pub payload: LifecyclePayload,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum LifecyclePayload {
    /// Close process admission and settle all owned work and physical writes.
    #[serde(deserialize_with = "crate::execution::deserialize_empty_variant")]
    DrainProcess,
    /// Close only the specified Space and settle its owned work and writes.
    FreezeSpace { maintenance: SpaceMaintenance },
    /// Reopen only this exact, settled pause after durable release authorization.
    ReleaseSpace { maintenance: SpaceMaintenance },
    /// Successful drain/freeze completion. Never merely a cancellation receipt.
    #[serde(deserialize_with = "crate::execution::deserialize_empty_variant")]
    Quiesced,
    /// Successful release completion. Does not undo process drain.
    #[serde(deserialize_with = "crate::execution::deserialize_empty_variant")]
    Released,
    /// Unsuccessful control request. Does not authorize reopening or retirement.
    Failed {
        code: LifecycleFailure,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleFailure {
    Rejected,
    UncertainWrites,
    InternalError,
}

impl LifecycleMessage {
    /// Decode a closed control document and validate its identifiers.
    ///
    /// # Errors
    /// Rejects invalid JSON, unknown fields, versions, or maintenance identities.
    pub fn decode_json(input: &str) -> Result<Self, ProtocolError> {
        let message: Self =
            serde_json::from_str(input).map_err(|error| ProtocolError::InvalidJson {
                message: error.to_string(),
            })?;
        message.validate()?;
        Ok(message)
    }

    /// Validate shape without inferring authenticated authority or completion.
    ///
    /// # Errors
    /// Rejects unsupported versions, blank identifiers and invalid generations.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        if self.version != LIFECYCLE_VERSION {
            return Err(ProtocolError::UnsupportedVersion {
                actual: self.version,
            });
        }
        required("agent_session_id", &self.agent_session_id)?;
        required("request_id", &self.request_id)?;
        match &self.payload {
            LifecyclePayload::FreezeSpace { maintenance }
            | LifecyclePayload::ReleaseSpace { maintenance } => {
                required("tenant_id", &maintenance.tenant_id)?;
                required("space_id", &maintenance.space_id)?;
                required("operation_id", &maintenance.operation_id)?;
                if !(1..=MAX_MAINTENANCE_GENERATION).contains(&maintenance.generation) {
                    return Err(ProtocolError::InvalidBinding(
                        "maintenance generation must be a positive JSON-safe integer".into(),
                    ));
                }
            }
            LifecyclePayload::Failed { message, .. } => required("message", message)?,
            _ => {}
        }
        Ok(())
    }

    /// Bind a received message to the host's current authenticated connection.
    ///
    /// # Errors
    /// Rejects a stale connection identity or invalid message. The caller must
    /// obtain `active_session_id` from transport state, never from this message.
    pub fn validate_for_session(&self, active_session_id: &str) -> Result<(), ProtocolError> {
        self.validate()?;
        if self.agent_session_id != active_session_id {
            return Err(ProtocolError::InvalidBinding(
                "lifecycle message does not belong to the active session".into(),
            ));
        }
        Ok(())
    }

    /// Validate a terminal reply against the original pending request.
    ///
    /// # Errors
    /// Rejects stale sessions, mismatched requests and inappropriate reply kinds.
    /// Hosts must retain the immutable request and never reuse its ID for another
    /// command. Correlation alone is not evidence of actual provider completion.
    pub fn validate_response_to(
        &self,
        request: &Self,
        active_session_id: &str,
    ) -> Result<(), ProtocolError> {
        request.validate_for_session(active_session_id)?;
        self.validate_for_session(active_session_id)?;
        if self.request_id != request.request_id {
            return Err(ProtocolError::InvalidBinding(
                "lifecycle response does not match the pending request".into(),
            ));
        }
        let valid = matches!(
            (&request.payload, &self.payload),
            (
                LifecyclePayload::DrainProcess | LifecyclePayload::FreezeSpace { .. },
                LifecyclePayload::Quiesced | LifecyclePayload::Failed { .. }
            ) | (
                LifecyclePayload::ReleaseSpace { .. },
                LifecyclePayload::Released | LifecyclePayload::Failed { .. }
            )
        );
        if !valid {
            return Err(ProtocolError::InvalidBinding(
                "lifecycle response kind does not match the pending command".into(),
            ));
        }
        Ok(())
    }
}

fn required(name: &'static str, value: &str) -> Result<(), ProtocolError> {
    // Keep nonblank semantics identical to the explicit schema whitespace ranges.
    if value
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .is_empty()
    {
        return Err(ProtocolError::MissingIdentifier(name));
    }
    Ok(())
}
