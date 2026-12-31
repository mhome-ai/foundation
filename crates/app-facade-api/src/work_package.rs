//! Work package v1. Independent of any compiler, deployment or renderer.
use serde::{Deserialize, Serialize};

const MIB: usize = 1 << 20;
pub const CHUNK: usize = 256 * 1024;

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub path: String,
    pub media_type: String,
    pub size_bytes: usize,
    pub sha256: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub package_id: String,
    pub kind: String,
    pub kind_version: u32,
    pub entry: String,
    pub requires: Vec<String>,
    pub permissions: Vec<String>,
    pub files: Vec<Item>,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && name.as_bytes()[0].is_ascii_lowercase()
        && !name.ends_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c))
}

pub fn valid_path(path: &str) -> bool {
    path.len() <= 512
        && !path
            .split('/')
            .next()
            .unwrap_or_default()
            .eq_ignore_ascii_case("manifest.json")
        && path.split('/').all(|part| {
            !part.is_empty()
                && part.len() <= 255
                && !part.starts_with('.')
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                && !matches!(
                    part.split('.')
                        .next()
                        .unwrap()
                        .to_ascii_uppercase()
                        .as_str(),
                    "NUL"
                        | "CON"
                        | "AUX"
                        | "PRN"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
}

pub fn valid_digest(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Manifest {
    pub fn valid(&self) -> bool {
        self.format == 1
            && self.kind_version > 0
            && valid_name(&self.kind)
            && self.package_id.len() <= 128
            && self.package_id.split(['.', '-']).all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
            && [&self.requires, &self.permissions].iter().all(|items| {
                items.len() <= 64
                    && items.iter().all(|s| valid_name(s))
                    && items.windows(2).all(|p| p[0] < p[1])
            })
            && self.files.iter().any(|f| f.path == self.entry)
            && valid_inventory(&self.files)
    }
}

pub fn valid_inventory(files: &[Item]) -> bool {
    if !(1..=128).contains(&files.len()) || files.windows(2).any(|p| p[0].path >= p[1].path) {
        return false;
    }
    let mut total = 0;
    let mut paths = std::collections::BTreeSet::new();
    let mut directories = std::collections::BTreeMap::new();
    for file in files {
        if !valid_path(&file.path)
            || !paths.insert(file.path.to_ascii_lowercase())
            || !(1..=8 * MIB).contains(&file.size_bytes)
            || !valid_digest(&file.sha256)
            || file.media_type.len() > 80
            || !file
                .media_type
                .split_once('/')
                .is_some_and(|(a, b)| valid_name(a) && b.split('+').all(valid_name))
        {
            return false;
        }
        for (i, _) in file.path.match_indices('/') {
            let dir = &file.path[..i];
            if directories
                .insert(dir.to_ascii_lowercase(), dir)
                .is_some_and(|prior| prior != dir)
            {
                return false;
            }
        }
        total += file.size_bytes;
        if total > 32 * MIB {
            return false;
        }
    }
    for path in &paths {
        if path
            .match_indices('/')
            .any(|(i, _)| paths.contains(&path[..i]))
        {
            return false;
        }
    }

    true
}

/// A live origin, scoped to an exact target and selection rather than an arbitrary historical build.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Origin {
    pub target: String,
    pub generation: u64,
    pub build_id: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    Environment {
        kind: String,
    },
    List {
        kind: Option<String>,
        name: Option<String>,
        target: Option<String>,
        modified_since: Option<i64>,
    },
    Usages {
        project_id: Option<String>,
        package_id: Option<String>,
        build_id: Option<String>,
        target: Option<String>,
        after: Option<String>,
    },
    SkinCard {
        target: String,
        pattern_id: Option<String>,
    },
    Validate {
        project_id: String,
        revision: u64,
        target: Option<String>,
        params: serde_json::Value,
    },
    Snapshot {
        #[serde(skip_serializing_if = "Option::is_none")]
        origin: Option<Origin>,
        project_id: String,
        revision: Option<u64>,
    },
    Source {
        #[serde(skip_serializing_if = "Option::is_none")]
        origin: Option<Origin>,
        project_id: String,
        revision: u64,
        path: String,
        offset: usize,
    },
    Upload {
        sha256: String,
        size_bytes: usize,
        offset: usize,
        data: String,
        #[serde(default)]
        reset: bool,
    },
    Save {
        #[serde(skip_serializing_if = "Option::is_none")]
        origin: Option<Origin>,
        request_id: String,
        project_id: Option<String>,
        base_revision: u64,
        kind: String,
        name: String,
        files: Vec<Item>,
    },
    Preview {
        #[serde(skip_serializing_if = "Option::is_none")]
        origin: Option<Origin>,
        request_id: String,
        project_id: String,
        revision: u64,
        target: String,
        generation: u64,
        params: serde_json::Value,
    },
    Job {
        build_id: String,
    },
    Stop {
        request_id: String,
        target: String,
        generation: u64,
        build_id: Option<String>,
    },
    Enable {
        request_id: String,
        target: String,
        generation: u64,
        build_id: String,
        digest: String,
    },
    Unbind {
        request_id: String,
        target: String,
        generation: u64,
    },
    Delete {
        request_id: String,
        project_id: String,
        base_revision: u64,
    },
    Status {
        target: String,
    },
    Resource {
        target: String,
        generation: u64,
        digest: String,
        path: String,
        offset: usize,
    },
}

impl Request {
    pub fn receipt(&self) -> Option<&str> {
        match self {
            Self::Save { request_id, .. }
            | Self::Preview { request_id, .. }
            | Self::Stop { request_id, .. }
            | Self::Enable { request_id, .. }
            | Self::Unbind { request_id, .. }
            | Self::Delete { request_id, .. } => Some(request_id),
            _ => None,
        }
    }
}

/// Local Panel parameters never enter the portable inventory.
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PanelParams {
    pub name: String,
    pub bindings: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct PanelDescriptor {
    pub slots: Vec<PanelSlot>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PanelSlot {
    pub name: String,
    pub capability_id: String,
}

/// A local application of a Skin. The renderer itself belongs to the artifact.
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SkinParams {
    pub pattern_id: String,
    pub config: serde_json::Map<String, serde_json::Value>,
}
