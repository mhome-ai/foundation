//! Controlled Integration proxy artifact registration contract (`artifact.proxy.register`).
//!
//! Scripts supply only a connection-bound source profile ID and controlled relative path/query;
//! never absolute URLs, credentials, headers, redirect overrides, tenant, or Space.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    ArtifactKind, ArtifactProxyPolicy, ArtifactUri, ProxyArtifactMetadata, ProxyArtifactReference,
};

const MAX_SOURCE_LEN: usize = 64;
const MAX_PATH_LEN: usize = 1_024;
const MAX_VARIANT_LEN: usize = 128;
const MAX_QUERY_ENTRIES: usize = 32;
const MAX_QUERY_KEY_LEN: usize = 128;
const MAX_QUERY_VALUE_LEN: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegisterArtifactProxyRequest {
    pub source: String,
    pub path: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::deserialize_optional_non_null"
    )]
    pub query: Option<BTreeMap<String, String>>,
    pub variant: String,
    pub policy: ArtifactProxyPolicy,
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
}

impl RegisterArtifactProxyRequest {
    pub fn validate(&self) -> Result<ProxyArtifactMetadata, RegisterArtifactProxyValidationError> {
        validate_source_profile_id(&self.source)?;
        validate_relative_source_path(&self.path)?;
        if let Some(query) = &self.query {
            validate_query_params(query)?;
        }
        validate_variant_id(&self.variant)?;
        let metadata = ProxyArtifactMetadata::new(
            self.kind,
            &self.mime_type,
            self.size_bytes,
            self.width,
            self.height,
            self.duration_millis,
        )
        .map_err(|_| invalid("proxy artifact metadata is invalid"))?;
        metadata
            .validate_for_policy(self.policy)
            .map_err(|_| invalid("proxy artifact metadata violates its delivery policy"))?;
        Ok(metadata)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegisterArtifactProxyResponse {
    pub uri: ArtifactUri,
}

impl RegisterArtifactProxyResponse {
    pub fn validate(&self) -> Result<ProxyArtifactReference, RegisterArtifactProxyValidationError> {
        self.uri
            .as_proxy()
            .ok_or_else(|| invalid("proxy registration response must return a proxy artifact URI"))
    }
}

fn validate_source_profile_id(value: &str) -> Result<(), RegisterArtifactProxyValidationError> {
    if value.is_empty()
        || value.len() > MAX_SOURCE_LEN
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(invalid("proxy source profile ID is invalid"));
    }
    Ok(())
}

fn validate_relative_source_path(value: &str) -> Result<(), RegisterArtifactProxyValidationError> {
    if value.is_empty()
        || value.len() > MAX_PATH_LEN
        || !value.starts_with('/')
        || value.starts_with("//")
        || value.contains('\\')
        || value.contains('?')
        || value.contains('#')
        || value
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7f || !b.is_ascii())
    {
        return Err(invalid(
            "proxy source path must be a controlled relative path",
        ));
    }
    for segment in value.split('/') {
        if segment == "." || segment == ".." {
            return Err(invalid("proxy source path cannot contain dot segments"));
        }
    }
    // Reject percent-encoded traversal or control separators (`%2e`, `%2f`, `%5c`, `%00`).
    let bytes = value.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'%' {
            if idx + 2 >= bytes.len()
                || !bytes[idx + 1].is_ascii_hexdigit()
                || !bytes[idx + 2].is_ascii_hexdigit()
            {
                return Err(invalid(
                    "proxy source path contains malformed percent-encoding",
                ));
            }
            let hi = hex_nibble(bytes[idx + 1]);
            let lo = hex_nibble(bytes[idx + 2]);
            let decoded = (hi << 4) | lo;
            if decoded <= 0x1f
                || decoded == 0x7f
                || matches!(decoded, b'.' | b'/' | b'\\' | b'?' | b'#')
            {
                return Err(invalid(
                    "proxy source path contains forbidden encoded characters",
                ));
            }
            idx += 3;
        } else {
            idx += 1;
        }
    }
    Ok(())
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0,
    }
}

fn validate_query_params(
    query: &BTreeMap<String, String>,
) -> Result<(), RegisterArtifactProxyValidationError> {
    if query.len() > MAX_QUERY_ENTRIES {
        return Err(invalid("proxy source query exceeds entry limit"));
    }
    for (k, v) in query {
        if k.is_empty()
            || k.len() > MAX_QUERY_KEY_LEN
            || k.chars().any(char::is_control)
            || v.len() > MAX_QUERY_VALUE_LEN
            || v.chars().any(char::is_control)
        {
            return Err(invalid("proxy source query parameter is invalid"));
        }
    }
    Ok(())
}

fn validate_variant_id(value: &str) -> Result<(), RegisterArtifactProxyValidationError> {
    if value.is_empty()
        || value.len() > MAX_VARIANT_LEN
        || value == "."
        || value == ".."
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
    {
        return Err(invalid("proxy variant identifier is invalid"));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterArtifactProxyValidationError(&'static str);

impl fmt::Display for RegisterArtifactProxyValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for RegisterArtifactProxyValidationError {}

fn invalid(message: &'static str) -> RegisterArtifactProxyValidationError {
    RegisterArtifactProxyValidationError(message)
}
