//! Dynamic root-only scene cards. No persisted Card or business Group ownership.
use super::{valid_blueprint_id, MemberBinding};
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
}
impl CollectionScope {
    pub fn room_id(&self) -> Option<&str> {
        match self {
            Self::Space {} => None,
            Self::Room { room_id } => Some(room_id),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.room_id().is_some_and(|id| !valid_token(id)) {
            return Err("Invalid roomId".into());
        }
        Ok(())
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
    if !valid_blueprint_id(blueprint_id) || blueprint_id.chars().count() > 512 {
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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateCollectionInput {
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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateCollectionInput {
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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeleteCollectionInput {
    #[serde(deserialize_with = "canvas")]
    pub canvas_id: String,
    #[serde(deserialize_with = "revision")]
    pub expected_revision: i32,
    #[serde(deserialize_with = "token")]
    pub collection_id: String,
    pub root_draft: Option<CollectionRootDraft>,
    pub root_drafts: Option<Vec<CollectionRootDraft>>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionDevice {
    pub entity_id: String,
    pub name: String,
    pub primary_pattern: String,
    pub role: String,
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
#[serde(rename_all = "camelCase")]
pub struct CollectionRecommendationsOutput {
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
    pub roles: BTreeMap<String, Vec<MemberBinding>>,
    pub members: Vec<M>,
    pub available_devices: Vec<AvailableCollectionDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<CollectionProblem>,
}
