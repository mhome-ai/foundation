//! Client object IDs derived from authenticated inputs. Format checks do not grant access.
use crate::client_identity::{
    valid_id, ClientIdentityError, ClientIdentityError::InvalidIdentifier,
};
use crate::RecipientId;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use conversation_api::ConversationSurface;
use sha2::{Digest, Sha256};
use uuid::{Uuid, Variant, Version};

pub fn is_installation_id(input: &str) -> bool {
    Uuid::parse_str(input).is_ok_and(|uuid| {
        uuid.get_variant() == Variant::RFC4122
            && uuid.get_version() == Some(Version::Random)
            && uuid.to_string() == input
    })
}

/// A personal installation keeps its identity across connections and Space changes.
pub fn app_client_id(
    tenant_id: &str,
    user_id: &str,
    installation_id: &str,
) -> Result<String, ClientIdentityError> {
    if !is_installation_id(installation_id) {
        return Err(InvalidIdentifier);
    }
    derive("ac:", "app", tenant_id, user_id, installation_id)
}

/// An enrolled Space endpoint keeps its identity while its device key is unchanged.
/// Issuers validate the device's public key before supplying the fingerprint.
pub fn space_app_client_id(
    tenant_id: &str,
    space_id: &str,
    fingerprint: &str,
) -> Result<String, ClientIdentityError> {
    if !valid_id(fingerprint) {
        return Err(InvalidIdentifier);
    }
    derive("ac:", "space-app", tenant_id, space_id, fingerprint)
}

/// Supply the authoritative link ID, before encoding any management handle.
pub fn personal_messaging_client_id(
    tenant_id: &str,
    link_id: &str,
    recipient: &RecipientId,
) -> Result<String, ClientIdentityError> {
    messaging(tenant_id, link_id, recipient, false)
}

/// Supply the authoritative group binding ID. Rebinding creates a different object.
pub fn shared_messaging_client_id(
    tenant_id: &str,
    binding_id: &str,
    recipient: &RecipientId,
) -> Result<String, ClientIdentityError> {
    messaging(tenant_id, binding_id, recipient, true)
}

fn messaging(
    tenant: &str,
    subject: &str,
    recipient: &RecipientId,
    shared: bool,
) -> Result<String, ClientIdentityError> {
    let (kind, account, conversation, lane) = match recipient.messaging_surface() {
        Some(ConversationSurface::MessagingPersonal {
            account_id,
            conversation_id,
            lane_id,
            ..
        }) if !shared => ("personal", account_id, conversation_id, lane_id),
        Some(ConversationSurface::MessagingGroup {
            account_id,
            conversation_id,
            lane_id,
            ..
        }) if shared => ("shared", account_id, conversation_id, lane_id),
        _ => return Err(InvalidIdentifier),
    };
    if [Some(account), Some(conversation), lane]
        .iter()
        .flatten()
        .any(|s| s.chars().any(char::is_control))
    {
        return Err(InvalidIdentifier);
    }
    let base = recipient.messaging_base().ok_or(InvalidIdentifier)?;
    derive("mc:", kind, tenant, subject, base.as_str())
}

fn frame(
    kind: &str,
    tenant: &str,
    subject: &str,
    target: &str,
) -> Result<Vec<u8>, ClientIdentityError> {
    if !valid_id(tenant) || !valid_id(subject) {
        return Err(InvalidIdentifier);
    }
    let mut bytes = Vec::new();
    for part in ["meowlink/client-id/v1", kind, tenant, subject, target] {
        let length = u32::try_from(part.len()).map_err(|_| InvalidIdentifier)?;
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(part.as_bytes());
    }
    Ok(bytes)
}

fn derive(
    prefix: &str,
    kind: &str,
    tenant: &str,
    subject: &str,
    target: &str,
) -> Result<String, ClientIdentityError> {
    let digest = Sha256::digest(frame(kind, tenant, subject, target)?);
    Ok(format!("{prefix}{}", URL_SAFE_NO_PAD.encode(digest)))
}

fn valid_digest(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .is_some_and(|s| s.len() == 43 && URL_SAFE_NO_PAD.decode(s).is_ok())
}

/// Checks syntax only. Resolve the typed reference in the authenticated Space.
pub fn is_app_client_id(value: &str) -> bool {
    valid_digest(value, "ac:")
}

/// Checks syntax only. Delivery additionally requires a current binding.
pub fn is_messaging_client_id(value: &str) -> bool {
    valid_digest(value, "mc:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_uses_utf8_byte_lengths_and_exact_field_order() {
        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/client-object-id.conformance.json"
        ))
        .unwrap();
        for case in fixtures["valid"].as_array().unwrap() {
            let kind = case["kind"].as_str().unwrap();
            let target = case["target"].as_str().unwrap();
            let base = if matches!(kind, "app" | "space-app") {
                target.to_owned()
            } else {
                target.split(':').take(5).collect::<Vec<_>>().join(":")
            };
            let bytes = frame(
                kind,
                case["tenant"].as_str().unwrap(),
                case["subject"].as_str().unwrap(),
                &base,
            )
            .unwrap();
            let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(hex, case["frameHex"]);
        }
    }
}
