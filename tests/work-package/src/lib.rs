//! Unpublished wire-format experiment. No storage, registration or device access.
pub mod receipts;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, Read};

const MIB: usize = 1 << 20;
pub const CHUNK: usize = 256 * 1024;

#[derive(Debug, PartialEq, Eq, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Problem {
    InvalidManifest,
    UnsupportedKind,
    UnsupportedFormat,
    KindChanged,
    InvalidInventory,
    ContentMismatch,
    InvalidWork,
    UnsupportedRequirement,
    UnsupportedPermission,
    VersionOccupied,
}

pub type Result<T> = std::result::Result<T, Problem>;
use Problem::*;

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub path: String,
    pub media_type: String,
    pub size_bytes: usize,
    pub sha256: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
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

/// All envelope keys and values are restricted ASCII. Sort object keys recursively
/// to match the JS canonicalJson contract, independent of Rust field declaration order.
pub fn canonical_header(m: &Manifest) -> Result<Vec<u8>> {
    let value = serde_json::to_value(m).map_err(|_| InvalidManifest)?;
    serde_json::to_vec(&value).map_err(|_| InvalidManifest)
}

pub fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub type Files = BTreeMap<String, Vec<u8>>;
pub struct Verified {
    manifest: Manifest,
    files: Files,
    id: String,
}

type Check = fn(&Manifest, &Files) -> Result<()>;
pub struct Handler {
    pub kind: &'static str,
    pub version: u32,
    pub runtime: &'static str,
    pub check: Check,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && name.as_bytes()[0].is_ascii_lowercase()
        && !name.ends_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c))
}

fn valid_path(path: &str) -> bool {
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

impl Manifest {
    fn validate<'a>(&self, registry: &'a [Handler]) -> Result<&'a Handler> {
        if self.format != 1 {
            return Err(UnsupportedFormat);
        }
        if self.package_id.len() > 128
            || self.package_id.split(['.', '-']).any(|s| {
                s.is_empty()
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
            || !valid_name(&self.kind)
        {
            return Err(InvalidManifest);
        }
        if !registry.iter().any(|h| h.kind == self.kind) {
            return Err(UnsupportedKind);
        }
        let handler = registry
            .iter()
            .find(|h| h.kind == self.kind && h.version == self.kind_version)
            .ok_or(UnsupportedFormat)?;
        // The lab supports exactly one runtime requirement and no device grants.
        if self.requires != [handler.runtime] {
            return Err(UnsupportedRequirement);
        }
        if !self.permissions.is_empty() {
            return Err(UnsupportedPermission);
        }
        if !(1..=128).contains(&self.files.len())
            || !self.files.iter().any(|f| f.path == self.entry)
            || self.files.windows(2).any(|p| p[0].path >= p[1].path)
        {
            return Err(InvalidInventory);
        }
        let mut total = 0;
        let mut paths = std::collections::BTreeSet::new();
        for file in &self.files {
            if !valid_path(&file.path)
                || !paths.insert(file.path.to_ascii_lowercase())
                || !(1..=8 * MIB).contains(&file.size_bytes)
                || file.sha256.len() != 64
                || !file
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                || file.media_type.len() > 80
                || !file
                    .media_type
                    .split_once('/')
                    .is_some_and(|(a, b)| valid_name(a) && b.split('+').all(valid_name))
            {
                return Err(InvalidInventory);
            }
            total += file.size_bytes;
            if total > 32 * MIB {
                return Err(InvalidInventory);
            }
        }
        for path in &paths {
            if path
                .match_indices('/')
                .any(|(i, _)| paths.contains(&path[..i]))
            {
                return Err(InvalidInventory);
            }
        }
        Ok(handler)
    }
}

impl Verified {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// One bounded snapshot. Never reread a mutable staging path after validation.
    pub fn receive(mut source: impl Read, registry: &[Handler]) -> Result<Self> {
        let mut size = [0u8; 4];
        source.read_exact(&mut size).map_err(|_| InvalidManifest)?;
        let len = u32::from_be_bytes(size) as usize;
        if !(1..=256 * 1024).contains(&len) {
            return Err(InvalidManifest);
        }
        let mut raw = vec![0u8; len];
        source.read_exact(&mut raw).map_err(|_| InvalidManifest)?;
        let manifest: Manifest = serde_json::from_slice(&raw).map_err(|_| InvalidManifest)?;
        if canonical_header(&manifest)? != raw {
            return Err(InvalidManifest);
        }
        let handler = manifest.validate(registry)?;
        let mut files = Files::new();
        for file in &manifest.files {
            let mut bytes = vec![0; file.size_bytes];
            source.read_exact(&mut bytes).map_err(|_| ContentMismatch)?;
            if digest(&bytes) != file.sha256 {
                return Err(ContentMismatch);
            }
            files.insert(file.path.clone(), bytes);
        }
        if source.read(&mut [0]).map_err(|_| ContentMismatch)? != 0 {
            return Err(ContentMismatch);
        }
        (handler.check)(&manifest, &files)?;
        Ok(Self {
            manifest,
            files,
            id: digest(&raw),
        })
    }

    pub fn send(&self, mut sink: impl io::Write) -> io::Result<()> {
        // Fixture IPC only. The receiver separately exercises revocable client reads.
        for data in self.files.values() {
            for chunk in data.chunks(CHUNK) {
                sink.write_all(chunk)?;
            }
        }
        Ok(())
    }
}

type Versions = (String, BTreeMap<(String, String), String>);
#[derive(Default)]
pub struct Catalog {
    packages: BTreeMap<(String, String), Versions>,
}
impl Catalog {
    // The caller has already authenticated the namespace; links and listing
    // status never create another version of a release.
    pub fn record(
        &mut self,
        publisher: &str,
        channel: &str,
        version: &str,
        work: &Verified,
    ) -> Result<bool> {
        if publisher.is_empty() || channel.is_empty() || version.is_empty() {
            return Err(InvalidManifest);
        }
        let key = (publisher.to_owned(), work.manifest.package_id.clone());
        let (kind, versions) = self
            .packages
            .entry(key)
            .or_insert_with(|| (work.manifest.kind.clone(), BTreeMap::new()));
        if *kind != work.manifest.kind {
            return Err(KindChanged);
        }
        let key = (channel.to_owned(), version.to_owned());
        match versions.get(&key) {
            Some(id) if id == work.id() => Ok(false),
            Some(_) => Err(VersionOccupied),
            None => {
                versions.insert(key, work.id.clone());
                Ok(true)
            }
        }
    }
}

// Type-specific probes deliberately live outside the common verifier.
pub mod fixtures {
    use super::*;

    fn single(m: &Manifest, path: &str, media: &str) -> Result<()> {
        if m.files.len() != 1 || m.entry != path || m.files[0].media_type != media {
            return Err(InvalidWork);
        }
        Ok(())
    }
    fn panel(m: &Manifest, files: &Files) -> Result<()> {
        single(m, "panel.html", "text/html")?;
        let html = std::str::from_utf8(&files[&m.entry]).map_err(|_| InvalidWork)?;
        if html.trim().is_empty() || html.contains('\0') || html.len() > 1572864 {
            return Err(InvalidWork);
        }
        Ok(())
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Skin {
        package_id: String,
        entry: String,
        renderers: Vec<serde_json::Value>,
        files: Vec<Item>,
    }
    fn skin_media(file: &Item) -> bool {
        let Some((_, ext)) = file.path.rsplit_once('.') else {
            return false;
        };
        file.media_type
            == match ext.to_ascii_lowercase().as_str() {
                "mjs" => "text/javascript",
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "gif" => "image/gif",
                "svg" => "image/svg+xml",
                "webp" => "image/webp",
                "avif" => "image/avif",
                "ico" => "image/x-icon",
                "woff" => "font/woff",
                "woff2" => "font/woff2",
                "ttf" => "font/ttf",
                "otf" => "font/otf",
                "json" => "application/json",
                "txt" => "text/plain",
                _ => return false,
            }
    }
    fn skin(m: &Manifest, files: &Files) -> Result<()> {
        if m.files.iter().any(|i| !skin_media(i))
            || m.entry != "skin.json"
            || files[&m.entry].len() > 256 * 1024
            || m.files
                .iter()
                .find(|i| i.path == m.entry)
                .unwrap()
                .media_type
                != "application/json"
        {
            return Err(InvalidWork);
        }
        let s: Skin = serde_json::from_slice(&files[&m.entry]).map_err(|_| InvalidWork)?;
        let modules: Vec<_> = m
            .files
            .iter()
            .filter(|i| {
                i.path.to_ascii_lowercase().ends_with(".mjs") || i.media_type == "text/javascript"
            })
            .collect();
        if s.package_id != m.package_id
            || s.renderers.len() != 1
            || s.renderers[0]["id"].as_str().is_none_or(str::is_empty)
            || modules.len() != 1
            || modules[0].path != s.entry
            || !s.entry.ends_with(".mjs")
            || s.entry.contains('/')
            || modules[0].media_type != "text/javascript"
            || s.files
                .iter()
                .ne(m.files.iter().filter(|i| i.path != m.entry))
        {
            return Err(InvalidWork);
        }
        Ok(())
    }

    // A client-only copy of one color needs neither a compiler nor a card.
    fn palette(m: &Manifest, files: &Files) -> Result<()> {
        single(m, "accent.txt", "text/plain")?;
        let c = &files[&m.entry];
        if c.len() != 7 || c[0] != b'#' || !c[1..].iter().all(u8::is_ascii_hexdigit) {
            return Err(InvalidWork);
        }
        Ok(())
    }
    // Two fixed members of one set, not two selectable works.
    fn icons(m: &Manifest, _: &Files) -> Result<()> {
        if m.entry != "dark.png"
            || m.files.len() != 2
            || m.files[1].path != "light.png"
            || m.files.iter().any(|f| f.media_type != "image/png")
        {
            return Err(InvalidWork);
        }
        Ok(())
    }
    pub const REGISTRY: &[Handler] = &[
        Handler {
            kind: "panel",
            version: 1,
            runtime: "panel.v1",
            check: panel,
        },
        Handler {
            kind: "skin",
            version: 1,
            runtime: "card.v2",
            check: skin,
        },
        Handler {
            kind: "palette",
            version: 1,
            runtime: "appearance.v1",
            check: palette,
        },
        Handler {
            kind: "icons",
            version: 1,
            runtime: "icons.v1",
            check: icons,
        },
    ];
}
