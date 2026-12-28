//! Dynamic root-only scene cards. No persisted Card or business Group ownership.
use super::{
    valid_collection_blueprint_id, CollectionControlBinding, CollectionInput, MemberBinding,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const COLLECTION_RECOMMENDATIONS: &str = "/app/dashboard/canvas/collection/recommendations/get";
pub const COLLECTION_CREATE: &str = "/app/dashboard/canvas/collection/create";
pub const COLLECTION_UPDATE: &str = "/app/dashboard/canvas/collection/update";
pub const COLLECTION_DELETE: &str = "/app/dashboard/canvas/collection/delete";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum CollectionScope {
    Space {},
    Room {
        #[serde(deserialize_with = "token")]
        room_id: String,
    },
    Rooms {
        #[serde(deserialize_with = "rooms")]
        room_ids: Vec<String>,
    },
}
fn rooms<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    canonical_rooms(&Vec::<String>::deserialize(d)?).map_err(serde::de::Error::custom)
}
fn canonical_rooms(ids: &[String]) -> Result<Vec<String>, String> {
    let mut sorted = ids.to_vec();
    sorted.sort();
    if sorted.len() < 2
        || sorted.windows(2).any(|pair| pair[0] == pair[1])
        || sorted.iter().any(|id| !valid_token(id))
    {
        return Err("roomIds requires at least two distinct valid room IDs".into());
    }
    Ok(sorted)
}
impl CollectionScope {
    pub fn room_id(&self) -> Option<&str> {
        match self {
            Self::Space {} | Self::Rooms { .. } => None,
            Self::Room { room_id } => Some(room_id),
        }
    }
    pub fn room_ids(&self) -> &[String] {
        match self {
            Self::Space {} => &[],
            Self::Room { room_id } => std::slice::from_ref(room_id),
            Self::Rooms { room_ids } => room_ids,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Room { room_id } if !valid_token(room_id) => Err("Invalid roomId".into()),
            Self::Rooms { room_ids } => canonical_rooms(room_ids).map(|_| ()),
            _ => Ok(()),
        }
    }
}
fn valid_token(value: &str) -> bool {
    super::valid_command_id(value)
}
pub(super) fn token<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = String::deserialize(d)?;
    if !valid_token(&value) {
        return Err(serde::de::Error::custom("Expected a non-blank identity"));
    }
    Ok(value)
}
pub(super) fn canvas<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let id = token(d)?;
    if id == "_" {
        return Err(serde::de::Error::custom("Invalid canvasId"));
    }
    Ok(id)
}
fn optional_canvas<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let id = Option::<String>::deserialize(d)?;
    if id.as_ref().is_some_and(|v| v == "_" || !valid_token(v)) {
        return Err(serde::de::Error::custom("Invalid canvasId"));
    }
    Ok(id)
}
pub(super) fn revision<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
    let rev = i32::deserialize(d)?;
    if !(0..i32::MAX).contains(&rev) {
        return Err(serde::de::Error::custom("Invalid expectedRevision"));
    }
    Ok(rev)
}
fn exclusions<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    normalize_exclusions(&Vec::<String>::deserialize(d)?).map_err(serde::de::Error::custom)
}
fn optional_exclusions<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<String>>, D::Error> {
    Option::<Vec<String>>::deserialize(d)?
        .map(|ids| normalize_exclusions(&ids))
        .transpose()
        .map_err(serde::de::Error::custom)
}
pub fn normalize_exclusions(ids: &[String]) -> Result<Vec<String>, String> {
    let sorted: BTreeSet<_> = ids.iter().cloned().collect();
    if ids.iter().any(|id| !valid_token(id)) || sorted.len() != ids.len() {
        return Err("excludeEntityIds must contain unique non-blank identities".into());
    }
    Ok(sorted.into_iter().collect())
}
pub fn validate_collection_rule(
    blueprint_id: &str,
    scope: &CollectionScope,
    excluded: &[String],
) -> Result<(), String> {
    if !valid_collection_blueprint_id(blueprint_id) {
        return Err("Invalid Blueprint ID".into());
    }
    scope.validate()?;
    normalize_exclusions(excluded)?;
    Ok(())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectionRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionItemRect {
    pub item_id: String,
    pub layout: CollectionRect,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionRootDraft {
    pub layout_size: String,
    pub items: Vec<CollectionItemRect>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionRecommendationsInput {
    #[serde(default, deserialize_with = "optional_canvas")]
    pub canvas_id: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateCollectionInput {
    pub canvas_id: String,
    pub expected_revision: i32,
    pub blueprint_id: String,
    pub scope: CollectionScope,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_entity_ids: Vec<String>,
    pub root_draft: Option<CollectionRootDraft>,
    pub root_drafts: Option<Vec<CollectionRootDraft>>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(
    rename_all = "camelCase",
    remote = "CreateCollectionInput",
    deny_unknown_fields
)]
struct RawCreateCollectionInput {
    #[serde(deserialize_with = "canvas")]
    pub canvas_id: String,
    #[serde(deserialize_with = "revision")]
    pub expected_revision: i32,
    pub blueprint_id: String,
    pub scope: CollectionScope,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "exclusions")]
    pub exclude_entity_ids: Vec<String>,
    pub root_draft: Option<CollectionRootDraft>,
    pub root_drafts: Option<Vec<CollectionRootDraft>>,
}
impl<'de> Deserialize<'de> for CreateCollectionInput {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let input = RawCreateCollectionInput::deserialize(deserializer)?;
        validate_collection_rule(&input.blueprint_id, &input.scope, &input.exclude_entity_ids)
            .map_err(serde::de::Error::custom)?;
        validate_drafts(
            input.title.as_deref(),
            &input.root_draft,
            &input.root_drafts,
        )
        .map_err(serde::de::Error::custom)?;
        Ok(input)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateCollectionInput {
    pub canvas_id: String,
    pub expected_revision: i32,
    pub collection_id: String,
    pub title: Option<String>,
    pub scope: Option<CollectionScope>,
    pub exclude_entity_ids: Option<Vec<String>>,
    pub root_draft: Option<CollectionRootDraft>,
    pub root_drafts: Option<Vec<CollectionRootDraft>>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(
    rename_all = "camelCase",
    remote = "UpdateCollectionInput",
    deny_unknown_fields
)]
struct RawUpdateCollectionInput {
    #[serde(deserialize_with = "canvas")]
    pub canvas_id: String,
    #[serde(deserialize_with = "revision")]
    pub expected_revision: i32,
    #[serde(deserialize_with = "token")]
    pub collection_id: String,
    pub title: Option<String>,
    pub scope: Option<CollectionScope>,
    #[serde(default, deserialize_with = "optional_exclusions")]
    pub exclude_entity_ids: Option<Vec<String>>,
    pub root_draft: Option<CollectionRootDraft>,
    pub root_drafts: Option<Vec<CollectionRootDraft>>,
}
impl<'de> Deserialize<'de> for UpdateCollectionInput {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let input = RawUpdateCollectionInput::deserialize(deserializer)?;

        validate_drafts(
            input.title.as_deref(),
            &input.root_draft,
            &input.root_drafts,
        )
        .map_err(serde::de::Error::custom)?;
        Ok(input)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeleteCollectionInput {
    pub canvas_id: String,
    pub expected_revision: i32,
    pub collection_id: String,
    pub root_draft: Option<CollectionRootDraft>,
    pub root_drafts: Option<Vec<CollectionRootDraft>>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(
    rename_all = "camelCase",
    remote = "DeleteCollectionInput",
    deny_unknown_fields
)]
struct RawDeleteCollectionInput {
    #[serde(deserialize_with = "canvas")]
    pub canvas_id: String,
    #[serde(deserialize_with = "revision")]
    pub expected_revision: i32,
    #[serde(deserialize_with = "token")]
    pub collection_id: String,
    pub root_draft: Option<CollectionRootDraft>,
    pub root_drafts: Option<Vec<CollectionRootDraft>>,
}
impl<'de> Deserialize<'de> for DeleteCollectionInput {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let input = RawDeleteCollectionInput::deserialize(deserializer)?;

        validate_drafts(None, &input.root_draft, &input.root_drafts)
            .map_err(serde::de::Error::custom)?;
        Ok(input)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[serde(try_from = "RawCollectionDeviceMatch")]
pub struct CollectionDeviceMatch {
    pub role: String,
    pub blueprint_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawCollectionDeviceMatch {
    role: String,
    blueprint_id: String,
}

impl TryFrom<RawCollectionDeviceMatch> for CollectionDeviceMatch {
    type Error = &'static str;

    fn try_from(raw: RawCollectionDeviceMatch) -> Result<Self, Self::Error> {
        if !super::valid_role(&raw.role) || !super::valid_entity_blueprint_id(&raw.blueprint_id) {
            return Err("Expected canonical role and entity Blueprint ID");
        }
        Ok(Self {
            role: raw.role,
            blueprint_id: raw.blueprint_id,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionDevice {
    #[serde(deserialize_with = "non_empty_entity_id")]
    pub entity_id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_name: Option<String>,
    /// First surviving display view before collection role filtering.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_blueprint_id: Option<String>,
    /// Eligible display views in catalog (rank, blueprint ID) order.
    #[serde(deserialize_with = "device_matches")]
    pub matches: Vec<CollectionDeviceMatch>,
}

fn non_empty_entity_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let id = String::deserialize(d)?;
    if id.is_empty() {
        return Err(serde::de::Error::custom("Expected non-empty entityId"));
    }
    Ok(id)
}

fn device_matches<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<CollectionDeviceMatch>, D::Error> {
    let rows = Vec::<CollectionDeviceMatch>::deserialize(d)?;
    let mut seen = BTreeSet::new();
    if rows.is_empty() || rows.iter().any(|m| !seen.insert(&m.blueprint_id)) {
        return Err(serde::de::Error::custom(
            "Expected distinct entity Blueprint matches",
        ));
    }
    Ok(rows)
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableCollectionDevice {
    #[serde(flatten)]
    pub device: CollectionDevice,
    pub excluded: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRecommendation {
    pub blueprint_id: String,
    pub scope: CollectionScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_name: Option<String>,
    pub suggested_title: String,
    pub matched_devices: Vec<CollectionDevice>,
    pub already_on_canvas: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionBlueprintDefinition {
    pub inputs: BTreeMap<String, CollectionInput>,
    pub controls: Vec<CollectionControlBinding>,
}

pub type CollectionDefinitions = BTreeMap<String, CollectionBlueprintDefinition>;

/// Response-only collection fields on a Canvas content read. Flatten alongside the
/// engine's own Canvas and Card types. Never flatten into a layout document.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasContentCollections {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub collection_definitions: CollectionDefinitions,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRecommendationsOutput {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub collection_definitions: CollectionDefinitions,
    pub space_id: String,
    pub recommendations: Vec<CollectionRecommendation>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollectionStatus {
    Ready,
    Insufficient,
    Unavailable,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionProblem {
    pub code: String,
    pub message: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedCollection<M = serde_json::Value> {
    pub status: CollectionStatus,
    pub blueprint_id: String,
    pub scope: CollectionScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub room_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_room_ids: Vec<String>,
    pub roles: BTreeMap<String, Vec<MemberBinding>>,
    pub members: Vec<M>,
    pub available_devices: Vec<AvailableCollectionDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<CollectionProblem>,
}

fn validate_drafts(
    title: Option<&str>,
    draft: &Option<CollectionRootDraft>,
    drafts: &Option<Vec<CollectionRootDraft>>,
) -> Result<(), &'static str> {
    if title.is_some_and(|t| t.chars().count() > 512) {
        return Err("Title exceeds 512 characters");
    }
    if (draft.is_some() && drafts.is_some()) || drafts.as_ref().is_some_and(|d| d.len() > 3) {
        return Err("Supply one rootDraft or at most three rootDrafts");
    }
    Ok(())
}
