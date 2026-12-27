use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_ALIASES: usize = 16;
pub const MAX_VOICE_TRANSCRIPT_CHARS: usize = 500;
pub const MIN_VOICE_DURATION_MS: u64 = 3_000;
pub const MAX_VOICE_DURATION_MS: u64 = 30_000;
pub const MAX_VOICE_AUDIO_BYTES: usize = 10 * 1024 * 1024;

/// Immutable identity of comparable embeddings. Changing preprocessing requires a new id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmbeddingSpace {
    pub id: String,
    pub dimensions: u32,
    pub recognizer_sha256: String,
    pub preprocessing: String,
    pub normalized: bool,
    pub metric: String,
}
impl EmbeddingSpace {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.id.is_empty()
            || self.id.len() > 256
            || self.dimensions == 0
            || self.dimensions as usize > crate::MAX_VECTOR_DIMENSIONS
            || self.recognizer_sha256.len() != 64
            || !self
                .recognizer_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
            || self.preprocessing.is_empty()
            || self.preprocessing.len() > 1024
            || !self.normalized
            || self.metric != "cosine"
        {
            return Err("unsupported embedding contract");
        }
        Ok(())
    }
}
/// Naming state is independent of recognition certainty and never part of an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[serde(try_from = "String")]
pub enum PersonKind {
    Known,
    Unknown,
    Virtual,
}

impl TryFrom<String> for PersonKind {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "known" => Ok(Self::Known),
            "unknown" => Ok(Self::Unknown),
            "virtual" => Ok(Self::Virtual),
            _ => Err("invalid PersonKind"),
        }
    }
}

impl PersonKind {
    #[must_use]
    pub const fn is_formal(self) -> bool {
        matches!(self, Self::Known | Self::Virtual)
    }

    /// Physical persons (`known` or `unknown`) can participate in face clusters and galleries.
    #[must_use]
    pub const fn is_physical(self) -> bool {
        matches!(self, Self::Known | Self::Unknown)
    }
}

pub(crate) fn serialize_physical_kind<S>(
    kind: &PersonKind,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    if !kind.is_physical() {
        return Err(serde::ser::Error::custom(
            "virtual person cannot belong to a face cluster or gallery",
        ));
    }
    kind.serialize(serializer)
}

pub(crate) fn deserialize_physical_kind<'de, D>(deserializer: D) -> Result<PersonKind, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let kind = PersonKind::deserialize(deserializer)?;
    if !kind.is_physical() {
        return Err(serde::de::Error::custom(
            "virtual person cannot belong to a face cluster or gallery",
        ));
    }
    Ok(kind)
}

/// Formal profile kind accepted by `/app/person/create` and returned on formal profiles.
/// Profile kind is immutable after creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[serde(try_from = "String")]
pub enum FormalPersonKind {
    Known,
    Virtual,
}

impl TryFrom<String> for FormalPersonKind {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "known" => Ok(Self::Known),
            "virtual" => Ok(Self::Virtual),
            _ => Err("invalid FormalPersonKind"),
        }
    }
}

impl From<FormalPersonKind> for PersonKind {
    fn from(kind: FormalPersonKind) -> Self {
        match kind {
            FormalPersonKind::Known => Self::Known,
            FormalPersonKind::Virtual => Self::Virtual,
        }
    }
}

impl TryFrom<PersonKind> for FormalPersonKind {
    type Error = &'static str;

    fn try_from(kind: PersonKind) -> Result<Self, Self::Error> {
        match kind {
            PersonKind::Known => Ok(Self::Known),
            PersonKind::Virtual => Ok(Self::Virtual),
            PersonKind::Unknown => Err("unknown person is not a formal profile"),
        }
    }
}

fn valid_prefixed_uuid(value: &str, prefix: &str) -> bool {
    let Some(id) = value.strip_prefix(prefix) else {
        return false;
    };
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

/// Canonical Space-owned reference. Display labels and naming state may change.
pub fn valid_person_id(value: &str) -> bool {
    valid_prefixed_uuid(value, "h:")
}

/// Canonical Space-owned voice asset reference (`v:<lowercase-uuid>`).
pub fn valid_voice_asset_id(value: &str) -> bool {
    valid_prefixed_uuid(value, "v:")
}

/// Valid formal display label (name or alias): trimmed, non-empty, <= 80 Unicode scalars.
pub fn valid_name(value: &str) -> bool {
    !value.is_empty() && value == value.trim() && value.chars().count() <= MAX_NAME_CHARS
}

/// Case-insensitive scalar comparison key shared across Core and Cloud.
pub fn name_key(name: &str) -> String {
    fold_case(name.trim())
}

/// Unicode 16.0 default full case folding, shared with Cloud. Generated by
/// emitting "scalar casefold" for each nonidentity str.casefold() in Python 3.14.
/// Do not use locale-sensitive casing or normalize the original display labels.
pub fn fold_case(value: &str) -> String {
    use std::{collections::HashMap, sync::LazyLock};
    static FOLDS: LazyLock<HashMap<char, &str>> = LazyLock::new(|| {
        include_str!("casefold-16.txt")
            .lines()
            .map(|line| {
                let (scalar, folded) = line.split_once(' ').unwrap();
                (scalar.chars().next().unwrap(), folded)
            })
            .collect()
    });
    let mut key = String::with_capacity(value.len());
    for c in value.chars() {
        if let Some(folded) = FOLDS.get(&c) {
            key.push_str(folded);
        } else {
            key.push(c);
        }
    }
    key
}

/// Validate a formal person's alias list against its primary `name`.
pub fn valid_aliases(name: &str, aliases: &[String]) -> bool {
    if !valid_name(name) || aliases.len() > MAX_ALIASES {
        return false;
    }
    let mut seen = HashSet::with_capacity(aliases.len() + 1);
    seen.insert(name_key(name));
    aliases
        .iter()
        .all(|alias| valid_name(alias) && seen.insert(name_key(alias)))
}

/// Validate voice reference transcript text: trimmed, non-empty, <= 500 Unicode scalars.
pub fn valid_voice_transcript(value: &str) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.chars().count() <= MAX_VOICE_TRANSCRIPT_CHARS
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub kind: PersonKind,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub short_code: String,
    pub revision: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}
/// A user-facing face group; retained recognition evidence stays private to Core.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceCluster {
    pub id: String,
    pub person_id: String,
    pub name: String,
    #[serde(
        serialize_with = "serialize_physical_kind",
        deserialize_with = "deserialize_physical_kind"
    )]
    pub kind: PersonKind,
    pub revision: String,
    pub representative_sample_id: String,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enums_require_wire_strings() {
        for invalid in [
            serde_json::json!({"virtual":null}),
            serde_json::json!({"known":null}),
            serde_json::json!(0),
            serde_json::json!(["known"]),
        ] {
            assert!(serde_json::from_value::<FormalPersonKind>(invalid.clone()).is_err());
            assert!(serde_json::from_value::<PersonKind>(invalid).is_err());
        }
        assert!(serde_json::from_value::<crate::LearningOutcome>(
            serde_json::json!({"retained":null})
        )
        .is_err());
        assert!(serde_json::from_value::<crate::PersonDecision>(
            serde_json::json!({"status":{"stranger":null}})
        )
        .is_err());
        assert_eq!(
            serde_json::from_str::<FormalPersonKind>(r#""virtual""#).unwrap(),
            FormalPersonKind::Virtual
        );
    }

    #[test]
    fn shared_full_case_folding() {
        for line in include_str!("../contract/casefold-cases.txt").lines() {
            let (label, expected) = line.split_once(' ').unwrap();
            assert_eq!(name_key(label), expected);
            assert!(!valid_aliases(label, &[expected.into()]));
            assert!(!valid_aliases("Other", &[label.into(), expected.into()]));
        }
    }

    #[test]
    fn identity_format_is_independent_of_name_and_kind() {
        let id = "h:12345678-1234-4abc-8abc-123456789abc";
        assert!(valid_person_id(id));
        assert!(valid_voice_asset_id(
            "v:12345678-1234-4abc-8abc-123456789abc"
        ));
        assert!(!valid_voice_asset_id(id));
        for invalid in [
            "h:AC2F",
            "p:12345678-1234-4abc-8abc-123456789abc",
            "h:12345678-1234-4ABC-8abc-123456789abc",
            "h:12345678-1234-4abc-8abc-123456789abc-extra",
        ] {
            assert!(!valid_person_id(invalid), "{invalid}");
        }
        let mut person = Person {
            id: id.into(),
            name: "Stranger AC2F".into(),
            short_code: "AC2F".into(),
            kind: PersonKind::Unknown,
            aliases: Vec::new(),
            revision: "1".into(),
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        assert!(!person.kind.is_formal());
        person.name = "Alice".into();
        person.kind = PersonKind::Known;
        person.aliases = vec!["Ali".into()];
        assert!(person.kind.is_formal());
        assert_eq!(person.id, id);
        assert_eq!(person.aliases, ["Ali"]);

        person.kind = PersonKind::Virtual;
        assert!(person.kind.is_formal());
        assert!(!person.kind.is_physical());
        assert!(PersonKind::Known.is_physical());
        assert!(PersonKind::Unknown.is_physical());
        assert_eq!(
            FormalPersonKind::try_from(PersonKind::Virtual),
            Ok(FormalPersonKind::Virtual)
        );
        assert!(FormalPersonKind::try_from(PersonKind::Unknown).is_err());

        assert!(serde_json::from_value::<FaceCluster>(serde_json::json!({
            "id": "c1",
            "personId": id,
            "name": "Bot",
            "kind": "virtual",
            "revision": "1",
            "representativeSampleId": "s1"
        }))
        .is_err());
        assert!(
            serde_json::from_value::<crate::GalleryEntry>(serde_json::json!({
                "clusterId": "c1",
                "personId": id,
                "kind": "virtual",
                "centroid": [1.0, 0.0],
                "exemplars": []
            }))
            .is_err()
        );
        assert!(serde_json::to_value(FaceCluster {
            id: "c1".into(),
            person_id: id.into(),
            name: "Bot".into(),
            kind: PersonKind::Virtual,
            revision: "1".into(),
            representative_sample_id: "s1".into(),
        })
        .is_err());
        assert!(serde_json::to_value(crate::GalleryEntry {
            provisional: false,
            cluster_id: "c1".into(),
            person_id: id.into(),
            kind: PersonKind::Virtual,
            centroid: vec![1.0, 0.0],
            exemplars: vec![],
        })
        .is_err());

        // Legacy stored Person JSON without `aliases` deserializes cleanly.
        let legacy: Person = serde_json::from_value(serde_json::json!({
            "id": id,
            "name": "Alice",
            "kind": "known",
            "shortCode": "",
            "revision": "1",
            "createdAtMs": 1,
            "updatedAtMs": 1
        }))
        .unwrap();
        assert!(legacy.aliases.is_empty());
    }

    #[test]
    fn alias_and_transcript_validation_enforce_bounds_and_uniqueness() {
        assert!(valid_aliases("妈妈", &["老妈".into(), "Mom".into()]));
        assert!(!valid_aliases("妈妈", &["妈妈".into()]));
        assert!(!valid_aliases("Alice", &["alice".into()]));
        assert!(!valid_aliases("Alice", &["Ali".into(), "ali".into()]));
        assert!(!valid_aliases("Alice", &[" Ali".into()]));
        assert!(!valid_aliases(
            "Alice",
            &(0..=MAX_ALIASES)
                .map(|i| format!("Alias {i}"))
                .collect::<Vec<_>>()
        ));
        assert!(valid_voice_transcript("今天天气真好"));
        assert!(!valid_voice_transcript(""));
        assert!(!valid_voice_transcript(" padded "));
        assert!(!valid_voice_transcript(
            &"a".repeat(MAX_VOICE_TRANSCRIPT_CHARS + 1)
        ));
    }
}
