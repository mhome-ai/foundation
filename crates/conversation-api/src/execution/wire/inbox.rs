//! Passive host Inbox traffic, separate from Agent commands and durable Runtime events.
//!
//! The Agent host owns coalescing and user-input preparation. The business service supplies
//! authorized facts and conditional storage. A notification never starts or wakes an Agent run.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::ProtocolError;
use crate::execution::{
    ContextAuthority, ContextBoundary, ContextSnapshot, ConversationSurface, InvocationContext,
    MAX_CONTEXT_SEQUENCE, ThreadId,
};

pub const INBOX_VERSION: u16 = 2;
pub const MAX_INBOX_MESSAGE_BYTES: usize = 2 * 1024 * 1024;

use super::{InboxDependency, MAX_INBOX_DEPENDENCIES};

/// Equality tokens only: no source revision, execution order, or delivery acknowledgement.
pub type InboxChanges = BTreeMap<InboxDependency, String>;

/// Immutable Thread authority, including personal-vs-shared visibility.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboxTarget {
    pub authority: ContextAuthority,
    pub surface_id: ConversationSurface,
    pub thread_id: ThreadId,
}

impl InboxTarget {
    /// This checks shape only. The store must obtain the personal owner independently.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        required(self.thread_id.as_str())?;
        self.authority.validate().map_err(invalid)?;
        if let crate::execution::ContextAudience::User { user_id } = &self.authority.audience
            && (!self.surface_id.is_personal()
                || self
                    .surface_id
                    .user_id()
                    .is_some_and(|owner| owner != user_id.as_str()))
        {
            return Err(invalid("private Inbox target does not match its surface"));
        }
        // Private Messaging surfaces have no encoded product user. The storage adapter must
        // validate_for_thread with its independently stored owner; never fabricate that owner
        // from the message's claimed audience here.
        Ok(())
    }
}

/// Durable prepared facts and cold markers. The revision is a storage CAS token, not model state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboxState {
    pub revision: u64,
    pub sequence: u64,
    #[serde(deserialize_with = "required_optional")]
    pub snapshot: Option<ContextSnapshot>,
    #[serde(deserialize_with = "unique_changes")]
    pub pending: InboxChanges,
    /// First use or newly installed subscriptions must refresh every dependency once.
    pub refresh_all: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboxMessage {
    pub version: u16,
    pub agent_session_id: String,
    pub request_id: String,
    pub payload: InboxPayload,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum InboxPayload {
    /// Lion -> owning host, one attempt, no response. Never enters a Runtime work queue.
    Notify {
        target: InboxTarget,
        dispatch_id: String,
        #[serde(deserialize_with = "unique_changes")]
        changes: InboxChanges,
    },
    /// Host -> store, only while admitting genuine user input. Also registers subscriptions.
    Load {
        context: InvocationContext,
        dispatch_id: String,
    },
    Loaded {
        state: InboxState,
    },
    /// Host selects the changed dependencies; the business adapter renders authoritative facts.
    Refresh {
        context: InvocationContext,
        dispatch_id: String,
        #[serde(deserialize_with = "required_optional")]
        previous: Option<ContextSnapshot>,
        /// Known observation gap/new fact cache owner: reread the full authorized baseline,
        /// including existing connections. A set of dirty keys alone cannot express this.
        refresh_all: bool,
        #[serde(deserialize_with = "unique_dependencies")]
        dependencies: BTreeSet<InboxDependency>,
    },
    Refreshed {
        snapshot: ContextSnapshot,
    },
    /// Atomically save prepared facts/sequence and remove only the captured cold tokens.
    Commit {
        context: InvocationContext,
        dispatch_id: String,
        expected_revision: u64,
        #[serde(deserialize_with = "unique_changes")]
        captured: InboxChanges,
        boundary: ContextBoundary,
    },
    Committed {
        saved: bool,
    },
    /// One best-effort storage attempt for an evicted/released hot entry. No retry queue.
    /// Authorization uses the independently stored Thread authority, not a live dispatch:
    /// delayed spills must remain possible after that dispatch releases execution ownership.
    Spill {
        target: InboxTarget,
        #[serde(deserialize_with = "unique_changes")]
        changes: InboxChanges,
    },
    /// Storage completion only; never a model-consumption acknowledgement.
    #[serde(deserialize_with = "crate::execution::deserialize_empty_variant")]
    Stored,
    Failed {
        code: String,
        message: String,
    },
}

impl InboxMessage {
    pub fn decode_json(input: &str) -> Result<Self, ProtocolError> {
        if input.len() > MAX_INBOX_MESSAGE_BYTES {
            return Err(invalid("Inbox document exceeds wire byte budget"));
        }
        // serde_ignored also closes reused nested types that do not deny unknown fields.
        let mut deserializer = serde_json::Deserializer::from_str(input);
        let mut unknown = None;
        let message: Self = serde_ignored::deserialize(&mut deserializer, |path| {
            unknown = Some(path.to_string());
        })
        .map_err(|error| ProtocolError::InvalidJson {
            message: error.to_string(),
        })?;
        deserializer
            .end()
            .map_err(|error| ProtocolError::InvalidJson {
                message: error.to_string(),
            })?;
        if let Some(path) = unknown {
            return Err(ProtocolError::UnknownField { path });
        }
        message.validate()?;
        Ok(message)
    }

    pub fn validate(&self) -> Result<(), ProtocolError> {
        if self.version != INBOX_VERSION {
            return Err(ProtocolError::UnsupportedVersion {
                actual: self.version,
            });
        }
        required(&self.agent_session_id)?;
        required(&self.request_id)?;
        match &self.payload {
            InboxPayload::Notify {
                target,
                dispatch_id,
                changes,
            } => {
                target.validate()?;
                required(dispatch_id)?;
                markers(changes, false)?;
            }
            InboxPayload::Spill { target, changes } => {
                target.validate()?;
                markers(changes, false)?;
            }
            InboxPayload::Load {
                context,
                dispatch_id,
            } => invocation(context, dispatch_id)?,
            InboxPayload::Loaded { state } => {
                number(state.revision)?;
                number(state.sequence)?;
                markers(&state.pending, true)?;
                if state.snapshot.is_some() != (state.sequence > 0) {
                    return Err(invalid(
                        "prepared snapshot and sequence must be present together",
                    ));
                }
                if let Some(snapshot) = &state.snapshot {
                    snapshot.validate().map_err(invalid)?;
                } else if !state.refresh_all {
                    return Err(invalid("first input must refresh all dependencies"));
                }
            }
            InboxPayload::Refresh {
                context,
                dispatch_id,
                previous,
                refresh_all,
                dependencies,
            } => {
                invocation(context, dispatch_id)?;
                if (!refresh_all && dependencies.is_empty())
                    || dependencies.len() > MAX_INBOX_DEPENDENCIES
                {
                    return Err(invalid(
                        "refresh requires a bounded set of changed dependencies",
                    ));
                }
                for dependency in dependencies {
                    dependency.validate().map_err(invalid)?;
                }
                if previous.is_none() && !refresh_all {
                    return Err(invalid("initial facts require a full baseline"));
                }
                if let Some(snapshot) = previous {
                    snapshot.validate().map_err(invalid)?;
                    snapshot.authority.validate_for(context).map_err(invalid)?;
                }
            }
            InboxPayload::Refreshed { snapshot } => snapshot.validate().map_err(invalid)?,
            InboxPayload::Commit {
                context,
                dispatch_id,
                expected_revision,
                captured,
                boundary,
            } => {
                invocation(context, dispatch_id)?;
                number(*expected_revision)?;
                markers(captured, true)?;
                boundary.validate_for(context).map_err(invalid)?;
            }
            InboxPayload::Failed { code, message } => {
                required(code)?;
                required(message)?;
            }
            InboxPayload::Committed { .. } | InboxPayload::Stored => {}
        }
        Ok(())
    }

    pub fn validate_for_session(&self, active_session: &str) -> Result<(), ProtocolError> {
        self.validate()?;
        if self.agent_session_id != active_session {
            return Err(invalid("Inbox message belongs to another session"));
        }
        Ok(())
    }

    /// Bind a reply to its immutable pending request, including snapshot visibility.
    /// Notifications have no successful or failed acknowledgement on this channel.
    pub fn validate_response_to(
        &self,
        request: &Self,
        active_session: &str,
    ) -> Result<(), ProtocolError> {
        request.validate_for_session(active_session)?;
        self.validate_for_session(active_session)?;
        if self.request_id != request.request_id {
            return Err(invalid("Inbox response does not match the pending request"));
        }
        let matched = match (&request.payload, &self.payload) {
            (InboxPayload::Load { context, .. }, InboxPayload::Loaded { state }) => {
                if let Some(snapshot) = &state.snapshot {
                    snapshot.authority.validate_for(context).map_err(invalid)?;
                }
                true
            }
            (InboxPayload::Refresh { context, .. }, InboxPayload::Refreshed { snapshot }) => {
                snapshot.authority.validate_for(context).map_err(invalid)?;
                true
            }
            (InboxPayload::Commit { .. }, InboxPayload::Committed { .. })
            | (InboxPayload::Spill { .. }, InboxPayload::Stored)
            | (
                InboxPayload::Load { .. }
                | InboxPayload::Refresh { .. }
                | InboxPayload::Commit { .. }
                | InboxPayload::Spill { .. },
                InboxPayload::Failed { .. },
            ) => true,
            _ => false,
        };
        if !matched {
            return Err(invalid("unexpected Inbox response type"));
        }
        Ok(())
    }
}

fn invocation(context: &InvocationContext, dispatch_id: &str) -> Result<(), ProtocolError> {
    super::validate_context(context)?;
    required(dispatch_id)
}

fn number(value: u64) -> Result<(), ProtocolError> {
    if value > MAX_CONTEXT_SEQUENCE {
        Err(invalid("Inbox number exceeds the JSON-safe integer range"))
    } else {
        Ok(())
    }
}

fn markers(changes: &InboxChanges, allow_empty: bool) -> Result<(), ProtocolError> {
    if !allow_empty && changes.is_empty() {
        return Err(invalid("notification must identify changed dependencies"));
    }
    if changes.len() > MAX_INBOX_DEPENDENCIES {
        return Err(invalid("too many Inbox dependencies"));
    }
    for (dependency, token) in changes {
        dependency.validate().map_err(invalid)?;
        if token.is_empty()
            || token.len() > 128
            || !token
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"._:-".contains(&ch))
        {
            return Err(invalid("invalid Inbox equality token"));
        }
    }
    Ok(())
}

fn required(value: &str) -> Result<(), ProtocolError> {
    if value
        .trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
        .is_empty()
    {
        Err(invalid("Inbox identifier or diagnostic is blank"))
    } else {
        Ok(())
    }
}

fn invalid(error: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::InvalidBinding(error.to_string())
}

fn required_optional<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ContextSnapshot>, D::Error> {
    Option::deserialize(deserializer)
}

fn unique_dependencies<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeSet<InboxDependency>, D::Error> {
    struct DependenciesVisitor;
    impl<'de> serde::de::Visitor<'de> for DependenciesVisitor {
        type Value = BTreeSet<InboxDependency>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a bounded set of distinct Inbox dependencies")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut sequence: A,
        ) -> Result<Self::Value, A::Error> {
            let mut result = BTreeSet::new();
            while let Some(dependency) = sequence.next_element()? {
                if result.len() == MAX_INBOX_DEPENDENCIES || !result.insert(dependency) {
                    return Err(serde::de::Error::custom(
                        "too many or duplicate Inbox dependencies",
                    ));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_seq(DependenciesVisitor)
}

fn unique_changes<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<InboxChanges, D::Error> {
    struct ChangesVisitor;
    impl<'de> serde::de::Visitor<'de> for ChangesVisitor {
        type Value = InboxChanges;
        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("unique Inbox dependency equality tokens")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            let mut changes = InboxChanges::new();
            while let Some((dependency, token)) = map.next_entry()? {
                if changes.len() == MAX_INBOX_DEPENDENCIES {
                    return Err(serde::de::Error::custom("too many Inbox dependencies"));
                }
                if changes.insert(dependency, token).is_some() {
                    return Err(serde::de::Error::custom("duplicate Inbox dependency"));
                }
            }
            Ok(changes)
        }
    }
    deserializer.deserialize_map(ChangesVisitor)
}
