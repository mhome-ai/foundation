use std::fmt;
use std::ops::Deref;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

use crate::{
    ArtifactIdentity, ArtifactKind, ArtifactPolicy, ArtifactProxyPolicy, ArtifactReference,
    ArtifactRetention, HostTlsIdentity, ProxyArtifactReference, StoredArtifactReference,
    MAX_PROXY_INLINE_BYTES, MAX_SAFE_INTEGER,
};

object_message! {
pub struct ResolveArtifactRequest {
    pub uri: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub delivery: Option<ArtifactDeliveryOptions>,
}
}

/// Explicit delivery requirements. Omission preserves default stored-artifact delivery behavior.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "camelCase", deny_unknown_fields)]
pub enum ArtifactDeliveryOptions {
    Https { route: ArtifactHttpsRoute },
    Native { route: ArtifactNativeRoute },
}

impl ArtifactDeliveryOptions {
    #[must_use]
    pub const fn transport(&self) -> ArtifactDeliveryTransport {
        match self {
            Self::Https { .. } => ArtifactDeliveryTransport::Https,
            Self::Native { .. } => ArtifactDeliveryTransport::Native,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactDeliveryTransport {
    Https,
    Native,
}

/// Route selector for `transport: "https"` delivery requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactHttpsRoute {
    Local,
    Cloud,
}

/// Backwards-aligned alias for HTTPS delivery route selectors.
pub type ArtifactDeliveryRoute = ArtifactHttpsRoute;

/// Route selector for `transport: "native"` session delivery requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactNativeRoute {
    Auto,
    Local,
    P2p,
}

/// Range-seeking guarantee advertised by a Hub proxy session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactSessionAccess {
    Seekable,
    Sequential,
}

impl ResolveArtifactRequest {
    pub fn reference(&self) -> Result<ArtifactReference, crate::ArtifactReferenceError> {
        let reference = ArtifactReference::parse(&self.uri)?;
        // Enforce lock #1 at request validation too: `proxy/direct` can never request cloud HTTPS.
        if let (
            ArtifactReference::Proxy(proxy),
            Some(ArtifactDeliveryOptions::Https {
                route: ArtifactHttpsRoute::Cloud,
            }),
        ) = (&reference, &self.delivery)
        {
            if proxy.proxy_policy().is_direct() {
                return Err(crate::invalid(
                    "direct proxy artifacts cannot request cloud HTTPS delivery",
                ));
            }
        }
        Ok(reference)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum ArtifactDelivery {
    DataUrl {
        #[serde(rename = "dataUrl")]
        data_url: String,
    },
    SignedUrl {
        url: String,
        #[serde(rename = "expiresAtUnixMs")]
        expires_at_unix_ms: u64,
    },
    Session {
        #[serde(rename = "sessionId")]
        session_id: String,
        lease: String,
        #[serde(rename = "expiresAtUnixMs")]
        expires_at_unix_ms: u64,
        #[serde(rename = "renewAfterUnixMs")]
        renew_after_unix_ms: u64,
        #[serde(rename = "hubId")]
        hub_id: String,
        #[serde(rename = "hubGeneration")]
        hub_generation: String,
        #[serde(rename = "hostIdentity")]
        host_identity: HostTlsIdentity,
        access: ArtifactSessionAccess,
        #[serde(
            default,
            rename = "localUrl",
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::deserialize_optional_non_null"
        )]
        local_url: Option<String>,
    },
}

impl fmt::Debug for ArtifactDelivery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DataUrl { data_url } => f
                .debug_struct("DataUrl")
                .field("data_url_bytes", &data_url.len())
                .finish(),
            Self::SignedUrl {
                expires_at_unix_ms, ..
            } => f
                .debug_struct("SignedUrl")
                .field("url", &"<redacted>")
                .field("expires_at_unix_ms", expires_at_unix_ms)
                .finish(),
            Self::Session {
                session_id,
                expires_at_unix_ms,
                renew_after_unix_ms,
                hub_id,
                hub_generation,
                host_identity,
                access,
                local_url,
                ..
            } => f
                .debug_struct("Session")
                .field("session_id", session_id)
                .field("lease", &"<redacted>")
                .field("expires_at_unix_ms", expires_at_unix_ms)
                .field("renew_after_unix_ms", renew_after_unix_ms)
                .field("hub_id", hub_id)
                .field("hub_generation", hub_generation)
                .field("host_identity", host_identity)
                .field("access", access)
                .field("has_local_url", &local_url.is_some())
                .finish(),
        }
    }
}

object_message! {
pub struct ResolveArtifactResponse {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub identity: Option<ArtifactIdentity>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub retention: Option<ArtifactRetention>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub proxy_policy: Option<ArtifactProxyPolicy>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub revision: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub expires_at_unix_ms: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub host_identity: Option<HostTlsIdentity>,
    pub uri: String,
    pub kind: ArtifactKind,
    pub mime_type: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub size_bytes: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub width: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub height: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub duration_millis: Option<u64>,
    pub delivery: ArtifactDelivery,
}
}

impl ResolveArtifactResponse {
    pub fn for_stored(
        reference: &StoredArtifactReference,
        expires_at_unix_ms: Option<u64>,
        host_identity: Option<HostTlsIdentity>,
        delivery: ArtifactDelivery,
    ) -> Result<Self, ResolveArtifactResponseError> {
        let uri = reference
            .uri()
            .map_err(|_| invalid("artifact resolve URI is invalid"))?;
        let meta = reference.metadata();
        let response = Self {
            identity: Some(reference.policy().identity),
            retention: Some(reference.policy().retention),
            proxy_policy: None,
            revision: None,
            expires_at_unix_ms,
            host_identity,
            uri,
            kind: meta.kind(),
            mime_type: meta.mime_type().to_string(),
            size_bytes: Some(meta.size_bytes()),
            width: meta.width(),
            height: meta.height(),
            duration_millis: meta.duration_millis(),
            delivery,
        };
        response.validate()?;
        Ok(response)
    }

    pub fn for_proxy(
        reference: &ProxyArtifactReference,
        host_identity: Option<HostTlsIdentity>,
        delivery: ArtifactDelivery,
    ) -> Result<Self, ResolveArtifactResponseError> {
        let uri = reference
            .uri()
            .map_err(|_| invalid("artifact resolve URI is invalid"))?;
        let meta = reference.metadata();
        let response = Self {
            identity: None,
            retention: None,
            proxy_policy: Some(reference.proxy_policy()),
            revision: Some(reference.revision().to_string()),
            expires_at_unix_ms: None,
            host_identity,
            uri,
            kind: meta.kind(),
            mime_type: meta.mime_type().to_string(),
            size_bytes: meta.size_bytes(),
            width: meta.width(),
            height: meta.height(),
            duration_millis: meta.duration_millis(),
            delivery,
        };
        response.validate()?;
        Ok(response)
    }

    /// Stored lifecycle policy when this response represents a stored (`std` or `tmp`) artifact.
    #[must_use]
    pub const fn stored_policy(&self) -> Option<ArtifactPolicy> {
        if self.proxy_policy.is_some() || self.revision.is_some() {
            return None;
        }
        let identity = match self.identity {
            Some(v) => v,
            None => ArtifactIdentity::Auto,
        };
        let retention = match self.retention {
            Some(v) => v,
            None => ArtifactRetention::Std,
        };
        Some(ArtifactPolicy::new(identity, retention))
    }

    pub fn validate(&self) -> Result<ArtifactReference, ResolveArtifactResponseError> {
        if let Some(host_identity) = &self.host_identity {
            host_identity
                .validate()
                .map_err(|_| invalid("artifact resolve hostIdentity is invalid"))?;
        }

        let reference = ArtifactReference::parse(&self.uri)
            .map_err(|_| invalid("artifact resolve URI is invalid"))?;

        if self.kind != reference.kind()
            || self.mime_type != reference.mime_type()
            || self.size_bytes != reference.size_bytes()
            || self.width != reference.width()
            || self.height != reference.height()
            || self.duration_millis != reference.duration_millis()
        {
            return Err(invalid(
                "artifact resolve metadata does not match its canonical reference",
            ));
        }

        match &reference {
            ArtifactReference::Stored(stored) => {
                if self.proxy_policy.is_some() || self.revision.is_some() {
                    return Err(invalid(
                        "stored artifact resolve response cannot include proxy fields",
                    ));
                }
                let policy = ArtifactPolicy::new(
                    self.identity.unwrap_or_default(),
                    self.retention.unwrap_or_default(),
                );
                if policy != stored.policy() {
                    return Err(invalid(
                        "artifact resolve policy does not match its canonical reference",
                    ));
                }
                if policy.is_temporary() != self.expires_at_unix_ms.is_some()
                    || self.expires_at_unix_ms == Some(0)
                    || self
                        .expires_at_unix_ms
                        .is_some_and(|v| v > MAX_SAFE_INTEGER)
                {
                    return Err(invalid("artifact lifetime and expiration are inconsistent"));
                }
                match &self.delivery {
                    ArtifactDelivery::DataUrl { data_url } => {
                        validate_stored_data_url(data_url, &self.mime_type)?;
                    }
                    ArtifactDelivery::SignedUrl {
                        url,
                        expires_at_unix_ms,
                    } => {
                        validate_signed_url(
                            url,
                            *expires_at_unix_ms,
                            self.host_identity.is_some(),
                        )?;
                    }
                    ArtifactDelivery::Session { .. } => {
                        return Err(invalid(
                            "stored artifact resolve response cannot use SESSION delivery",
                        ));
                    }
                }
            }
            ArtifactReference::Proxy(proxy) => {
                if self.identity.is_some()
                    || self.retention.is_some()
                    || self.expires_at_unix_ms.is_some()
                {
                    return Err(invalid(
                        "proxy artifact resolve response cannot include stored lifecycle fields",
                    ));
                }
                if self.proxy_policy != Some(proxy.proxy_policy())
                    || self.revision.as_deref() != Some(proxy.revision())
                {
                    return Err(invalid(
                        "proxy artifact resolve fields do not match its canonical reference",
                    ));
                }
                if proxy.metadata().bounded_read().is_some() {
                    return Err(invalid("bounded proxy references require read preparation"));
                }
                match &self.delivery {
                    ArtifactDelivery::Session {
                        session_id,
                        lease,
                        expires_at_unix_ms,
                        renew_after_unix_ms,
                        hub_id,
                        hub_generation,
                        host_identity,
                        access,
                        local_url,
                    } => {
                        validate_session_delivery(
                            session_id,
                            lease,
                            *expires_at_unix_ms,
                            *renew_after_unix_ms,
                            hub_id,
                            hub_generation,
                            host_identity,
                            *access,
                            self.size_bytes,
                            local_url.as_deref(),
                        )?;
                    }
                    ArtifactDelivery::DataUrl { data_url } => {
                        if proxy.proxy_policy().is_direct() {
                            return Err(invalid(
                                "direct proxy artifacts cannot use DATA_URL delivery",
                            ));
                        }
                        let expected_size = self.size_bytes.ok_or_else(|| {
                            invalid("inline proxy artifacts require a known finite size")
                        })?;
                        validate_inline_proxy_data_url(data_url, &self.mime_type, expected_size)?;
                    }
                    ArtifactDelivery::SignedUrl {
                        url,
                        expires_at_unix_ms,
                    } => {
                        if proxy.proxy_policy().is_direct() {
                            return Err(invalid(
                                "direct proxy artifacts cannot use SIGNED_URL delivery",
                            ));
                        }
                        validate_signed_url(url, *expires_at_unix_ms, false)?;
                    }
                }
            }
        }

        Ok(reference)
    }

    /// Validate that this resolve response describes strictly a stored (`std` or `tmp`) artifact
    /// with `DATA_URL` or `SIGNED_URL` delivery.
    pub fn validate_stored(&self) -> Result<StoredArtifactReference, ResolveArtifactResponseError> {
        match self.validate()? {
            ArtifactReference::Stored(stored) => Ok(stored),
            ArtifactReference::Proxy(_) => Err(invalid(
                "stored-only resolve boundary rejects proxy artifact responses",
            )),
        }
    }
}

/// Strongly typed stored-only resolve response that preserves the exact `ResolveArtifactResponse`
/// JSON wire format while rejecting proxy references and `SESSION` deliveries at construction and
/// deserialization time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ResolveArtifactResponse", into = "ResolveArtifactResponse")]
pub struct StoredResolveArtifactResponse(ResolveArtifactResponse);

impl StoredResolveArtifactResponse {
    #[must_use]
    pub fn reference(&self) -> StoredArtifactReference {
        self.0
            .validate_stored()
            .expect("StoredResolveArtifactResponse was validated at construction")
    }

    #[must_use]
    pub fn into_inner(self) -> ResolveArtifactResponse {
        self.0
    }
}

impl TryFrom<ResolveArtifactResponse> for StoredResolveArtifactResponse {
    type Error = ResolveArtifactResponseError;

    fn try_from(value: ResolveArtifactResponse) -> Result<Self, Self::Error> {
        value.validate_stored()?;
        Ok(Self(value))
    }
}

impl From<StoredResolveArtifactResponse> for ResolveArtifactResponse {
    fn from(value: StoredResolveArtifactResponse) -> Self {
        value.0
    }
}

impl Deref for StoredResolveArtifactResponse {
    type Target = ResolveArtifactResponse;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

fn validate_stored_data_url(
    data_url: &str,
    mime_type: &str,
) -> Result<(), ResolveArtifactResponseError> {
    let prefix = format!("data:{mime_type};base64,");
    if !data_url.starts_with(&prefix) || data_url.len() == prefix.len() {
        return Err(invalid("artifact resolve data URL is invalid"));
    }
    Ok(())
}

fn validate_inline_proxy_data_url(
    data_url: &str,
    mime_type: &str,
    expected_size_bytes: u64,
) -> Result<(), ResolveArtifactResponseError> {
    if expected_size_bytes == 0 || expected_size_bytes > MAX_PROXY_INLINE_BYTES {
        return Err(invalid(
            "inline proxy data URL exceeds the 1 MiB size limit",
        ));
    }
    let prefix = format!("data:{mime_type};base64,");
    let Some(payload) = data_url.strip_prefix(&prefix) else {
        return Err(invalid("inline proxy data URL is invalid"));
    };
    // Bounded length pre-check before decoding (canonical padded base64 of <= 1 MiB).
    let max_b64_len = (MAX_PROXY_INLINE_BYTES as usize).div_ceil(3) * 4;
    if payload.is_empty()
        || payload.len() > max_b64_len
        || payload.bytes().any(|b| b.is_ascii_whitespace())
    {
        return Err(invalid("inline proxy data URL base64 payload is invalid"));
    }
    let decoded = STANDARD
        .decode(payload)
        .map_err(|_| invalid("inline proxy data URL base64 payload is invalid"))?;
    if STANDARD.encode(&decoded) != payload {
        return Err(invalid(
            "inline proxy data URL base64 payload must be canonical padded base64",
        ));
    }
    let decoded_len = decoded.len() as u64;
    if decoded_len == 0
        || decoded_len > MAX_PROXY_INLINE_BYTES
        || decoded_len != expected_size_bytes
    {
        return Err(invalid(
            "inline proxy data URL decoded length does not match declared sizeBytes",
        ));
    }
    Ok(())
}

fn validate_signed_url(
    url: &str,
    expires_at_unix_ms: u64,
    pinned: bool,
) -> Result<(), ResolveArtifactResponseError> {
    let private_path = pinned
        && url
            .strip_prefix("/artifact/v1/content/")
            .is_some_and(|grant| {
                grant.len() <= 8192
                    && grant.split_once('.').is_some_and(|(payload, signature)| {
                        [payload, signature].iter().all(|part| {
                            !part.is_empty()
                                && part
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                        })
                    })
            });
    if !(private_path || url.starts_with("https://") || url.starts_with("http://"))
        || expires_at_unix_ms == 0
        || expires_at_unix_ms > MAX_SAFE_INTEGER
    {
        return Err(invalid("artifact resolve signed URL is invalid"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_session_delivery(
    session_id: &str,
    lease: &str,
    expires_at_unix_ms: u64,
    renew_after_unix_ms: u64,
    hub_id: &str,
    hub_generation: &str,
    host_identity: &HostTlsIdentity,
    access: ArtifactSessionAccess,
    size_bytes: Option<u64>,
    local_url: Option<&str>,
) -> Result<(), ResolveArtifactResponseError> {
    crate::session::validate_session_id(session_id)
        .map_err(|_| invalid("artifact session ID is invalid"))?;
    crate::session::validate_lease_token(lease)
        .map_err(|_| invalid("artifact session lease is invalid"))?;
    crate::session::validate_hub_id(hub_id)
        .map_err(|_| invalid("artifact session hubId is invalid"))?;
    crate::session::validate_hub_generation(hub_generation)
        .map_err(|_| invalid("artifact session hubGeneration is invalid"))?;
    crate::session::validate_lease_window(renew_after_unix_ms, expires_at_unix_ms)
        .map_err(|_| invalid("artifact session lease timing is invalid"))?;
    host_identity
        .validate()
        .map_err(|_| invalid("artifact session hostIdentity is invalid"))?;
    if size_bytes.is_none() && access == ArtifactSessionAccess::Seekable {
        return Err(invalid(
            "unknown-length proxy artifacts cannot declare seekable access",
        ));
    }
    if let Some(url) = local_url {
        if !url.starts_with("https://")
            || url.len() <= "https://".len()
            || url.len() > 2_048
            || url.bytes().any(|b| b <= 0x20 || b == 0x7f || !b.is_ascii())
        {
            return Err(invalid(
                "artifact session localUrl must be a valid HTTPS URL",
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveArtifactResponseError(&'static str);

impl fmt::Display for ResolveArtifactResponseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for ResolveArtifactResponseError {}

fn invalid(message: &'static str) -> ResolveArtifactResponseError {
    ResolveArtifactResponseError(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode_proxy_token, ProxyArtifactMetadata};

    const FILE_URI: &str = "meowlink://artifact/v5/tenant/space/std/auto/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc/eyJrIjoiZiIsIm0iOiJhcHBsaWNhdGlvbi9wZGYiLCJzIjozMH0";
    // NIST P-256 generator point G (canonical unpadded base64url coordinates).
    const VALID_P256_X: &str = "axfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpY";
    const VALID_P256_Y: &str = "T-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU";

    #[test]
    fn validates_stored_and_proxy_responses_and_rejects_direct_cloud_leakage() {
        let stored_ref = StoredArtifactReference::parse(FILE_URI).unwrap();
        let response = ResolveArtifactResponse::for_stored(
            &stored_ref,
            None,
            None,
            ArtifactDelivery::SignedUrl {
                url: "https://example.test/file".to_string(),
                expires_at_unix_ms: 1,
            },
        )
        .unwrap();
        assert_eq!(response.validate().unwrap().uri().unwrap(), FILE_URI);

        let proxy_ref = ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Direct,
            encode_proxy_token([0x11; 16]),
            encode_proxy_token([0x22; 16]),
            ProxyArtifactMetadata::video("video/mp4", Some(4_096), Some((1920, 1080)), Some(5_000))
                .unwrap(),
        )
        .unwrap();
        let host = HostTlsIdentity {
            host_id: "host-1".to_string(),
            public_key: crate::HostTlsPublicKey {
                x: VALID_P256_X.to_string(),
                y: VALID_P256_Y.to_string(),
            },
        };
        let session_resp = ResolveArtifactResponse::for_proxy(
            &proxy_ref,
            None,
            ArtifactDelivery::Session {
                session_id: "sess_01".to_string(),
                lease: "lease-token-01".to_string(),
                expires_at_unix_ms: 2_000_000_300_000,
                renew_after_unix_ms: 2_000_000_180_000,
                hub_id: "hub-1".to_string(),
                hub_generation: "gen-1".to_string(),
                host_identity: host.clone(),
                access: ArtifactSessionAccess::Seekable,
                local_url: Some("https://192.168.1.10:8443/artifacts/sessions/sess_01".to_string()),
            },
        )
        .unwrap();
        assert!(session_resp.validate().unwrap().is_proxy());
        assert!(session_resp.validate_stored().is_err());
        assert!(!format!("{session_resp:?}").contains("lease-token-01"));

        // direct proxy CANNOT use SIGNED_URL or DATA_URL
        assert!(ResolveArtifactResponse::for_proxy(
            &proxy_ref,
            None,
            ArtifactDelivery::SignedUrl {
                url: "https://cloud.example/video".to_string(),
                expires_at_unix_ms: 100,
            },
        )
        .is_err());
        assert!(ResolveArtifactResponse::for_proxy(
            &proxy_ref,
            None,
            ArtifactDelivery::DataUrl {
                data_url: "data:video/mp4;base64,AAAA".to_string(),
            },
        )
        .is_err());

        // unknown-size direct proxy CANNOT claim Seekable
        let live_ref = ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Direct,
            encode_proxy_token([0x33; 16]),
            encode_proxy_token([0x44; 16]),
            ProxyArtifactMetadata::video("video/mp4", None, None, None).unwrap(),
        )
        .unwrap();
        assert!(ResolveArtifactResponse::for_proxy(
            &live_ref,
            None,
            ArtifactDelivery::Session {
                session_id: "sess_02".to_string(),
                lease: "lease-token-02".to_string(),
                expires_at_unix_ms: 2_000_000_300_000,
                renew_after_unix_ms: 2_000_000_180_000,
                hub_id: "hub-1".to_string(),
                hub_generation: "gen-1".to_string(),
                host_identity: host,
                access: ArtifactSessionAccess::Seekable,
                local_url: None,
            },
        )
        .is_err());
    }

    #[test]
    fn inline_proxy_data_url_enforces_exact_decoded_size_and_canonical_base64() {
        let inline_ref = ProxyArtifactReference::new(
            "tenant",
            "space",
            ArtifactProxyPolicy::Inline,
            encode_proxy_token([0x11; 16]),
            encode_proxy_token([0x22; 16]),
            ProxyArtifactMetadata::image("image/jpeg", Some(4), Some((1, 1))).unwrap(),
        )
        .unwrap();
        // Exact 4 bytes -> valid
        assert!(ResolveArtifactResponse::for_proxy(
            &inline_ref,
            None,
            ArtifactDelivery::DataUrl {
                data_url: "data:image/jpeg;base64,/9j/2A==".to_string(),
            },
        )
        .is_ok());
        // Mismatched 1 byte when metadata says 4 -> rejected
        assert!(ResolveArtifactResponse::for_proxy(
            &inline_ref,
            None,
            ArtifactDelivery::DataUrl {
                data_url: "data:image/jpeg;base64,eA==".to_string(),
            },
        )
        .is_err());
        // Missing padding -> rejected
        assert!(ResolveArtifactResponse::for_proxy(
            &inline_ref,
            None,
            ArtifactDelivery::DataUrl {
                data_url: "data:image/jpeg;base64,/9j/2A".to_string(),
            },
        )
        .is_err());
    }

    #[test]
    fn rejects_response_metadata_drift() {
        let response = ResolveArtifactResponse {
            identity: Some(ArtifactIdentity::Auto),
            retention: Some(ArtifactRetention::Std),
            proxy_policy: None,
            revision: None,
            expires_at_unix_ms: None,
            host_identity: None,
            uri: FILE_URI.to_string(),
            kind: ArtifactKind::File,
            mime_type: "text/plain".to_string(),
            size_bytes: Some(30),
            width: None,
            height: None,
            duration_millis: None,
            delivery: ArtifactDelivery::DataUrl {
                data_url: "data:text/plain;base64,eA==".to_string(),
            },
        };
        assert!(response.validate().is_err());
    }
}
