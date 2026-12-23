//! Stable, storage-independent unified Artifact v5 references shared across MeowLink and MeowCore.
//!
//! Version 5 unifies stored (`std`, `tmp`) and zero-storage real-time proxy (`proxy/direct`,
//! `proxy/inline`) references under `meowlink://artifact/v5/...`, while separating stored and proxy
//! references into distinct Rust types so storage operations (`put`, `upload`, `delete`, and
//! stored-only consumers) reject proxy URIs at compile time.

use std::fmt;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[macro_use]
mod object_message;

mod batch;
pub use batch::*;
mod media;
mod policy;
mod proxy;
mod put;
mod resolve;
mod session;
mod stream_upload;
mod upload;

pub use media::{
    ArtifactUri, ImportArtifactRequest, MediaReference, StoredArtifactUri, StoredMediaReference,
};
pub use policy::{
    ArtifactIdentity, ArtifactPolicy, ArtifactProxyPolicy, ArtifactRetention,
    MAX_PROXY_INLINE_BYTES,
};
pub use proxy::{
    RegisterArtifactProxyRequest, RegisterArtifactProxyResponse,
    RegisterArtifactProxyValidationError,
};
pub use put::{PutArtifactRequest, PutArtifactResponse, PutArtifactValidationError};
pub use resolve::{
    ArtifactDelivery, ArtifactDeliveryOptions, ArtifactDeliveryRoute, ArtifactDeliveryTransport,
    ArtifactHttpsRoute, ArtifactNativeRoute, ArtifactSessionAccess, ResolveArtifactRequest,
    ResolveArtifactResponse, ResolveArtifactResponseError, StoredResolveArtifactResponse,
};
pub use session::{
    ArtifactSessionSignalAction, CloseArtifactSessionRequest, CloseArtifactSessionResponse,
    RenewArtifactSessionRequest, RenewArtifactSessionResponse, SessionContractValidationError,
    SignalArtifactSessionRequest, SignalArtifactSessionResponse, MAX_SESSION_SIGNAL_CANDIDATES,
    MAX_SESSION_SIGNAL_CANDIDATE_BYTES,
};
pub use stream_upload::{
    ArtifactUploadReceipt, CancelArtifactUploadRequest, CancelArtifactUploadResponse,
    CompleteArtifactUploadRequest, CompleteArtifactUploadResponse, StartArtifactUploadRequest,
    StartArtifactUploadResponse,
};
pub use upload::{
    PrepareArtifactUploadRequest, PrepareArtifactUploadResponse,
    PrepareArtifactUploadValidationError,
};

/// Prefix of the unified version 5 artifact URI format.
pub const ARTIFACT_URL_PREFIX: &str = "meowlink://artifact/v5/";
const MAX_URI_LENGTH: usize = 2_048;
const MAX_SEGMENT_LENGTH: usize = 256;
const MAX_MIME_LENGTH: usize = 255;
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
const MAX_DIMENSION: u32 = i32::MAX as u32;
/// Exact character length of canonical unpadded base64url(128 random bits).
pub const PROXY_TOKEN_LEN: usize = 22;

/// Logical media kind encoded in an artifact reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ArtifactKind {
    Image,
    Audio,
    Video,
    File,
}

impl ArtifactKind {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Image => "i",
            Self::Audio => "a",
            Self::Video => "v",
            Self::File => "f",
        }
    }

    pub fn from_code(value: &str) -> Result<Self, ArtifactReferenceError> {
        match value {
            "i" => Ok(Self::Image),
            "a" => Ok(Self::Audio),
            "v" => Ok(Self::Video),
            "f" => Ok(Self::File),
            _ => Err(invalid("unsupported artifact kind")),
        }
    }
}

/// Immutable metadata encoded into a stored (`std` or `tmp`) artifact URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactMetadata {
    kind: ArtifactKind,
    mime_type: String,
    size_bytes: u64,
    width: Option<u32>,
    height: Option<u32>,
    duration_millis: Option<u64>,
}

impl ArtifactMetadata {
    pub fn image(
        mime_type: impl Into<String>,
        size_bytes: usize,
        width: u32,
        height: u32,
    ) -> Result<Self, ArtifactReferenceError> {
        Self::build(
            ArtifactKind::Image,
            mime_type,
            size_bytes as u64,
            Some(width),
            Some(height),
            None,
        )
    }

    pub fn audio(
        mime_type: impl Into<String>,
        size_bytes: usize,
        duration_millis: Option<u64>,
    ) -> Result<Self, ArtifactReferenceError> {
        Self::build(
            ArtifactKind::Audio,
            mime_type,
            size_bytes as u64,
            None,
            None,
            duration_millis,
        )
    }

    pub fn file(
        mime_type: impl Into<String>,
        size_bytes: usize,
    ) -> Result<Self, ArtifactReferenceError> {
        Self::build(
            ArtifactKind::File,
            mime_type,
            size_bytes as u64,
            None,
            None,
            None,
        )
    }

    pub fn video(
        mime_type: impl Into<String>,
        size_bytes: usize,
        width: u32,
        height: u32,
        duration_millis: Option<u64>,
    ) -> Result<Self, ArtifactReferenceError> {
        Self::build(
            ArtifactKind::Video,
            mime_type,
            size_bytes as u64,
            Some(width),
            Some(height),
            duration_millis,
        )
    }

    fn build(
        kind: ArtifactKind,
        mime_type: impl Into<String>,
        size_bytes: u64,
        width: Option<u32>,
        height: Option<u32>,
        duration_millis: Option<u64>,
    ) -> Result<Self, ArtifactReferenceError> {
        let metadata = Self {
            kind,
            mime_type: mime_type.into(),
            size_bytes,
            width,
            height,
            duration_millis,
        };
        metadata.validate()?;
        Ok(metadata)
    }

    #[must_use]
    pub const fn kind(&self) -> ArtifactKind {
        self.kind
    }

    #[must_use]
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }

    #[must_use]
    pub const fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    #[must_use]
    pub const fn width(&self) -> Option<u32> {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> Option<u32> {
        self.height
    }

    #[must_use]
    pub const fn duration_millis(&self) -> Option<u64> {
        self.duration_millis
    }

    fn validate(&self) -> Result<(), ArtifactReferenceError> {
        validate_mime_type(&self.mime_type)?;
        validate_size_bytes(self.size_bytes).map_err(invalid)?;
        validate_duration_millis(self.kind, self.duration_millis).map_err(invalid)?;
        validate_kind_mime_and_dimensions(self.kind, &self.mime_type, self.width, self.height, true)
    }
}

/// Immutable metadata encoded into a zero-storage `proxy` artifact URI.
///
/// Uses the exact same canonical JSON key order (`k, m, s, w, h, d`) as stored metadata,
/// except `s` is optional for `proxy/direct` (e.g. live or real-time transcoded streams) and
/// `w`/`h` are optional as a pair for `IMAGE`/`VIDEO` proxy resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyArtifactMetadata {
    kind: ArtifactKind,
    mime_type: String,
    size_bytes: Option<u64>,
    width: Option<u32>,
    height: Option<u32>,
    duration_millis: Option<u64>,
    bounded: Option<BoundedRead>,
}

/// Recognized subtitle and streaming segment-manifest MIME types that must always use
/// `proxy/direct` (never `proxy/inline`), alongside all `VIDEO` artifacts.
pub const DIRECT_ONLY_PROXY_MIME_TYPES: &[&str] = &[
    // Subtitles / timed text tracks
    "text/vtt",
    "text/x-webvtt",
    "text/srt",
    "application/x-subrip",
    "text/x-ssa",
    "text/x-ass",
    "application/ttml+xml",
    "application/smil+xml",
    // Streaming segment manifests / playlists / fMP4 containers
    "application/vnd.apple.mpegurl",
    "application/x-mpegurl",
    "audio/mpegurl",
    "audio/x-mpegurl",
    "application/dash+xml",
    "application/vnd.ms-sstr+xml",
    "application/f4m+xml",
    "application/mp4",
    "application/x-mpegts",
];

/// Returns `true` when `(kind, mime_type)` is classified as video, subtitle, or segment-manifest
/// media that MUST remain `proxy/direct` (never eligible for `proxy/inline` cloud fallback).
#[must_use]
pub fn is_direct_only_proxy_mime(kind: ArtifactKind, mime_type: &str) -> bool {
    kind == ArtifactKind::Video
        || mime_type.starts_with("video/")
        || DIRECT_ONLY_PROXY_MIME_TYPES.contains(&mime_type)
}

impl ProxyArtifactMetadata {
    pub fn new(
        kind: ArtifactKind,
        mime_type: impl Into<String>,
        size_bytes: Option<u64>,
        width: Option<u32>,
        height: Option<u32>,
        duration_millis: Option<u64>,
    ) -> Result<Self, ArtifactReferenceError> {
        let metadata = Self {
            kind,
            mime_type: mime_type.into(),
            size_bytes,
            width,
            height,
            duration_millis,
            bounded: None,
        };
        metadata.validate()?;
        Ok(metadata)
    }

    pub fn image(
        mime_type: impl Into<String>,
        size_bytes: Option<u64>,
        dimensions: Option<(u32, u32)>,
    ) -> Result<Self, ArtifactReferenceError> {
        let (width, height) = dimensions.map_or((None, None), |(w, h)| (Some(w), Some(h)));
        Self::new(
            ArtifactKind::Image,
            mime_type,
            size_bytes,
            width,
            height,
            None,
        )
    }

    pub fn audio(
        mime_type: impl Into<String>,
        size_bytes: Option<u64>,
        duration_millis: Option<u64>,
    ) -> Result<Self, ArtifactReferenceError> {
        Self::new(
            ArtifactKind::Audio,
            mime_type,
            size_bytes,
            None,
            None,
            duration_millis,
        )
    }

    pub fn video(
        mime_type: impl Into<String>,
        size_bytes: Option<u64>,
        dimensions: Option<(u32, u32)>,
        duration_millis: Option<u64>,
    ) -> Result<Self, ArtifactReferenceError> {
        let (width, height) = dimensions.map_or((None, None), |(w, h)| (Some(w), Some(h)));
        Self::new(
            ArtifactKind::Video,
            mime_type,
            size_bytes,
            width,
            height,
            duration_millis,
        )
    }

    pub fn file(
        mime_type: impl Into<String>,
        size_bytes: Option<u64>,
    ) -> Result<Self, ArtifactReferenceError> {
        Self::new(ArtifactKind::File, mime_type, size_bytes, None, None, None)
    }

    #[must_use]
    pub const fn kind(&self) -> ArtifactKind {
        self.kind
    }

    #[must_use]
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }

    #[must_use]
    pub const fn size_bytes(&self) -> Option<u64> {
        self.size_bytes
    }

    #[must_use]
    pub const fn width(&self) -> Option<u32> {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> Option<u32> {
        self.height
    }

    #[must_use]
    pub const fn duration_millis(&self) -> Option<u64> {
        self.duration_millis
    }

    pub fn with_bounded_read(
        mut self,
        bounds: BoundedRead,
    ) -> Result<Self, ArtifactReferenceError> {
        self.bounded = Some(bounds);
        self.validate()?;
        Ok(self)
    }

    pub fn bounded_read(&self) -> Option<&BoundedRead> {
        self.bounded.as_ref()
    }

    fn validate(&self) -> Result<(), ArtifactReferenceError> {
        validate_mime_type(&self.mime_type)?;
        if let Some(bounds) = &self.bounded {
            bounds.check(self)?;
        }
        if let Some(size) = self.size_bytes {
            validate_size_bytes(size).map_err(invalid)?;
        }
        validate_duration_millis(self.kind, self.duration_millis).map_err(invalid)?;
        validate_kind_mime_and_dimensions(
            self.kind,
            &self.mime_type,
            self.width,
            self.height,
            false,
        )
    }

    pub fn validate_for_policy(
        &self,
        policy: ArtifactProxyPolicy,
    ) -> Result<(), ArtifactReferenceError> {
        self.validate()?;
        if policy == ArtifactProxyPolicy::Inline {
            if self.bounded.is_some() {
                return Err(invalid("bounded reads require direct transport"));
            }
            if is_direct_only_proxy_mime(self.kind, &self.mime_type) {
                return Err(invalid(
                    "video, subtitle, and segment-manifest artifacts cannot use inline proxy policy",
                ));
            }
            match self.size_bytes {
                Some(size) if size <= MAX_PROXY_INLINE_BYTES => {}
                Some(_) => {
                    return Err(invalid(
                        "inline proxy artifact exceeds the 1 MiB finite size limit",
                    ));
                }
                None => {
                    return Err(invalid(
                        "inline proxy artifacts require a known finite size",
                    ));
                }
            }
        }
        Ok(())
    }
}

fn validate_kind_mime_and_dimensions(
    kind: ArtifactKind,
    mime_type: &str,
    width: Option<u32>,
    height: Option<u32>,
    require_visual_dimensions: bool,
) -> Result<(), ArtifactReferenceError> {
    let valid_dim = |value: u32| value > 0 && value <= MAX_DIMENSION;
    match kind {
        ArtifactKind::Image => {
            if !mime_type.starts_with("image/") {
                return Err(invalid("image artifact MIME type is invalid"));
            }
            match (width, height) {
                (Some(w), Some(h)) if valid_dim(w) && valid_dim(h) => {}
                (None, None) if !require_visual_dimensions => {}
                _ => return Err(invalid("image artifact metadata is invalid")),
            }
        }
        ArtifactKind::Audio => {
            if !mime_type.starts_with("audio/") {
                return Err(invalid("audio artifact MIME type is invalid"));
            }
            if width.is_some() || height.is_some() {
                return Err(invalid("audio artifact metadata is invalid"));
            }
        }
        ArtifactKind::Video => {
            if !mime_type.starts_with("video/") {
                return Err(invalid("video artifact metadata is invalid"));
            }
            match (width, height) {
                (Some(w), Some(h)) if valid_dim(w) && valid_dim(h) => {}
                (None, None) if !require_visual_dimensions => {}
                _ => return Err(invalid("video artifact metadata is invalid")),
            }
        }
        ArtifactKind::File => {
            if mime_type.starts_with("video/") {
                return Err(invalid("video artifacts are not supported"));
            }
            if width.is_some() || height.is_some() {
                return Err(invalid("file artifact metadata is invalid"));
            }
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawArtifactMetadata {
    k: String,
    m: String,
    s: u64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    w: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    h: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    d: Option<u64>,
}

impl Serialize for ArtifactMetadata {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        RawArtifactMetadata {
            k: self.kind.code().to_string(),
            m: self.mime_type.clone(),
            s: self.size_bytes,
            w: self.width,
            h: self.height,
            d: self.duration_millis,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ArtifactMetadata {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawArtifactMetadata::deserialize(deserializer)?;
        let metadata = Self {
            kind: ArtifactKind::from_code(&raw.k).map_err(serde::de::Error::custom)?,
            mime_type: raw.m,
            size_bytes: raw.s,
            width: raw.w,
            height: raw.h,
            duration_millis: raw.d,
        };
        metadata.validate().map_err(serde::de::Error::custom)?;
        Ok(metadata)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProxyArtifactMetadata {
    k: String,
    m: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    s: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    w: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    h: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    d: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    b: Option<BoundedRead>,
}

impl Serialize for ProxyArtifactMetadata {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        RawProxyArtifactMetadata {
            k: self.kind.code().to_string(),
            m: self.mime_type.clone(),
            s: self.size_bytes,
            w: self.width,
            h: self.height,
            d: self.duration_millis,
            b: self.bounded.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ProxyArtifactMetadata {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawProxyArtifactMetadata::deserialize(deserializer)?;
        let metadata = Self {
            kind: ArtifactKind::from_code(&raw.k).map_err(serde::de::Error::custom)?,
            mime_type: raw.m,
            size_bytes: raw.s,
            width: raw.w,
            height: raw.h,
            duration_millis: raw.d,
            bounded: raw.b,
        };
        metadata.validate().map_err(serde::de::Error::custom)?;
        Ok(metadata)
    }
}

/// Canonical, Space-owned, content-addressed stored artifact identity (`std` or `tmp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredArtifactReference {
    tenant_id: String,
    space_id: String,
    sha256: String,
    policy: ArtifactPolicy,
    creation_id: Option<String>,
    metadata: ArtifactMetadata,
}

impl StoredArtifactReference {
    pub fn new(
        tenant_id: impl Into<String>,
        space_id: impl Into<String>,
        sha256: impl Into<String>,
        metadata: ArtifactMetadata,
    ) -> Result<Self, ArtifactReferenceError> {
        Self::with_policy(
            tenant_id,
            space_id,
            sha256,
            metadata,
            ArtifactPolicy::AUTO_STD,
            None,
        )
    }

    pub fn with_policy(
        tenant_id: impl Into<String>,
        space_id: impl Into<String>,
        sha256: impl Into<String>,
        metadata: ArtifactMetadata,
        policy: ArtifactPolicy,
        creation_id: Option<String>,
    ) -> Result<Self, ArtifactReferenceError> {
        let reference = Self {
            policy,
            creation_id,
            tenant_id: tenant_id.into(),
            space_id: space_id.into(),
            sha256: sha256.into(),
            metadata,
        };
        reference.validate()?;
        Ok(reference)
    }

    pub fn parse(value: &str) -> Result<Self, ArtifactReferenceError> {
        match ArtifactReference::parse(value)? {
            ArtifactReference::Stored(stored) => Ok(stored),
            ArtifactReference::Proxy(_) => Err(invalid("expected a stored artifact URI")),
        }
    }

    pub fn uri(&self) -> Result<String, ArtifactReferenceError> {
        self.validate()?;
        let metadata = serde_json::to_vec(&self.metadata)
            .map_err(|_| invalid("artifact metadata cannot be encoded"))?;
        Ok(format!(
            "{ARTIFACT_URL_PREFIX}{}/{}/{}/{}/{}/{}/{}",
            self.tenant_id,
            self.space_id,
            self.policy.retention.code(),
            self.policy.identity.code(),
            self.resource_id(),
            self.sha256,
            URL_SAFE_NO_PAD.encode(metadata)
        ))
    }

    #[must_use]
    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    #[must_use]
    pub fn space_id(&self) -> &str {
        &self.space_id
    }

    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    #[must_use]
    pub const fn metadata(&self) -> &ArtifactMetadata {
        &self.metadata
    }

    #[must_use]
    pub const fn policy(&self) -> ArtifactPolicy {
        self.policy
    }

    #[must_use]
    pub fn resource_id(&self) -> &str {
        self.creation_id.as_deref().unwrap_or(&self.sha256)
    }

    #[must_use]
    pub fn creation_id(&self) -> Option<&str> {
        self.creation_id.as_deref()
    }

    pub fn ensure_space(
        &self,
        tenant_id: &str,
        space_id: &str,
    ) -> Result<(), ArtifactReferenceError> {
        if self.tenant_id != tenant_id || self.space_id != space_id {
            return Err(ArtifactReferenceError::new(
                ArtifactReferenceErrorKind::SpaceMismatch,
                "artifact does not belong to the current space",
            ));
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), ArtifactReferenceError> {
        self.policy
            .validate_creation_id(self.creation_id.as_deref())?;
        validate_segment(&self.tenant_id, "tenant")?;
        validate_segment(&self.space_id, "space")?;
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Err(invalid("artifact sha256 is invalid"));
        }
        self.metadata.validate()
    }
}

/// Canonical, Space-owned, zero-storage real-time proxy artifact identity (`proxy/direct` or
/// `proxy/inline`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyArtifactReference {
    tenant_id: String,
    space_id: String,
    proxy_policy: ArtifactProxyPolicy,
    resource_id: String,
    revision: String,
    metadata: ProxyArtifactMetadata,
}

impl ProxyArtifactReference {
    pub fn new(
        tenant_id: impl Into<String>,
        space_id: impl Into<String>,
        proxy_policy: ArtifactProxyPolicy,
        resource_id: impl Into<String>,
        revision: impl Into<String>,
        metadata: ProxyArtifactMetadata,
    ) -> Result<Self, ArtifactReferenceError> {
        let reference = Self {
            tenant_id: tenant_id.into(),
            space_id: space_id.into(),
            proxy_policy,
            resource_id: resource_id.into(),
            revision: revision.into(),
            metadata,
        };
        reference.validate()?;
        Ok(reference)
    }

    pub fn parse(value: &str) -> Result<Self, ArtifactReferenceError> {
        match ArtifactReference::parse(value)? {
            ArtifactReference::Proxy(proxy) => Ok(proxy),
            ArtifactReference::Stored(_) => Err(invalid("expected a proxy artifact URI")),
        }
    }

    pub fn uri(&self) -> Result<String, ArtifactReferenceError> {
        self.validate()?;
        let metadata = serde_json::to_vec(&self.metadata)
            .map_err(|_| invalid("artifact metadata cannot be encoded"))?;
        Ok(format!(
            "{ARTIFACT_URL_PREFIX}{}/{}/proxy/{}/{}/{}/{}",
            self.tenant_id,
            self.space_id,
            self.proxy_policy.code(),
            self.resource_id,
            self.revision,
            URL_SAFE_NO_PAD.encode(metadata)
        ))
    }

    #[must_use]
    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    #[must_use]
    pub fn space_id(&self) -> &str {
        &self.space_id
    }

    #[must_use]
    pub const fn proxy_policy(&self) -> ArtifactProxyPolicy {
        self.proxy_policy
    }

    #[must_use]
    pub fn resource_id(&self) -> &str {
        &self.resource_id
    }

    #[must_use]
    pub fn revision(&self) -> &str {
        &self.revision
    }

    #[must_use]
    pub const fn metadata(&self) -> &ProxyArtifactMetadata {
        &self.metadata
    }

    pub fn ensure_space(
        &self,
        tenant_id: &str,
        space_id: &str,
    ) -> Result<(), ArtifactReferenceError> {
        if self.tenant_id != tenant_id || self.space_id != space_id {
            return Err(ArtifactReferenceError::new(
                ArtifactReferenceErrorKind::SpaceMismatch,
                "artifact does not belong to the current space",
            ));
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), ArtifactReferenceError> {
        validate_segment(&self.tenant_id, "tenant")?;
        validate_segment(&self.space_id, "space")?;
        validate_proxy_token(&self.resource_id, "proxy resource ID")?;
        validate_proxy_token(&self.revision, "proxy revision")?;
        self.metadata.validate_for_policy(self.proxy_policy)
    }
}

/// Unified v5 Artifact reference separating content-addressed stored artifacts from zero-storage
/// real-time proxy artifacts at the type level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactReference {
    Stored(StoredArtifactReference),
    Proxy(ProxyArtifactReference),
}

impl From<StoredArtifactReference> for ArtifactReference {
    fn from(value: StoredArtifactReference) -> Self {
        Self::Stored(value)
    }
}

impl From<ProxyArtifactReference> for ArtifactReference {
    fn from(value: ProxyArtifactReference) -> Self {
        Self::Proxy(value)
    }
}

impl ArtifactReference {
    pub fn stored(
        tenant_id: impl Into<String>,
        space_id: impl Into<String>,
        sha256: impl Into<String>,
        metadata: ArtifactMetadata,
    ) -> Result<Self, ArtifactReferenceError> {
        Ok(Self::Stored(StoredArtifactReference::new(
            tenant_id, space_id, sha256, metadata,
        )?))
    }

    pub fn stored_with_policy(
        tenant_id: impl Into<String>,
        space_id: impl Into<String>,
        sha256: impl Into<String>,
        metadata: ArtifactMetadata,
        policy: ArtifactPolicy,
        creation_id: Option<String>,
    ) -> Result<Self, ArtifactReferenceError> {
        Ok(Self::Stored(StoredArtifactReference::with_policy(
            tenant_id,
            space_id,
            sha256,
            metadata,
            policy,
            creation_id,
        )?))
    }

    pub fn proxy(
        tenant_id: impl Into<String>,
        space_id: impl Into<String>,
        proxy_policy: ArtifactProxyPolicy,
        resource_id: impl Into<String>,
        revision: impl Into<String>,
        metadata: ProxyArtifactMetadata,
    ) -> Result<Self, ArtifactReferenceError> {
        Ok(Self::Proxy(ProxyArtifactReference::new(
            tenant_id,
            space_id,
            proxy_policy,
            resource_id,
            revision,
            metadata,
        )?))
    }

    pub fn parse(value: &str) -> Result<Self, ArtifactReferenceError> {
        if value.len() > MAX_URI_LENGTH {
            return Err(invalid("artifact URI is too long"));
        }
        let path = value
            .strip_prefix(ARTIFACT_URL_PREFIX)
            .ok_or_else(|| invalid("unsupported artifact URI"))?;
        let segments = path.split('/').collect::<Vec<_>>();
        if segments.len() != 7 {
            return Err(invalid(
                "artifact URI must contain tenant, space, mode, policy/identity, resource ID, digest/revision, and metadata",
            ));
        }
        let metadata_bytes = URL_SAFE_NO_PAD
            .decode(segments[6])
            .map_err(|_| invalid("artifact metadata is not valid base64url"))?;

        let reference = match segments[2] {
            "std" | "tmp" => {
                let metadata: ArtifactMetadata = serde_json::from_slice(&metadata_bytes)
                    .map_err(|_| invalid("artifact metadata is invalid"))?;
                let policy = ArtifactPolicy::new(
                    ArtifactIdentity::from_code(segments[3])?,
                    ArtifactRetention::from_code(segments[2])?,
                );
                let creation_id = if policy.identity == ArtifactIdentity::Man {
                    Some(segments[4].to_owned())
                } else {
                    if segments[4] != segments[5] {
                        return Err(invalid("artifact resource ID must equal its digest"));
                    }
                    None
                };
                Self::Stored(StoredArtifactReference::with_policy(
                    segments[0],
                    segments[1],
                    segments[5],
                    metadata,
                    policy,
                    creation_id,
                )?)
            }
            "proxy" => {
                let metadata: ProxyArtifactMetadata = serde_json::from_slice(&metadata_bytes)
                    .map_err(|_| invalid("artifact metadata is invalid"))?;
                let proxy_policy = ArtifactProxyPolicy::from_code(segments[3])?;
                Self::Proxy(ProxyArtifactReference::new(
                    segments[0],
                    segments[1],
                    proxy_policy,
                    segments[4],
                    segments[5],
                    metadata,
                )?)
            }
            _ => return Err(invalid("unsupported artifact mode")),
        };

        if reference.uri()? != value {
            return Err(invalid("artifact URI is not canonical"));
        }
        Ok(reference)
    }

    pub fn parse_stored(value: &str) -> Result<StoredArtifactReference, ArtifactReferenceError> {
        StoredArtifactReference::parse(value)
    }

    pub fn parse_proxy(value: &str) -> Result<ProxyArtifactReference, ArtifactReferenceError> {
        ProxyArtifactReference::parse(value)
    }

    pub fn uri(&self) -> Result<String, ArtifactReferenceError> {
        match self {
            Self::Stored(stored) => stored.uri(),
            Self::Proxy(proxy) => proxy.uri(),
        }
    }

    #[must_use]
    pub fn tenant_id(&self) -> &str {
        match self {
            Self::Stored(stored) => stored.tenant_id(),
            Self::Proxy(proxy) => proxy.tenant_id(),
        }
    }

    #[must_use]
    pub fn space_id(&self) -> &str {
        match self {
            Self::Stored(stored) => stored.space_id(),
            Self::Proxy(proxy) => proxy.space_id(),
        }
    }

    #[must_use]
    pub fn resource_id(&self) -> &str {
        match self {
            Self::Stored(stored) => stored.resource_id(),
            Self::Proxy(proxy) => proxy.resource_id(),
        }
    }

    #[must_use]
    pub const fn kind(&self) -> ArtifactKind {
        match self {
            Self::Stored(stored) => stored.metadata().kind(),
            Self::Proxy(proxy) => proxy.metadata().kind(),
        }
    }

    #[must_use]
    pub fn mime_type(&self) -> &str {
        match self {
            Self::Stored(stored) => stored.metadata().mime_type(),
            Self::Proxy(proxy) => proxy.metadata().mime_type(),
        }
    }

    #[must_use]
    pub const fn size_bytes(&self) -> Option<u64> {
        match self {
            Self::Stored(stored) => Some(stored.metadata().size_bytes()),
            Self::Proxy(proxy) => proxy.metadata().size_bytes(),
        }
    }

    #[must_use]
    pub const fn width(&self) -> Option<u32> {
        match self {
            Self::Stored(stored) => stored.metadata().width(),
            Self::Proxy(proxy) => proxy.metadata().width(),
        }
    }

    #[must_use]
    pub const fn height(&self) -> Option<u32> {
        match self {
            Self::Stored(stored) => stored.metadata().height(),
            Self::Proxy(proxy) => proxy.metadata().height(),
        }
    }

    #[must_use]
    pub const fn duration_millis(&self) -> Option<u64> {
        match self {
            Self::Stored(stored) => stored.metadata().duration_millis(),
            Self::Proxy(proxy) => proxy.metadata().duration_millis(),
        }
    }

    #[must_use]
    pub const fn is_stored(&self) -> bool {
        matches!(self, Self::Stored(_))
    }

    #[must_use]
    pub const fn is_proxy(&self) -> bool {
        matches!(self, Self::Proxy(_))
    }

    #[must_use]
    pub const fn as_stored(&self) -> Option<&StoredArtifactReference> {
        match self {
            Self::Stored(stored) => Some(stored),
            Self::Proxy(_) => None,
        }
    }

    #[must_use]
    pub const fn as_proxy(&self) -> Option<&ProxyArtifactReference> {
        match self {
            Self::Proxy(proxy) => Some(proxy),
            Self::Stored(_) => None,
        }
    }

    pub fn into_stored(self) -> Result<StoredArtifactReference, ArtifactReferenceError> {
        match self {
            Self::Stored(stored) => Ok(stored),
            Self::Proxy(_) => Err(invalid("expected a stored artifact URI")),
        }
    }

    pub fn into_proxy(self) -> Result<ProxyArtifactReference, ArtifactReferenceError> {
        match self {
            Self::Proxy(proxy) => Ok(proxy),
            Self::Stored(_) => Err(invalid("expected a proxy artifact URI")),
        }
    }

    pub fn ensure_space(
        &self,
        tenant_id: &str,
        space_id: &str,
    ) -> Result<(), ArtifactReferenceError> {
        match self {
            Self::Stored(stored) => stored.ensure_space(tenant_id, space_id),
            Self::Proxy(proxy) => proxy.ensure_space(tenant_id, space_id),
        }
    }
}

/// Encode 128 random bits into a canonical 22-character unpadded base64url proxy token.
#[must_use]
pub fn encode_proxy_token(bytes: [u8; 16]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Validate a canonical 22-character unpadded base64url encoding of exactly 128 bits.
pub fn validate_proxy_token(value: &str, name: &str) -> Result<(), ArtifactReferenceError> {
    if value.len() != PROXY_TOKEN_LEN {
        return Err(invalid(format!("artifact {name} is invalid")));
    }
    let decoded = URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| invalid(format!("artifact {name} is invalid")))?;
    if decoded.len() != 16 || URL_SAFE_NO_PAD.encode(&decoded) != value {
        return Err(invalid(format!("artifact {name} is not canonical")));
    }
    Ok(())
}

// Serde's default Option handling conflates omission with null. Wire fields are optional,
// but an explicitly supplied value must deserialize as T, matching the published schemas.
pub(crate) fn deserialize_optional_non_null<'de, D, T>(
    deserializer: D,
) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

pub(crate) fn validate_size_bytes(size_bytes: u64) -> Result<(), &'static str> {
    if size_bytes == 0 || size_bytes > MAX_SAFE_INTEGER {
        return Err("artifact size is invalid");
    }
    Ok(())
}

pub(crate) fn validate_duration_millis(
    kind: ArtifactKind,
    duration_millis: Option<u64>,
) -> Result<(), &'static str> {
    if let Some(duration) = duration_millis {
        if !matches!(kind, ArtifactKind::Audio | ArtifactKind::Video) {
            return Err("artifact duration is only valid for audio or video");
        }
        if duration == 0 || duration > MAX_SAFE_INTEGER {
            return Err("artifact duration is invalid");
        }
    }
    Ok(())
}

pub(crate) fn validate_segment(value: &str, name: &str) -> Result<(), ArtifactReferenceError> {
    if value.is_empty()
        || value.len() > MAX_SEGMENT_LENGTH
        || value == "."
        || value == ".."
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    {
        return Err(invalid(format!("artifact {name} is not URL-safe")));
    }
    Ok(())
}

pub(crate) fn validate_mime_type(value: &str) -> Result<(), ArtifactReferenceError> {
    if value.is_empty()
        || value.len() > MAX_MIME_LENGTH
        || value != value.trim()
        || value.bytes().any(|byte| byte.is_ascii_uppercase())
    {
        return Err(invalid("artifact MIME type is invalid"));
    }
    let Some((media_type, subtype)) = value.split_once('/') else {
        return Err(invalid("artifact MIME type is invalid"));
    };
    if media_type.is_empty()
        || subtype.is_empty()
        || subtype.contains('/')
        || !value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(
                    byte,
                    b'!' | b'#' | b'$' | b'&' | b'^' | b'_' | b'.' | b'+' | b'-' | b'/'
                )
        })
    {
        return Err(invalid("artifact MIME type is invalid"));
    }
    Ok(())
}

/// Stable category for reference validation failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactReferenceErrorKind {
    InvalidReference,
    SpaceMismatch,
}

/// Validation error returned for malformed or cross-space references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactReferenceError {
    kind: ArtifactReferenceErrorKind,
    message: String,
}

impl ArtifactReferenceError {
    fn new(kind: ArtifactReferenceErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    #[must_use]
    pub const fn kind(&self) -> ArtifactReferenceErrorKind {
        self.kind
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    pub const fn is_space_mismatch(&self) -> bool {
        matches!(self.kind, ArtifactReferenceErrorKind::SpaceMismatch)
    }
}

impl fmt::Display for ArtifactReferenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ArtifactReferenceError {}

pub(crate) fn invalid(message: impl Into<String>) -> ArtifactReferenceError {
    ArtifactReferenceError::new(ArtifactReferenceErrorKind::InvalidReference, message)
}

/// Public upload/import policy, not a limit on internally generated artifacts.
pub const MAX_EXTERNAL_ARTIFACT_BYTES: usize = 1024 * 1024;

object_message! {
/// TLS identity of a local file endpoint, delivered over the authenticated business channel.
/// It grants no Host management authority. Public cloud URLs omit this field.
pub struct HostTlsIdentity {
    pub host_id: String,
    pub public_key: HostTlsPublicKey,
}
}
object_message! {
pub struct HostTlsPublicKey {
    pub x: String,
    pub y: String,
}
}

impl HostTlsPublicKey {
    pub fn validate(&self) -> Result<(), &'static str> {
        mhome_crypto::verifying_key(&self.x, &self.y)
            .map(|_| ())
            .map_err(|_| "P-256 public key coordinates are invalid")
    }
}

impl HostTlsIdentity {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.host_id.is_empty()
            || self.host_id.chars().count() > 128
            || self.host_id.trim() != self.host_id
            || self.host_id.chars().any(char::is_control)
        {
            return Err("Host identity ID is invalid");
        }
        self.public_key.validate()
    }
}

object_message! {
/// Stored-only Artifact URI control message, without delivery requirements.
pub struct ArtifactUriRequest {
    pub uri: StoredArtifactUri,
}
}

impl ArtifactUriRequest {
    #[must_use]
    pub fn reference(&self) -> StoredArtifactReference {
        self.uri.reference()
    }
}

/// Delete only the selected canonical stored Artifact identity.
pub type DeleteArtifactRequest = ArtifactUriRequest;

/// Resolve a stored Artifact into a public cloud HTTPS URL without replicating content.
pub type ExternalResolveArtifactRequest = ArtifactUriRequest;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_proxy_v5_references_round_trip_and_reject_v3() {
        let stored = StoredArtifactReference::new(
            "tenant",
            "space",
            "a".repeat(64),
            ArtifactMetadata::image("image/jpeg", 100, 10, 10).unwrap(),
        )
        .unwrap();
        let stored_uri = stored.uri().unwrap();
        assert_eq!(
            stored_uri,
            format!(
                "meowlink://artifact/v5/tenant/space/std/auto/{0}/{0}/eyJrIjoiaSIsIm0iOiJpbWFnZS9qcGVnIiwicyI6MTAwLCJ3IjoxMCwiaCI6MTB9",
                "a".repeat(64)
            )
        );
        assert_eq!(
            ArtifactReference::parse(&stored_uri).unwrap(),
            ArtifactReference::Stored(stored.clone())
        );
        for prefix in [
            "meow-artifact://",
            "meowlink://nfc/",
            "meowlink://artifact-extra/",
        ] {
            let invalid = stored_uri.replacen("meowlink://artifact/", prefix, 1);
            assert!(ArtifactReference::parse(&invalid).is_err());
        }
        assert!(
            ArtifactReference::parse(&stored_uri.replace("/artifact/v5/", "/artifact/v3/"))
                .is_err()
        );

        let rid = encode_proxy_token([0x11; 16]);
        let rev = encode_proxy_token([0x22; 16]);
        let proxy = ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Direct,
            rid,
            rev,
            ProxyArtifactMetadata::video("video/mp4", None, Some((1920, 1080)), None).unwrap(),
        )
        .unwrap();
        let proxy_uri = proxy.uri().unwrap();
        assert!(proxy_uri.starts_with("meowlink://artifact/v5/tenant/space/proxy/direct/"));
        assert_eq!(
            ArtifactReference::parse(&proxy_uri).unwrap(),
            ArtifactReference::Proxy(proxy)
        );
        assert!(StoredArtifactReference::parse(&proxy_uri).is_err());
    }

    #[test]
    fn rejects_cross_space_invalid_metadata_and_inline_violations() {
        let reference = StoredArtifactReference::new(
            "tenant",
            "space",
            "a".repeat(64),
            ArtifactMetadata::audio("audio/mpeg", 100, Some(1_000)).unwrap(),
        )
        .unwrap();

        assert_eq!(
            reference
                .ensure_space("tenant", "other")
                .unwrap_err()
                .kind(),
            ArtifactReferenceErrorKind::SpaceMismatch
        );
        assert!(ArtifactMetadata::audio("image/png", 100, None).is_err());
        assert!(ArtifactMetadata::file("video/mp4", 100).is_err());
        assert!(ArtifactMetadata::video("video/mp4", 100, 1920, 1080, Some(1_000)).is_ok());
        assert!(ArtifactMetadata::file("Application/PDF", 100).is_err());

        let rid = encode_proxy_token([0x33; 16]);
        let rev = encode_proxy_token([0x44; 16]);
        // proxy/inline rejects unknown size, > 1 MiB, and Video
        assert!(ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Inline,
            rid.clone(),
            rev.clone(),
            ProxyArtifactMetadata::image("image/jpeg", None, None).unwrap(),
        )
        .is_err());
        assert!(ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Inline,
            rid.clone(),
            rev.clone(),
            ProxyArtifactMetadata::image("image/jpeg", Some(MAX_PROXY_INLINE_BYTES + 1), None)
                .unwrap(),
        )
        .is_err());
        assert!(ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Inline,
            rid,
            rev,
            ProxyArtifactMetadata::video("video/mp4", Some(1024), None, None).unwrap(),
        )
        .is_err());
        // Half-specified dimensions are rejected on proxy metadata
        assert!(ProxyArtifactMetadata::image("image/jpeg", Some(10), None).is_ok());
        assert!(ProxyArtifactMetadata::new(
            ArtifactKind::Image,
            "image/jpeg",
            Some(10),
            Some(100),
            None,
            None,
        )
        .is_err());
    }
}
