//! Authenticated application identity, independent of transport and device form.
//!
//! These types carry the result of credential verification. Deserializing them
//! never authenticates a caller. Only trusted ingress may attach them to a
//! request; ordinary request bodies and MWS clientInfo cannot select identity.

use serde::{Deserialize, Serialize};

pub use conversation_api::ClientPrincipal;

/// A registered native AppClient has a durable ID. Web connections and trusted
/// Messaging replies have a User principal without an AppClient. The ingress
/// verifies their distinct transport and authority before attaching a principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthenticatedClient {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_client_id: Option<String>,
    pub principal: ClientPrincipal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientIdentityError {
    InvalidIdentifier,
    MissingEnrollment,
    SpaceMismatch,
}

impl std::fmt::Display for ClientIdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidIdentifier => "Invalid authenticated Client identifier",
            Self::MissingEnrollment => "Space Client enrollment is required",
            Self::SpaceMismatch => "Client belongs to a different Space",
        })
    }
}

impl std::error::Error for ClientIdentityError {}

impl AuthenticatedClient {
    /// Structural and target binding validation, after credential verification.
    /// A User principal still requires current membership/role authorization at
    /// the operation boundary. This check never grants access by itself.
    pub fn validate_for(&self, tenant_id: &str, space_id: &str) -> Result<(), ClientIdentityError> {
        let endpoint_valid = match self.app_client_id.as_deref() {
            Some(id) => crate::client_object_id::is_app_client_id(id),
            None => {
                matches!(self.principal, ClientPrincipal::User { .. })
                    && self.credential_id.is_none()
            }
        };
        if !valid_id(tenant_id)
            || !valid_id(space_id)
            || !endpoint_valid
            || self
                .credential_id
                .as_deref()
                .is_some_and(|id| !valid_id(id))
        {
            return Err(ClientIdentityError::InvalidIdentifier);
        }
        match &self.principal {
            ClientPrincipal::User { user_id } if !valid_id(user_id) => {
                Err(ClientIdentityError::InvalidIdentifier)
            }
            ClientPrincipal::User { .. } => Ok(()),
            ClientPrincipal::Space {
                tenant_id: bound_tenant,
                space_id: bound_scope,
            } => {
                if self.credential_id.is_none() {
                    return Err(ClientIdentityError::MissingEnrollment);
                }
                if bound_tenant != tenant_id || bound_scope != space_id {
                    return Err(ClientIdentityError::SpaceMismatch);
                }
                Ok(())
            }
        }
    }

    /// Resolve the authenticated Client's catalog. Device/enrollment identity is
    /// validated but never included in the shared Space group's storage key.
    pub fn conversation_surface(
        &self,
        tenant_id: &str,
        space_id: &str,
    ) -> Result<conversation_api::ConversationSurface, ClientIdentityError> {
        self.validate_for(tenant_id, space_id)?;
        self.principal
            .client_surface(tenant_id, space_id)
            .map_err(|_| ClientIdentityError::InvalidIdentifier)
    }

    /// No initializer/owner fallback: a Space Client has no acting user.
    pub fn user_id(&self) -> Option<&str> {
        match &self.principal {
            ClientPrincipal::User { user_id } => Some(user_id),
            ClientPrincipal::Space { .. } => None,
        }
    }

    pub fn is_space_client(&self) -> bool {
        matches!(self.principal, ClientPrincipal::Space { .. })
    }
}

pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}
