//! Media values refer only to canonical, Space-owned v4 artifacts (stored or proxy).
use crate::{
    ArtifactKind, ArtifactReference, ArtifactReferenceError, ProxyArtifactReference,
    StoredArtifactReference,
};
use serde::{Deserialize, Serialize};

object_message! {
pub struct MediaReference {
    pub uri: ArtifactUri,
}
}

object_message! {
/// Media value restricted at compile and deserialization time to canonical v4 stored (`std` or
/// `tmp`) artifacts. Preserves the exact `{"uri": "..."}` wire shape.
pub struct StoredMediaReference {
    pub uri: StoredArtifactUri,
}
}

impl StoredMediaReference {
    pub fn reference(
        &self,
        kind: ArtifactKind,
    ) -> Result<StoredArtifactReference, ArtifactReferenceError> {
        let reference = self.uri.reference();
        if reference.metadata().kind() != kind {
            return Err(super::invalid(
                "media artifact kind does not match the field type",
            ));
        }
        Ok(reference)
    }

    pub fn validate(
        &self,
        tenant: &str,
        space: &str,
        kind: ArtifactKind,
    ) -> Result<StoredArtifactReference, ArtifactReferenceError> {
        let reference = self.reference(kind)?;
        reference.ensure_space(tenant, space)?;
        Ok(reference)
    }
}

impl MediaReference {
    pub fn reference(
        &self,
        kind: ArtifactKind,
    ) -> Result<ArtifactReference, ArtifactReferenceError> {
        let reference = ArtifactReference::parse(&self.uri)?;
        if reference.kind() != kind {
            return Err(super::invalid(
                "media artifact kind does not match the field type",
            ));
        }
        Ok(reference)
    }

    pub fn validate(
        &self,
        tenant: &str,
        space: &str,
        kind: ArtifactKind,
    ) -> Result<ArtifactReference, ArtifactReferenceError> {
        let reference = self.reference(kind)?;
        reference.ensure_space(tenant, space)?;
        Ok(reference)
    }

    /// Validate that this media reference points strictly to a stored (`std` or `tmp`) artifact
    /// belonging to `(tenant, space)` with the expected kind.
    pub fn validate_stored(
        &self,
        tenant: &str,
        space: &str,
        kind: ArtifactKind,
    ) -> Result<StoredArtifactReference, ArtifactReferenceError> {
        let reference = self.validate(tenant, space, kind)?;
        reference.into_stored()
    }
}

/// Explicit import of a finite HTTP resource into storage. Space comes from authenticated context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportArtifactRequest {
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
    pub source_url: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub mime_type: Option<String>,
}

impl ImportArtifactRequest {
    /// Validate caller metadata before any source lookup. HTTP response MIME
    /// headers are normalized separately by the importer when no override is given.
    pub fn validate(&self) -> Result<(), ArtifactReferenceError> {
        self.policy()
            .validate_creation_id(self.creation_id.as_deref())?;
        if self.kind == ArtifactKind::Video {
            return Err(crate::invalid("video artifact imports are not supported"));
        }
        if let Some(mime) = &self.mime_type {
            crate::validate_mime_type(mime)?;
            match self.kind {
                ArtifactKind::Image if !mime.starts_with("image/") => {
                    return Err(crate::invalid("image artifact MIME type is invalid"));
                }
                ArtifactKind::Audio if !mime.starts_with("audio/") => {
                    return Err(crate::invalid("audio artifact MIME type is invalid"));
                }
                ArtifactKind::File if mime.starts_with("video/") => {
                    return Err(crate::invalid("video artifacts are not supported"));
                }
                _ => {}
            }
        }
        Ok(())
    }

    #[must_use]
    pub const fn policy(&self) -> crate::ArtifactPolicy {
        crate::ArtifactPolicy::new(self.identity, self.retention)
    }
}

/// A canonical v4 artifact URI (either stored or proxy). Construction and deserialization reject
/// non-v4 or non-canonical sources.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ArtifactUri(String);

impl ArtifactUri {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn reference(&self) -> ArtifactReference {
        ArtifactReference::parse(&self.0).expect("ArtifactUri was validated at construction")
    }

    #[must_use]
    pub fn as_stored(&self) -> Option<StoredArtifactReference> {
        self.reference().into_stored().ok()
    }

    #[must_use]
    pub fn as_proxy(&self) -> Option<ProxyArtifactReference> {
        self.reference().into_proxy().ok()
    }
}

impl std::str::FromStr for ArtifactUri {
    type Err = ArtifactReferenceError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let reference = ArtifactReference::parse(value)?;
        Ok(Self(reference.uri()?))
    }
}

impl TryFrom<String> for ArtifactUri {
    type Error = ArtifactReferenceError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<ArtifactUri> for String {
    fn from(value: ArtifactUri) -> String {
        value.0
    }
}

impl From<StoredArtifactUri> for ArtifactUri {
    fn from(value: StoredArtifactUri) -> Self {
        Self(value.0)
    }
}

impl std::ops::Deref for ArtifactUri {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for ArtifactUri {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for ArtifactUri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A canonical v4 stored (`std` or `tmp`) artifact URI. Construction and deserialization reject
/// `proxy` references as well as non-v4 URIs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct StoredArtifactUri(String);

impl StoredArtifactUri {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn reference(&self) -> StoredArtifactReference {
        StoredArtifactReference::parse(&self.0)
            .expect("StoredArtifactUri was validated at construction")
    }
}

impl std::str::FromStr for StoredArtifactUri {
    type Err = ArtifactReferenceError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let reference = StoredArtifactReference::parse(value)?;
        Ok(Self(reference.uri()?))
    }
}

impl TryFrom<String> for StoredArtifactUri {
    type Error = ArtifactReferenceError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl TryFrom<ArtifactUri> for StoredArtifactUri {
    type Error = ArtifactReferenceError;
    fn try_from(value: ArtifactUri) -> Result<Self, Self::Error> {
        value.0.parse()
    }
}

impl From<StoredArtifactUri> for String {
    fn from(value: StoredArtifactUri) -> String {
        value.0
    }
}

impl std::ops::Deref for StoredArtifactUri {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for StoredArtifactUri {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for StoredArtifactUri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArtifactProxyPolicy, ProxyArtifactMetadata};

    #[test]
    fn media_rejects_legacy_fields_and_wrong_space_or_kind_and_accepts_proxy() {
        for value in [
            serde_json::json!({"url":"https://example.com/a"}),
            serde_json::json!({"uri":"x","base64":"eA=="}),
            serde_json::json!({"uri":"x","mimeType":"image/png"}),
            serde_json::json!({"uri":"x","createdAt":1}),
        ] {
            assert!(serde_json::from_value::<MediaReference>(value).is_err());
        }
        let reference = StoredArtifactReference::new(
            "tenant",
            "space",
            "a".repeat(64),
            crate::ArtifactMetadata::audio("audio/mpeg", 10, None).unwrap(),
        )
        .unwrap();
        let media = MediaReference {
            uri: reference.uri().unwrap().parse().unwrap(),
        };
        assert!(media
            .validate("tenant", "space", ArtifactKind::Audio)
            .is_ok());
        assert!(media
            .validate_stored("tenant", "space", ArtifactKind::Audio)
            .is_ok());
        assert!(media
            .validate("tenant", "other", ArtifactKind::Audio)
            .is_err());
        assert!(media
            .validate("tenant", "space", ArtifactKind::Image)
            .is_err());
        assert!(serde_json::from_value::<MediaReference>(serde_json::json!({
            "uri": "https://example.com/a"
        }))
        .is_err());

        let proxy_ref = ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Direct,
            crate::encode_proxy_token([0x01; 16]),
            crate::encode_proxy_token([0x02; 16]),
            ProxyArtifactMetadata::video("video/mp4", None, Some((1920, 1080)), None).unwrap(),
        )
        .unwrap();
        let proxy_uri = proxy_ref.uri().unwrap();
        let proxy_media = MediaReference {
            uri: proxy_uri.parse().unwrap(),
        };
        assert!(proxy_media
            .validate("tenant", "space", ArtifactKind::Video)
            .is_ok());
        assert!(proxy_media
            .validate_stored("tenant", "space", ArtifactKind::Video)
            .is_err());
        assert!(proxy_uri.parse::<StoredArtifactUri>().is_err());
    }
}
