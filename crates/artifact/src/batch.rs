//! Short reads are exact direct resources, never renewable playback sessions.
use crate::{
    invalid, ArtifactKind, ArtifactReferenceError, ArtifactUri, HostTlsIdentity,
    ProxyArtifactMetadata, RegisterArtifactProxyRequest, RegisterArtifactProxyResponse,
    MAX_PROXY_INLINE_BYTES,
};
use serde::{Deserialize, Serialize};

pub const MAX_ARTIFACT_BATCH: usize = 32;
pub const MAX_READ_BATCH_BYTES: u64 = 8 * 1024 * 1024;

object_message! {
pub struct BoundedRead {
    pub max_bytes: u64,
    pub mime_types: Vec<String>,
}
}

impl BoundedRead {
    pub(crate) fn check(
        &self,
        metadata: &ProxyArtifactMetadata,
    ) -> Result<(), ArtifactReferenceError> {
        if !(1..=MAX_PROXY_INLINE_BYTES).contains(&self.max_bytes)
            || metadata.size_bytes().is_some_and(|s| s > self.max_bytes)
            || !(1..=5).contains(&self.mime_types.len())
            || self.mime_types[0] != metadata.mime_type()
        {
            return Err(invalid("invalid bounded read limits"));
        }
        for (i, mime) in self.mime_types.iter().enumerate() {
            let allowed = match metadata.kind() {
                ArtifactKind::Image => matches!(
                    mime.as_str(),
                    "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/avif"
                ),
                ArtifactKind::File => mime == "application/octet-stream",
                ArtifactKind::Audio => {
                    matches!(mime.as_str(), "audio/mpeg" | "audio/ogg" | "audio/wav")
                }
                ArtifactKind::Video => false,
            };
            if !allowed || self.mime_types[..i].contains(mime) {
                return Err(invalid(
                    "unsupported or duplicate bounded read content type",
                ));
            }
        }
        Ok(())
    }
}

object_message! {
pub struct RegisterArtifactProxyItem {
    pub proxy: RegisterArtifactProxyRequest,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_optional_non_null")]
    pub bounded: Option<BoundedRead>,
}
}

impl RegisterArtifactProxyItem {
    pub fn metadata(&self) -> Result<ProxyArtifactMetadata, ArtifactReferenceError> {
        let mut metadata = self
            .proxy
            .validate()
            .map_err(|_| invalid("invalid proxy"))?;
        if let Some(bounds) = &self.bounded {
            metadata = metadata.with_bounded_read(bounds.clone())?;
            metadata.validate_for_policy(self.proxy.policy)?;
        }
        Ok(metadata)
    }
}

object_message! {
pub struct RegisterArtifactProxiesRequest {
    pub items: Vec<RegisterArtifactProxyItem>,
}
}
// Convenience decoder for callers requiring an entirely successful batch.
object_message! {
pub struct RegisterArtifactProxiesResponse {
    pub items: Vec<RegisterArtifactProxyResponse>,
}
}
// Each position corresponds to the original input, including duplicate registrations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum RegistrationOutcome {
    Registered(RegisterArtifactProxyResponse),
    Failed { problem: ReadProblem },
}

object_message! {
pub struct RegisterArtifactProxyResults {
    pub items: Vec<RegistrationOutcome>,
}
}

object_message! {
pub struct CancelArtifactReadsRequest {
    pub ids: Vec<String>,
}
}
impl CancelArtifactReadsRequest {
    pub fn validate(&self) -> Result<(), ArtifactReferenceError> {
        if !(1..=MAX_ARTIFACT_BATCH).contains(&self.ids.len()) {
            return Err(invalid("invalid read cancellation count"));
        }
        for id in &self.ids {
            let (group, index) = id
                .strip_prefix("read_")
                .and_then(|s| s.rsplit_once('_'))
                .ok_or_else(|| invalid("invalid read id"))?;
            if group.len() != 22
                || !group
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || !matches!(group.as_bytes()[21], b'A' | b'Q' | b'g' | b'w')
                || index
                    .parse::<usize>()
                    .map_or(true, |i| i >= MAX_ARTIFACT_BATCH || i.to_string() != index)
            {
                return Err(invalid("invalid read id"));
            }
        }
        Ok(())
    }
}

object_message! {
pub struct PrepareArtifactReadsRequest {
    pub uris: Vec<ArtifactUri>,
}
}

impl PrepareArtifactReadsRequest {
    /// Validate the entire selection before probing the registry or issuing grants.
    pub fn selection(
        &self,
        tenant: &str,
        space: &str,
    ) -> Result<Vec<ArtifactUri>, ArtifactReferenceError> {
        if !(1..=MAX_ARTIFACT_BATCH).contains(&self.uris.len()) {
            return Err(invalid("invalid read batch size"));
        }
        let mut selected = Vec::new();
        let mut total = 0;
        for uri in &self.uris {
            if selected.contains(uri) {
                continue;
            }
            let proxy = uri.as_proxy().ok_or_else(|| invalid("proxy required"))?;
            proxy.ensure_space(tenant, space)?;
            let bounds = proxy
                .metadata()
                .bounded_read()
                .ok_or_else(|| invalid("bounded read required"))?;
            total += bounds.max_bytes;
            if total > MAX_READ_BATCH_BYTES {
                return Err(invalid("read batch exceeds total byte budget"));
            }
            selected.push(uri.clone());
        }
        Ok(selected)
    }
}

object_message! { @manual_debug
pub struct PreparedArtifactRead {
    pub uri: ArtifactUri,
    pub url: String,
    pub lease: String,
}
}
impl std::fmt::Debug for PreparedArtifactRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparedArtifactRead(<redacted>)")
    }
}

object_message! {
pub struct PrepareArtifactReadsResponse {
    pub host_identity: HostTlsIdentity,
    pub expires_at_unix_ms: u64,
    pub items: Vec<ArtifactReadResult>,
}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ArtifactReadResult {
    Ready(PreparedArtifactRead),
    NotFound {
        uri: ArtifactUri,
    },
    Unavailable {
        uri: ArtifactUri,
        problem: ReadProblem,
    },
}

object_message! {
pub struct ReadProblem {
    pub code: String,
}
}
