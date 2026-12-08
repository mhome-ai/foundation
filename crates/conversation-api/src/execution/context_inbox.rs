//! Agent-only context delivery contracts. No queue, storage, subscription, or message bus.

use serde::{Deserialize, Serialize};

use super::{
    ContextGeneration, InvocationContext, OperationalContext, OperationalContextDelta,
    SpaceContext, UserId,
};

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

/// Order within one authority's durable context stream. Never compare different epochs.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextCursor {
    pub epoch: String,
    pub sequence: u64,
}

/// Complete immutable facts rendered from one committed source snapshot.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextSnapshot {
    pub authority: ContextAuthority,
    pub cursor: ContextCursor,
    pub generation: ContextGeneration,
    pub context: OperationalContext,
}

/// Cumulative section replacement from an exact base, never a field-level merge patch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextUpdate {
    pub authority: ContextAuthority,
    pub from: ContextCursor,
    pub to: ContextCursor,
    pub delta: OperationalContextDelta,
}

/// Immutable context captured at an Agent input boundary. Sequence belongs to the thread
/// Inbox, not the authority stream. Coalescing must not cross this boundary.
/// Storage may share the snapshot by reference; the execution contract carries its value.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextBoundary {
    pub sequence: u64,
    pub snapshot: ContextSnapshot,
}

/// Consumption coupled to a selected checkpoint, never an acknowledgement of notification.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextReceipt {
    pub sequence: u64,
    pub authority: ContextAuthority,
    pub cursor: ContextCursor,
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

    /// Bind consumption to the storage key and its independently authenticated owner.
    /// Messaging personal surfaces do not encode a user ID, so private receipts require
    /// `owner_user_id` from the stored Thread binding. Never derive it from the receipt,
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

    /// Describes consumption; constructing this value does not commit or acknowledge it.
    pub fn receipt(&self) -> ContextReceipt {
        ContextReceipt {
            sequence: self.sequence,
            authority: self.snapshot.authority.clone(),
            cursor: self.snapshot.cursor.clone(),
        }
    }
}

impl ContextReceipt {
    pub fn validate(&self) -> Result<(), ContextContractError> {
        if self.sequence == 0 || self.sequence > MAX_CONTEXT_SEQUENCE {
            return Err(ContextContractError("invalid context receipt sequence"));
        }
        self.authority.validate()?;
        self.cursor.validate()
    }

    /// Duplicate receipts are idempotent. Otherwise both the thread order and source order
    /// must be preserved. A new epoch requires explicit snapshot recovery, not this method.
    pub fn validate_after(&self, previous: &Self) -> Result<(), ContextContractError> {
        self.validate()?;
        previous.validate()?;
        if self == previous {
            return Ok(());
        }
        if self.authority != previous.authority
            || self.cursor.epoch != previous.cursor.epoch
            || self.sequence <= previous.sequence
            || self.cursor.sequence < previous.cursor.sequence
        {
            return Err(ContextContractError(
                "context receipt would regress or change authority",
            ));
        }
        Ok(())
    }
}

impl ContextUpdate {
    pub fn validate(&self) -> Result<(), ContextContractError> {
        self.authority.validate()?;
        self.from.validate()?;
        self.to.validate()?;
        if self.from.epoch != self.to.epoch || self.to.sequence <= self.from.sequence {
            return Err(ContextContractError(
                "context update must advance within one epoch",
            ));
        }
        self.delta.validate()
    }

    /// Applies only to the exact authoritative base. On mismatch the owner must supply an
    /// appropriate snapshot; accepting a numerically newer delta is not a recovery strategy.
    pub fn apply_to(
        &self,
        base: &ContextSnapshot,
    ) -> Result<ContextSnapshot, ContextContractError> {
        self.validate()?;
        base.validate()?;
        if self.authority != base.authority || self.from != base.cursor {
            return Err(ContextContractError("context update base does not match"));
        }
        let mut context = base.context.clone();
        for (old, new, value, target) in [
            (
                &base.generation.user_space,
                &self.delta.generation.user_space,
                &self.delta.user_space,
                &mut context.user_space,
            ),
            (
                &base.generation.identity,
                &self.delta.generation.identity,
                &self.delta.identity,
                &mut context.identity,
            ),
            (
                &base.generation.memory,
                &self.delta.generation.memory,
                &self.delta.memory,
                &mut context.memory,
            ),
            (
                &base.generation.integration_guide,
                &self.delta.generation.integration_guide,
                &self.delta.integration_guide,
                &mut context.integration_guide,
            ),
            (
                &base.generation.installed_integrations,
                &self.delta.generation.installed_integrations,
                &self.delta.installed_integrations,
                &mut context.installed_integrations,
            ),
            (
                &base.generation.space_integrations,
                &self.delta.generation.space_integrations,
                &self.delta.space_integrations,
                &mut context.space_integrations,
            ),
        ] {
            match value {
                None if old != new => {
                    return Err(ContextContractError("changed context section is missing"));
                }
                Some(value) if old == new && value != target => {
                    return Err(ContextContractError(
                        "context content changed without a new generation",
                    ));
                }
                Some(value) => target.clone_from(value),
                None => {}
            }
        }
        if let (Some(timezone), Some(units)) =
            (&self.delta.home_timezone, &self.delta.display_units)
        {
            if base.generation.user_space == self.delta.generation.user_space
                && (timezone != &context.home_timezone || units != &context.display_units)
            {
                return Err(ContextContractError(
                    "context presentation changed without a new generation",
                ));
            }
            context.home_timezone.clone_from(timezone);
            context.display_units.clone_from(units);
        }
        let next = ContextSnapshot {
            authority: self.authority.clone(),
            cursor: self.to.clone(),
            generation: self.delta.generation.clone(),
            context,
        };
        next.validate()?;
        Ok(next)
    }
}

impl OperationalContextDelta {
    /// Section payloads replace complete values. Some("") and Some(empty map) clear values;
    /// None means absent/unchanged, never a successful empty result after a read failure.
    pub fn validate(&self) -> Result<(), ContextContractError> {
        if !self.generation.is_complete() {
            return Err(ContextContractError("incomplete context generation"));
        }
        let user_space = self.user_space.is_some();
        if self.home_timezone.is_some() != user_space || self.display_units.is_some() != user_space
        {
            return Err(ContextContractError(
                "user_space, timezone and units must be delivered atomically",
            ));
        }
        if self
            .home_timezone
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(ContextContractError("empty context timezone"));
        }
        Ok(())
    }
}
