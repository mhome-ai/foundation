//! Offline NDJSON conversion of stored reference inventory joined to verified object
//! metadata. Never opens databases. Stage stdout and discard it on any failure.
use artifact_api::{
    ArtifactIdentity, ArtifactMetadata, ArtifactReference, ArtifactRetention, ARTIFACT_URL_PREFIX,
};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Row {
    uri: String,
    tenant_id: String,
    space_id: String,
    // From the authoritative object inventory, never derived from the URI under review.
    identity: ArtifactIdentity,
    retention: ArtifactRetention,
    metadata: ArtifactMetadata,
    resource_id: String,
    sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires_at_unix_ms: Option<u64>,
}

fn convert(mut row: Row, now: u64) -> Result<Row, &'static str> {
    let suffix = row
        .uri
        .strip_prefix("meow-artifact://v4/")
        .or_else(|| row.uri.strip_prefix(ARTIFACT_URL_PREFIX))
        .ok_or("unsupported generation")?;
    let uri = format!("{ARTIFACT_URL_PREFIX}{suffix}");
    let r = ArtifactReference::parse(&uri)
        .map_err(|_| "invalid reference")?
        .into_stored()
        .map_err(|_| "proxy requires registration")?;
    if r.ensure_space(&row.tenant_id, &row.space_id).is_err()
        || r.policy().identity != row.identity
        || r.policy().retention != row.retention
        || r.metadata() != &row.metadata
        || r.resource_id() != row.resource_id
        || r.sha256() != row.sha256
        || r.uri().map_err(|_| "invalid identity")? != uri
    {
        return Err("object mismatch");
    }
    match (r.policy().retention, row.expires_at_unix_ms) {
        (ArtifactRetention::Std, None) => (),
        (ArtifactRetention::Tmp, Some(expiry)) if expiry > now => (),
        _ => return Err("missing, unexpected or expired retention"),
    }
    row.uri = uri;
    Ok(row)
}

fn main() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let mut failed = false;
    for (i, line) in io::stdin().lock().lines().enumerate() {
        match line
            .map_err(|_| "input error")
            .and_then(|s| serde_json::from_str(&s).map_err(|_| "invalid inventory"))
            .and_then(|row| convert(row, now))
        {
            Ok(row) => println!("{}", serde_json::to_string(&row).unwrap()),
            Err(reason) => {
                failed = true;
                eprintln!("row {}: {reason}", i + 1);
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}

#[test]
fn idempotent_preserves_objects_and_rejects_wrong_owner_and_expiry() {
    let make = || Row {
        uri: concat!(
            "meow-artifact://v4/tenant/scope/std/auto/",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/",
            "eyJrIjoiaSIsIm0iOiJpbWFnZS9wbmciLCJzIjoxMiwidyI6MiwiaCI6M30"
        )
        .into(),
        tenant_id: "tenant".into(),
        space_id: "scope".into(),
        retention: ArtifactRetention::Std,
        identity: ArtifactIdentity::Auto,
        metadata: ArtifactMetadata::image("image/png", 12, 2, 3).unwrap(),
        resource_id: "a".repeat(64),
        sha256: "a".repeat(64),
        expires_at_unix_ms: None,
    };
    for changed in [
        Row {
            uri: make().uri.replace("/std/auto/", "/std/man/"),
            ..make()
        },
        Row {
            metadata: ArtifactMetadata::image("image/png", 13, 2, 3).unwrap(),
            ..make()
        },
        Row {
            metadata: ArtifactMetadata::image("image/png", 12, 3, 2).unwrap(),
            ..make()
        },
        Row {
            retention: ArtifactRetention::Tmp,
            ..make()
        },
    ] {
        assert_eq!(convert(changed, 1).err(), Some("object mismatch"));
    }
    let r = convert(make(), 1).unwrap();
    let uri = r.uri.clone();
    assert!(uri.starts_with(ARTIFACT_URL_PREFIX));
    assert_eq!(convert(r, 1).unwrap().uri, uri);
    assert!(convert(
        Row {
            space_id: "other".into(),
            ..make()
        },
        1
    )
    .is_err());
    let tmp = || Row {
        uri: make().uri.replace("/std/", "/tmp/"),
        retention: ArtifactRetention::Tmp,
        expires_at_unix_ms: Some(10),
        ..make()
    };
    assert!(convert(tmp(), 10).is_err());
    assert_eq!(convert(tmp(), 9).unwrap().expires_at_unix_ms, Some(10));
}
