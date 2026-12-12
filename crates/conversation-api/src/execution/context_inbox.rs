//! Agent-only context delivery contracts. No queue, storage, subscription, or message bus.

use serde::{Deserialize, Serialize};

use super::{ContextGeneration, InvocationContext, OperationalContext, SpaceContext, UserId};

/// Largest exact integer shared by Rust, Java and JavaScript protocol consumers.
pub const MAX_CONTEXT_SEQUENCE: u64 = 9_007_199_254_740_991;

/// Visibility of the rendered facts, not a tool authorization grant.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContextAudience {
    User {
        user_id: UserId,
    },
    #[serde(deserialize_with = "super::deserialize_empty_variant")]
    Space,
}

/// Full partition key for a context snapshot/cache. A revision alone is never a cache key.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextAuthority {
    pub space: SpaceContext,
    pub audience: ContextAudience,
}

/// Identity of prepared facts for one authority. Never compare different epochs.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextCursor {
    pub epoch: String,
    pub sequence: u64,
}

/// Complete immutable facts selected by the Agent host at a genuine user-input boundary.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextSnapshot {
    pub authority: ContextAuthority,
    pub cursor: ContextCursor,
    pub generation: ContextGeneration,
    pub context: OperationalContext,
}

/// Immutable context captured at an Agent input boundary. Sequence orders this Thread's
/// genuine inputs, not notifications or source events.
/// Storage may share the snapshot by reference; the execution contract carries its value.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextBoundary {
    pub sequence: u64,
    pub snapshot: ContextSnapshot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContextContractError(pub &'static str);

impl std::fmt::Display for ContextContractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for ContextContractError {}

fn identifier(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl ContextAuthority {
    pub fn validate(&self) -> Result<(), ContextContractError> {
        if !identifier(self.space.space_id.as_str())
            || self
                .space
                .tenant_id
                .as_ref()
                .is_some_and(|id| !identifier(id.as_str()))
            || matches!(&self.audience, ContextAudience::User { user_id } if !identifier(user_id.as_str()))
        {
            return Err(ContextContractError("invalid context authority"));
        }
        Ok(())
    }

    /// Shape and binding check after authentication. Does not query current membership or ACLs.
    /// Private user facts cannot enter a group transcript, even when that user is its actor.
    pub fn validate_for(&self, invocation: &InvocationContext) -> Result<(), ContextContractError> {
        self.validate()?;
        if self.space != invocation.space
            || !invocation
                .actor
                .valid_for(&invocation.space, &invocation.surface_id)
        {
            return Err(ContextContractError(
                "context authority does not match invocation",
            ));
        }
        if let ContextAudience::User { user_id } = &self.audience
            && (!invocation.surface_id.is_personal()
                || invocation.actor.user_id() != Some(user_id.as_str()))
        {
            return Err(ContextContractError(
                "private context does not match audience",
            ));
        }
        Ok(())
    }

    /// Bind a snapshot to its storage key and independently authenticated owner.
    /// Messaging personal surfaces do not encode a user ID, so private snapshots require
    /// `owner_user_id` from the stored Thread binding. Never derive it from the snapshot,
    /// outgoing event or recovery context being validated. Client/Node surfaces can prove
    /// their owner through the key; a supplied owner must still agree with that key.
    /// This binding check does not replace current membership or ACL checks.
    pub fn validate_for_thread(
        &self,
        key: &super::ThreadKey,
        owner_user_id: Option<&UserId>,
    ) -> Result<(), ContextContractError> {
        self.validate()?;
        if self.space != key.scope {
            return Err(ContextContractError(
                "context authority does not match thread",
            ));
        }
        let owner = owner_user_id.map(UserId::as_str);
        if owner.is_some_and(|id| {
            !identifier(id)
                || key
                    .surface_id
                    .user_id()
                    .is_some_and(|encoded| encoded != id)
        }) {
            return Err(ContextContractError("invalid thread owner binding"));
        }
        if let ContextAudience::User { user_id } = &self.audience
            && (!key.surface_id.is_personal()
                || key.surface_id.user_id().or(owner) != Some(user_id.as_str()))
        {
            return Err(ContextContractError(
                "private context does not match thread audience",
            ));
        }
        Ok(())
    }
}

impl ContextCursor {
    pub fn validate(&self) -> Result<(), ContextContractError> {
        if !identifier(&self.epoch) || self.sequence > MAX_CONTEXT_SEQUENCE {
            return Err(ContextContractError("invalid context cursor"));
        }
        Ok(())
    }
}

impl ContextSnapshot {
    pub fn validate(&self) -> Result<(), ContextContractError> {
        self.authority.validate()?;
        self.cursor.validate()?;
        if !self.generation.is_complete() || self.context.home_timezone.trim().is_empty() {
            return Err(ContextContractError("incomplete context snapshot"));
        }
        Ok(())
    }
}

impl ContextBoundary {
    pub fn validate(&self) -> Result<(), ContextContractError> {
        if self.sequence == 0 || self.sequence > MAX_CONTEXT_SEQUENCE {
            return Err(ContextContractError("invalid context boundary sequence"));
        }
        self.snapshot.validate()
    }

    pub fn validate_for(&self, context: &InvocationContext) -> Result<(), ContextContractError> {
        self.validate()?;
        self.snapshot.authority.validate_for(context)
    }
}
