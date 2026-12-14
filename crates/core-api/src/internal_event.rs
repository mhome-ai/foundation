//! Transient backend change notices. No bus, subscriber registry, retry or client API.
//!
//! The authenticated transport supplies/validates the deployment and process identity.
//! A decoded envelope is not an authorization grant or proof of local publication.

use serde::{Deserialize, Serialize};

pub const INTERNAL_EVENT_VERSION: u16 = 1;
pub const MAX_INTERNAL_EVENT_BYTES: usize = 16 * 1024;
pub const MAX_CHANGED_FIELDS: usize = 32;
pub const MAX_EVENT_INTEGER: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventOrigin {
    /// Server-bound namespace, not a caller-selected topic. LOCAL Relay uses its authorized
    /// cloud namespace; LOCAL is a runtime mode, not another cloud deployment authority.
    pub deployment: String,
    /// Process incarnation, renewed at every process start, not a stable machine name.
    pub process_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventAuthority {
    Account { user_id: String },
    Space { tenant_id: String, space_id: String },
    Tenant { tenant_id: String },
}

/// Payload exposure. A personal catalog/suggestion notice is never a shared-space notice.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventVisibility {
    Shared {},
    User { user_id: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Facts committed. Notifications contain identities/fields, never replacement values.
    Committed,
    /// Explicit deletion hint. Read current state before acting: the resource may be recreated.
    Deleted,
    /// State may have changed, including an uncertain write outcome. No commit is asserted.
    Invalidated,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InternalEventType {
    SpaceMetadataChanged,
    SpaceLocationChanged,
    SpacePreferencesChanged,
    SpaceReleaseChannelChanged,
    SpaceMembershipChanged,
    UserProfileChanged,
    AgentIdentityChanged,
    AgentMemoryChanged,
    IntegrationMembershipChanged,
    IntegrationConnectionChanged,
    IntegrationCatalogChanged,
    ProviderEnvironmentInvalidated,
    BridgeRouteInvalidated,
    UserNavigationChanged,
    WidgetInventoryChanged,
    CanvasLayoutChanged,
    CardContentChanged,
    CanvasDocumentChanged,
    EntityAttributesChanged,
    TwinInventoryChanged,
    AutomationDefinitionChanged,
    SuggestionRunChanged,
    SuggestionItemChanged,
    GroupMembershipChanged,
}

/// Cross-process envelope for catalogued invalidations only. A private Host callback,
/// local post-apply event or Provider action does not gain a wire variant merely to unify names.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalEvent {
    pub schema_version: u16,
    pub event_id: String,
    pub event_type: InternalEventType,
    pub origin: EventOrigin,
    pub authority: EventAuthority,
    pub visibility: EventVisibility,
    /// Resource ID. Its kind is fixed by event_type; see the normative catalog.
    pub subject_id: String,
    pub change: ChangeKind,
    /// Explicit field names; empty means invalidate this resource, not all resources.
    /// Consumers union sets when coalescing. It is never a patch containing private values.
    pub changed_fields: Vec<String>,
    /// Optional equality token; never sort it or event timestamps for cross-node ordering.
    #[serde(deserialize_with = "required_optional")]
    pub resource_revision: Option<String>,
    pub occurred_at_unix_ms: u64,
    #[serde(deserialize_with = "required_optional")]
    pub correlation_id: Option<String>,
    #[serde(deserialize_with = "required_optional")]
    pub causation_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventContractError(pub &'static str);

impl std::fmt::Display for EventContractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for EventContractError {}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
}

impl InternalEvent {
    /// Reject oversized input before allocating/deserializing. Struct decoding also rejects
    /// duplicate fields, unknown fields (including nested authority) and trailing documents.
    pub fn decode_json(input: &str) -> Result<Self, EventContractError> {
        if input.len() > MAX_INTERNAL_EVENT_BYTES {
            return Err(EventContractError("event exceeds wire byte budget"));
        }
        let event: Self = serde_json::from_str(input)
            .map_err(|_| EventContractError("invalid internal event JSON"))?;
        event.validate()?;
        Ok(event)
    }

    pub fn validate(&self) -> Result<(), EventContractError> {
        if self.schema_version != INTERNAL_EVENT_VERSION
            || !identifier(&self.event_id)
            || !identifier(&self.subject_id)
            || !identifier(&self.origin.deployment)
            || !identifier(&self.origin.process_id)
            || self.occurred_at_unix_ms > MAX_EVENT_INTEGER
            || [
                &self.resource_revision,
                &self.correlation_id,
                &self.causation_id,
            ]
            .into_iter()
            .flatten()
            .any(|value| !identifier(value))
        {
            return Err(EventContractError(
                "invalid internal event identity/version",
            ));
        }
        match &self.authority {
            EventAuthority::Account { user_id } if identifier(user_id) => {}
            EventAuthority::Space {
                tenant_id,
                space_id,
            } if identifier(tenant_id) && identifier(space_id) => {}
            EventAuthority::Tenant { tenant_id } if identifier(tenant_id) => {}
            _ => return Err(EventContractError("invalid event authority")),
        }
        if let EventVisibility::User { user_id } = &self.visibility {
            if !identifier(user_id) {
                return Err(EventContractError("invalid event visibility"));
            }
            if let EventAuthority::Account { user_id: owner } = &self.authority {
                if owner != user_id {
                    return Err(EventContractError(
                        "account visibility does not match owner",
                    ));
                }
            }
        }
        use InternalEventType::*;
        let account = matches!(self.authority, EventAuthority::Account { .. });
        let tenant = matches!(self.authority, EventAuthority::Tenant { .. });
        let expected_account =
            matches!(self.event_type, UserProfileChanged | UserNavigationChanged);
        let expected_tenant = matches!(
            self.event_type,
            IntegrationCatalogChanged | ProviderEnvironmentInvalidated
        );
        if account != expected_account || tenant != expected_tenant {
            return Err(EventContractError(
                "event type does not match its authority",
            ));
        }
        if account && !matches!(self.visibility, EventVisibility::User { .. }) {
            return Err(EventContractError(
                "account event requires owner visibility",
            ));
        }
        let private_capable = account
            || matches!(
                self.event_type,
                IntegrationCatalogChanged | SuggestionRunChanged | SuggestionItemChanged
            );
        if !private_capable && !matches!(self.visibility, EventVisibility::Shared {}) {
            return Err(EventContractError("event requires shared visibility"));
        }
        if matches!(
            self.event_type,
            ProviderEnvironmentInvalidated | BridgeRouteInvalidated
        ) && self.change != ChangeKind::Invalidated
        {
            return Err(EventContractError(
                "invalidation event cannot assert a committed value",
            ));
        }
        if self.changed_fields.len() > MAX_CHANGED_FIELDS {
            return Err(EventContractError("too many changed fields"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for field in &self.changed_fields {
            if field.is_empty()
                || field.len() > 64
                || !field
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._".contains(&c))
                || !seen.insert(field)
            {
                return Err(EventContractError("invalid or duplicate changed field"));
            }
        }
        // Types/field limits bound compact serialization below MAX_INTERNAL_EVENT_BYTES.
        Ok(())
    }

    /// Checks independently obtained transport bindings, not business ACLs. Relay adapters
    /// must obtain allowed original process identities from authenticated routing state.
    /// Callers must never pass this envelope's own origin as the expected binding.
    pub fn validate_origin(&self, trusted: &EventOrigin) -> Result<(), EventContractError> {
        self.validate()?;
        if self.origin != *trusted {
            return Err(EventContractError(
                "event origin does not match authenticated transport",
            ));
        }
        Ok(())
    }
}

fn required_optional<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::deserialize(deserializer)
}
