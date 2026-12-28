use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::ArtifactKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareArtifactUploadRequest {
    #[serde(default)]
    pub identity: crate::ArtifactIdentity,
    #[serde(default)]
    pub retention: crate::ArtifactRetention,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub creation_id: Option<String>,
    pub kind: ArtifactKind,
    pub mime_type: String,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub duration_millis: Option<u64>,
}

impl PrepareArtifactUploadRequest {
    pub fn validate(&self) -> Result<(), PrepareArtifactUploadValidationError> {
        self.policy()
            .validate_creation_id(self.creation_id.as_deref())
            .map_err(|_| invalid("invalid artifact creation ID"))?;
        validate_content_type(self.kind, &self.mime_type)?;
        crate::validate_size_bytes(self.size_bytes).map_err(invalid)?;
        validate_sha256(&self.sha256)?;
        crate::validate_duration_millis(self.kind, self.duration_millis).map_err(invalid)?;
        Ok(())
    }
}

pub(super) fn validate_content_type(
    kind: ArtifactKind,
    mime_type: &str,
) -> Result<(), PrepareArtifactUploadValidationError> {
    crate::validate_mime_type(mime_type)
        .map_err(|_| invalid("artifact upload MIME type is invalid"))?;
    match kind {
        ArtifactKind::Image if !mime_type.starts_with("image/") => {
            return Err(invalid("artifact upload image MIME type is invalid"));
        }
        ArtifactKind::Audio if !mime_type.starts_with("audio/") => {
            return Err(invalid("artifact upload audio MIME type is invalid"));
        }
        ArtifactKind::Video if !mime_type.starts_with("video/") => {
            return Err(invalid("artifact upload video MIME type is invalid"));
        }
        ArtifactKind::File if mime_type.starts_with("video/") => {
            return Err(invalid("video artifacts are not supported"));
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn validate_sha256(sha256: &str) -> Result<(), PrepareArtifactUploadValidationError> {
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(invalid(
            "artifact upload SHA-256 must be 64 lowercase hexadecimal characters",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareArtifactUploadResponse {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub host_identity: Option<crate::HostTlsIdentity>,
    pub upload_id: String,
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub expires_at_unix_ms: u64,
}

impl PrepareArtifactUploadResponse {
    pub fn validate(&self) -> Result<(), PrepareArtifactUploadValidationError> {
        if let Some(host_identity) = &self.host_identity {
            host_identity
                .validate()
                .map_err(|_| invalid("artifact upload hostIdentity is invalid"))?;
        }
        if self.upload_id.trim() != self.upload_id || self.upload_id.is_empty() {
            return Err(invalid("artifact upload id is invalid"));
        }
        if !(self.url.starts_with("http://") || self.url.starts_with("https://")) {
            return Err(invalid("artifact upload URL must use HTTP or HTTPS"));
        }
        if !(1..=crate::MAX_SAFE_INTEGER).contains(&self.expires_at_unix_ms) {
            return Err(invalid("artifact upload expiration is invalid"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareArtifactUploadValidationError(&'static str);

impl fmt::Display for PrepareArtifactUploadValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for PrepareArtifactUploadValidationError {}

pub(super) fn invalid(message: &'static str) -> PrepareArtifactUploadValidationError {
    PrepareArtifactUploadValidationError(message)
}

impl PrepareArtifactUploadRequest {
    pub const fn policy(&self) -> crate::ArtifactPolicy {
        crate::ArtifactPolicy::new(self.identity, self.retention)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_upload_metadata() {
        let request = PrepareArtifactUploadRequest {
            identity: crate::ArtifactPolicy::AUTO_STD.identity,

            retention: crate::ArtifactPolicy::AUTO_STD.retention,
            creation_id: None,
            kind: ArtifactKind::Audio,
            mime_type: "audio/ogg".to_string(),
            size_bytes: 42,
            sha256: "a".repeat(64),
            duration_millis: Some(1_500),
        };
        assert!(request.validate().is_ok());
    }

    #[test]
    fn rejects_malformed_hashes_and_kind_mismatch() {
        let mut request = PrepareArtifactUploadRequest {
            identity: crate::ArtifactPolicy::AUTO_STD.identity,

            retention: crate::ArtifactPolicy::AUTO_STD.retention,
            creation_id: None,
            kind: ArtifactKind::Audio,
            mime_type: "image/png".to_string(),
            size_bytes: 42,
            sha256: "A".repeat(64),
            duration_millis: Some(1_500),
        };
        assert!(request.validate().is_err());
        request.mime_type = "audio/ogg".to_string();
        assert!(request.validate().is_err());
    }

    #[test]
    fn validates_upload_response_host_identity() {
        let valid = PrepareArtifactUploadResponse {
            host_identity: Some(crate::HostTlsIdentity {
                host_id: "host-1".to_string(),
                public_key: crate::HostTlsPublicKey {
                    x: "axfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpY".to_string(),
                    y: "T-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU".to_string(),
                },
            }),
            upload_id: "upload-1".to_string(),
            url: "https://127.0.0.1:3210/artifact/v1/upload/grant".to_string(),
            headers: BTreeMap::new(),
            expires_at_unix_ms: 1_700_000_000_000,
        };
        assert!(valid.validate().is_ok());

        let mut off_curve = valid.clone();
        off_curve.host_identity = Some(crate::HostTlsIdentity {
            host_id: "host-1".to_string(),
            public_key: crate::HostTlsPublicKey {
                x: "A".repeat(43),
                y: "A".repeat(43),
            },
        });
        assert!(off_curve.validate().is_err());

        let mut blank_host_id = valid;
        blank_host_id.host_identity.as_mut().unwrap().host_id = " ".to_string();
        assert!(blank_host_id.validate().is_err());
    }
}
