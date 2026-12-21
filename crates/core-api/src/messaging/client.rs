//! Internal lookup between a Space and the Messaging backend that owns the account.
//! The authenticated tenant and Space travel in the request envelope.
use super::MessagingModelError;
use crate::{
    client_identity::valid_id,
    client_object_id::{
        is_messaging_client_id, personal_messaging_client_id, shared_messaging_client_id,
    },
    RecipientId,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A caller normalizes each list once. Whole-Space delivery still requires an
/// outcome for every explicitly selected client and validation of every user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessagingClientQuery {
    pub client_ids: Vec<String>,
    pub user_ids: Vec<String>,
    pub include_space: bool,
}

/// A terminal transition is independent of the current recipient set. Mark the
/// original request closed before looking up exact provider sessions. Never
/// attach the question, answer, or user list to this control message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessagingDialogClose {
    pub tenant_id: String,
    pub space_id: String,
    pub dialog_id: String,
    pub expires_at: i64,
}

impl MessagingDialogClose {
    pub fn validate(&self) -> Result<(), MessagingModelError> {
        if !valid_id(&self.tenant_id)
            || !valid_id(&self.space_id)
            || !valid_id(&self.dialog_id)
            || self.expires_at <= 0
        {
            return Err(MessagingModelError("invalid Messaging dialog closure"));
        }
        Ok(())
    }
}

/// A concrete dispatch pins both the binding generation and the actual
/// delivery address (including its lane). Neither can stand for the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessagingEndpoint {
    pub client_id: String,
    pub recipient: RecipientId,
}

/// Private payload of a Host notification/dialog delivery. Never interpreted
/// by the ordinary conversation event path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessagingProjection {
    pub client_id: String,
    pub space_name: String,
    pub payload: String,
}

/// Private Core -> local Host envelope. The Core supplies the complete current
/// membership of its authenticated Space. Never accept this envelope from a
/// Facade client or use it to provide membership evidence to the cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostMessagingClientQuery {
    pub tenant_id: String,
    pub space_id: String,
    pub member_ids: Vec<String>,
    pub query: MessagingClientQuery,
}

impl HostMessagingClientQuery {
    pub fn validate(&self) -> Result<(), MessagingModelError> {
        self.query.validate()?;
        let mut members = HashSet::new();
        if !valid_id(&self.tenant_id)
            || !valid_id(&self.space_id)
            || self
                .member_ids
                .iter()
                .any(|id| !valid_id(id) || !members.insert(id))
            || self.query.user_ids.iter().any(|id| !members.contains(id))
        {
            return Err(MessagingModelError("invalid messaging discovery scope"));
        }
        Ok(())
    }

    pub fn validate_results(
        &self,
        results: &[MessagingClientResult],
    ) -> Result<(), MessagingModelError> {
        self.validate()?;
        self.query.validate_results(results)?;
        let members: HashSet<_> = self.member_ids.iter().collect();
        if results.iter().any(|result| matches!(result, MessagingClientResult::Personal { user_id, .. } if !members.contains(user_id))) {
            return Err(MessagingModelError("messaging recipient is outside the source Space"));
        }
        Ok(())
    }
}

impl MessagingClientQuery {
    pub fn validate(&self) -> Result<(), MessagingModelError> {
        if !self.include_space && self.client_ids.is_empty() && self.user_ids.is_empty() {
            return Err(MessagingModelError("empty messaging selection"));
        }
        let mut ids = HashSet::new();
        for id in &self.client_ids {
            if !is_messaging_client_id(id) || !ids.insert(id) {
                return Err(MessagingModelError("invalid or duplicate messaging client"));
            }
        }
        ids.clear();
        for user in &self.user_ids {
            if !valid_id(user) || !ids.insert(user) {
                return Err(MessagingModelError("invalid or duplicate messaging user"));
            }
        }
        Ok(())
    }

    /// Reject truncated results and response items outside the requested selection.
    /// The owning backend separately verifies membership and account ownership.
    pub fn validate_results(
        &self,
        items: &[MessagingClientResult],
    ) -> Result<(), MessagingModelError> {
        self.validate()?;
        let mut pending: HashSet<_> = self.client_ids.iter().map(String::as_str).collect();
        let users: HashSet<_> = self.user_ids.iter().map(String::as_str).collect();
        let mut seen = HashSet::new();
        let mut routes = HashSet::new();
        for item in items {
            let id = item.client_id();
            if !is_messaging_client_id(id) || !seen.insert(id) {
                return Err(MessagingModelError("invalid or duplicate messaging result"));
            }
            if item.support().is_some_and(|support| {
                support.display_name.trim().is_empty()
                    || support.display_name.chars().any(char::is_control)
            }) {
                return Err(MessagingModelError(
                    "invalid Messaging provider display name",
                ));
            }
            let explicit = pending.remove(id);
            let selected = match item {
                MessagingClientResult::Personal {
                    user_id, recipient, ..
                } => {
                    valid_id(user_id)
                        && is_base(recipient, false)
                        && routes.insert(recipient.as_str())
                        && (explicit || self.include_space || users.contains(user_id.as_str()))
                }
                MessagingClientResult::Shared { recipient, .. } => {
                    is_base(recipient, true)
                        && routes.insert(recipient.as_str())
                        && (explicit || self.include_space)
                }
                MessagingClientResult::NotFound { .. }
                | MessagingClientResult::NotHosted { .. } => explicit,
                MessagingClientResult::Unavailable { .. } => {
                    explicit || self.include_space || !users.is_empty()
                }
            };
            if !selected {
                return Err(MessagingModelError("unexpected messaging result"));
            }
        }
        if !pending.is_empty() {
            return Err(MessagingModelError("missing explicit messaging result"));
        }
        Ok(())
    }
}

fn is_base(recipient: &RecipientId, shared: bool) -> bool {
    recipient.messaging_surface().is_some_and(|surface| {
        surface.is_group() == shared
            && surface.messaging_route().is_some_and(|route| {
                route.lane_id.is_none()
                    && !route.account_id.chars().any(char::is_control)
                    && !route.conversation_id.chars().any(char::is_control)
            })
    })
}

/// The owner supplies current provider metadata, independent of any per-Space mute setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessagingClientSupport {
    pub display_name: String,
    pub notification: bool,
    pub dialog: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum MessagingClientResult {
    Personal {
        client_id: String,
        recipient: RecipientId,
        support: MessagingClientSupport,
        user_id: String,
    },
    Shared {
        client_id: String,
        recipient: RecipientId,
        support: MessagingClientSupport,
    },
    NotFound {
        client_id: String,
    },
    /// No local registration for this ID. Only this outcome permits cloud discovery.
    NotHosted {
        client_id: String,
    },
    Unavailable {
        client_id: String,
    },
}

impl MessagingClientResult {
    pub fn support(&self) -> Option<&MessagingClientSupport> {
        match self {
            Self::Personal { support, .. } | Self::Shared { support, .. } => Some(support),
            _ => None,
        }
    }
    pub fn client_id(&self) -> &str {
        match self {
            Self::Personal { client_id, .. }
            | Self::Shared { client_id, .. }
            | Self::NotFound { client_id }
            | Self::NotHosted { client_id }
            | Self::Unavailable { client_id } => client_id,
        }
    }
}

/// Inputs belong to one verified current relationship. No variant for a Bot owner.
/// The caller must verify the actual actor on inbound operations separately.
#[derive(Debug, Clone, Copy)]
pub enum MessagingBinding<'a> {
    Personal {
        link_id: &'a str,
        member: bool,
        active_space: Option<&'a str>,
    },
    Shared {
        binding_id: &'a str,
        bound_space: &'a str,
        grant: bool,
    },
}

impl MessagingBinding<'_> {
    /// The caller supplies the source Space, and only a live, served relationship.
    /// A missing relationship is a denial. A failed read must propagate as an error.
    pub fn permits_delivery(
        &self,
        tenant: &str,
        space: &str,
        client_id: &str,
        recipient: &RecipientId,
    ) -> bool {
        if !valid_id(space) {
            return false;
        }
        match self {
            Self::Personal {
                link_id, member, ..
            } => {
                *member
                    && personal_messaging_client_id(tenant, link_id, recipient)
                        .is_ok_and(|id| id == client_id)
            }
            Self::Shared {
                binding_id,
                bound_space,
                grant,
            } => {
                *grant
                    && *bound_space == space
                    && shared_messaging_client_id(tenant, binding_id, recipient)
                        .is_ok_and(|id| id == client_id)
            }
        }
    }

    /// Ordinary chat and Agent approvals follow the selected Space. Replies to a
    /// business dialog use its stored Space and the complete original address.
    pub fn permits_conversation(
        &self,
        tenant: &str,
        space: &str,
        client_id: &str,
        recipient: &RecipientId,
    ) -> bool {
        self.permits_delivery(tenant, space, client_id, recipient)
            && match self {
                Self::Personal { active_space, .. } => *active_space == Some(space),
                Self::Shared { .. } => true,
            }
    }
}
