//! Presentation-only collections. They never create a business Group or entity.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const PRESENTATION_UPDATE: &str = "/app/dashboard/canvas/combo/presentation/update";
pub const COMMAND: &str = "/app/dashboard/canvas/collection/command";

/// Closed action admission policy. The command schema alone owns payload shapes.
pub const COLLECTION_CONTROLS_JSON: &str = include_str!("../contract/collection-controls.v1.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeControl {
    pub command: String,
    pub discovery: Option<String>,
    pub unsupported_reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlDisposition {
    pub actionable: BTreeMap<String, NativeControl>,
    pub skipped: BTreeMap<String, String>,
    pub preferred_pattern: Option<String>,
}

pub fn collection_controls() -> &'static HashMap<CollectionActionKind, ControlDisposition> {
    #[derive(Deserialize)]
    struct Table {
        actions: HashMap<CollectionActionKind, ControlDisposition>,
    }
    static TABLE: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    &TABLE
        .get_or_init(|| {
            serde_json::from_str(COLLECTION_CONTROLS_JSON).expect("embedded control policy")
        })
        .actions
}

/// Canonical collection cases shared by registry-only consumers.
pub const COLLECTION_CONFORMANCE_JSON: &str =
    include_str!("../fixtures/dashboard/collection-conformance.json");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cardinality {
    pub min: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<usize>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionInput {
    pub cardinality: Cardinality,
    pub blueprint_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_suppressed: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemberBinding {
    pub card_id: String,
    pub view_id: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollectionActionKind {
    SetPower,
    SetBrightness,
    SetCoverCommand,
    SetCoverPosition,
    TurnOffClimate,
    SetClimateTemperature,
    LockAll,
    PauseMedia,
    SetAudioMute,
}
impl From<&CollectionAction> for CollectionActionKind {
    fn from(action: &CollectionAction) -> Self {
        match action {
            CollectionAction::SetPower { .. } => Self::SetPower,
            CollectionAction::SetBrightness { .. } => Self::SetBrightness,
            CollectionAction::SetCoverCommand { .. } => Self::SetCoverCommand,
            CollectionAction::SetCoverPosition { .. } => Self::SetCoverPosition,
            CollectionAction::TurnOffClimate { .. } => Self::TurnOffClimate,
            CollectionAction::SetClimateTemperature { .. } => Self::SetClimateTemperature,
            CollectionAction::LockAll { .. } => Self::LockAll,
            CollectionAction::PauseMedia { .. } => Self::PauseMedia,
            CollectionAction::SetAudioMute { .. } => Self::SetAudioMute,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectionControlBinding {
    pub action: CollectionActionKind,
    pub role: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionBlueprint {
    pub blueprint_id: String,
    pub inputs: BTreeMap<String, CollectionInput>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub controls: Vec<CollectionControlBinding>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemberView {
    pub card_id: String,
    pub view_id: String,
    pub blueprint_id: String,
    #[serde(default)]
    pub group: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlueprintBinding {
    pub blueprint_id: String,
    pub roles: BTreeMap<String, Vec<MemberBinding>>,
}
impl CollectionBlueprint {
    pub fn role_for_action(&self, action: &CollectionAction) -> Option<&str> {
        let kind = CollectionActionKind::from(action);
        self.controls
            .iter()
            .find(|b| b.action == kind)
            .map(|b| b.role.as_str())
    }

    pub fn validate(&self) -> Result<(), String> {
        self.role_index().map(|_| ())
    }

    /// Dynamic collections can bind multiple views of a Card to one or more roles.
    pub fn ready(&self, roles: &BTreeMap<String, Vec<MemberBinding>>) -> bool {
        let mut all = HashSet::new();
        for (role, input) in &self.inputs {
            let cards: HashSet<_> = roles
                .get(role)
                .into_iter()
                .flatten()
                .map(|b| &b.card_id)
                .collect();
            if cards.len() < input.cardinality.min
                || input.cardinality.max.is_some_and(|m| cards.len() > m)
            {
                return false;
            }
            all.extend(cards);
        }
        all.len() >= 2
    }

    pub fn role_index(&self) -> Result<HashMap<&str, &str>, String> {
        let mut index = HashMap::new();
        let mut actions = HashSet::new();
        for binding in &self.controls {
            if !actions.insert(binding.action) || !self.inputs.contains_key(&binding.role) {
                return Err(format!(
                    "Duplicate action or unknown role: {:?}",
                    binding.action
                ));
            }
            let input = &self.inputs[&binding.role];
            if input.include_suppressed {
                return Err("Controlled role cannot include suppressed Blueprints".into());
            }
            if input.cardinality.max == Some(0) {
                return Err("Controlled role has zero capacity".into());
            }
            let policy = collection_controls()
                .get(&binding.action)
                .ok_or("Missing action policy")?;
            let mut actionable = false;
            for id in &input.blueprint_ids {
                if policy.actionable.contains_key(id) {
                    actionable = true;
                } else if !policy.skipped.contains_key(id) {
                    return Err(format!("Forbidden control {:?} for {id}", binding.action));
                }
            }
            if !actionable {
                return Err("Controlled role has no actionable pattern".into());
            }
        }
        if !valid_collection_blueprint_id(&self.blueprint_id) || self.inputs.is_empty() {
            return Err("Invalid Collection Blueprint identity or inputs".into());
        }
        let mut required = false;
        for (role, input) in &self.inputs {
            if !valid_role(role)
                || input.cardinality.min > i32::MAX as usize
                || input
                    .cardinality
                    .max
                    .is_some_and(|max| max < input.cardinality.min || max > i32::MAX as usize)
                || input.blueprint_ids.is_empty()
                || input.blueprint_ids.iter().any(|id| {
                    !valid_entity_blueprint_id(id)
                        || index.insert(id.as_str(), role.as_str()).is_some()
                })
            {
                return Err(format!("Invalid combo role: {role}"));
            }
            required |= input.cardinality.min > 0;
        }
        if !required {
            return Err("Combo needs a required role".into());
        }
        if self
            .inputs
            .values()
            .map(|i| i.cardinality.max.unwrap_or(2).min(2))
            .sum::<usize>()
            < 2
        {
            return Err("Collection must support at least two members".into());
        }
        Ok(index)
    }
}
fn valid_role(role: &str) -> bool {
    role.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && role.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub fn valid_collection_blueprint_id(id: &str) -> bool {
    valid_blueprint_id(id)
        && id.split('.').nth(2) == Some("collection")
        && id.split('.').nth(3).is_some()
}

fn valid_entity_blueprint_id(id: &str) -> bool {
    valid_blueprint_id(id) && !id.contains(".collection.") && !id.ends_with(".collection")
}

pub fn valid_blueprint_id(id: &str) -> bool {
    if id.chars().count() > 512 {
        return false;
    }
    let parts: Vec<_> = id.split('.').collect();
    parts.len() >= 3
        && parts.iter().enumerate().all(|(i, p)| {
            !p.is_empty()
                && (i >= 2 || p.as_bytes()[0].is_ascii_alphabetic())
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}
/// Unique full-coverage assignment, independent of observations/online status.
/// Disjoint roles give each member exactly one possible assignment per template.
pub fn match_blueprints(
    catalog: &[CollectionBlueprint],
    members: &[MemberView],
) -> Option<BlueprintBinding> {
    let mut cards = HashSet::new();
    if members.len() < 2
        || members.iter().any(|m| {
            m.group
                || m.card_id.trim().is_empty()
                || m.view_id.trim().is_empty()
                || !cards.insert(&m.card_id)
        })
    {
        return None;
    }
    let mut found = None;
    let mut identities = HashSet::new();
    'catalog: for blueprint in catalog {
        if !identities.insert(&blueprint.blueprint_id) {
            return None;
        }
        let index = blueprint.role_index().ok()?;
        let mut roles: HashMap<&str, Vec<MemberBinding>> = blueprint
            .inputs
            .keys()
            .map(|role| (role.as_str(), Vec::new()))
            .collect();
        for member in members {
            let Some(role) = index.get(member.blueprint_id.as_str()) else {
                continue 'catalog;
            };
            roles.get_mut(role)?.push(MemberBinding {
                card_id: member.card_id.clone(),
                view_id: member.view_id.clone(),
            });
        }
        for (role, input) in &blueprint.inputs {
            let count = roles[role.as_str()].len();
            if count < input.cardinality.min || input.cardinality.max.is_some_and(|max| count > max)
            {
                continue 'catalog;
            }
        }
        if found.is_some() {
            return None;
        }
        found = Some(BlueprintBinding {
            blueprint_id: blueprint.blueprint_id.clone(),
            roles: roles
                .into_iter()
                .filter(|(_, rows)| !rows.is_empty())
                .map(|(role, rows)| (role.to_owned(), rows))
                .collect(),
        });
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresentationMode {
    Grid,
    Fused,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub w: i32,
    pub h: i32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComboPresentation {
    pub mode: PresentationMode,
    pub blueprint_id: String,
    pub roles: BTreeMap<String, Vec<MemberBinding>>,
    pub grid_sizes: BTreeMap<String, Size>,
    pub fusion_sizes: BTreeMap<String, Size>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdatePresentationInput {
    #[serde(deserialize_with = "collection_panel::canvas")]
    pub canvas_id: String,
    #[serde(deserialize_with = "collection_panel::token")]
    pub combo_id: String,
    #[serde(deserialize_with = "collection_panel::revision")]
    pub expected_revision: i32,
    pub mode: PresentationMode,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CoverCommand {
    Open,
    Close,
    Stop,
}
fn brightness<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let value = f64::deserialize(d)?;
    if !value.is_finite() || !(1.0..=100.0).contains(&value) {
        return Err(serde::de::Error::custom(
            "Brightness must be between 1 and 100",
        ));
    }
    Ok(value)
}
fn cover_position<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let position = f64::deserialize(d)?;
    if !position.is_finite() || !(0.0..=100.0).contains(&position) {
        return Err(serde::de::Error::custom(
            "Position must be between 0 and 100",
        ));
    }
    Ok(position)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClimateSetpointTarget {
    Cooling,
    Heating,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemperatureUnit {
    C,
    F,
}
fn validate_temperature(temperature: f64, unit: TemperatureUnit) -> Result<(), String> {
    let bounds = match unit {
        TemperatureUnit::C => -50.0..=100.0,
        TemperatureUnit::F => -58.0..=212.0,
    };
    if temperature.is_finite() && bounds.contains(&temperature) {
        Ok(())
    } else {
        Err("Temperature is outside the supported unit range".into())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    deny_unknown_fields,
    try_from = "CollectionActionWire"
)]
pub enum CollectionAction {
    SetPower {
        power: bool,
    },
    SetBrightness {
        brightness: f64,
    },
    SetCoverCommand {
        command: CoverCommand,
    },
    SetCoverPosition {
        position: f64,
    },
    TurnOffClimate {},
    SetClimateTemperature {
        target: ClimateSetpointTarget,
        temperature: f64,
        unit: TemperatureUnit,
    },
    LockAll {},
    PauseMedia {},
    SetAudioMute {
        mute: bool,
    },
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum CollectionActionWire {
    SetPower {
        power: bool,
    },
    SetBrightness {
        #[serde(deserialize_with = "brightness")]
        brightness: f64,
    },
    SetCoverCommand {
        command: CoverCommand,
    },
    SetCoverPosition {
        #[serde(deserialize_with = "cover_position")]
        position: f64,
    },
    TurnOffClimate {},
    SetClimateTemperature {
        target: ClimateSetpointTarget,
        temperature: f64,
        unit: TemperatureUnit,
    },
    LockAll {},
    PauseMedia {},
    SetAudioMute {
        mute: bool,
    },
}
impl TryFrom<CollectionActionWire> for CollectionAction {
    type Error = String;
    fn try_from(wire: CollectionActionWire) -> Result<Self, Self::Error> {
        let action = match wire {
            CollectionActionWire::SetPower { power } => Self::SetPower { power },
            CollectionActionWire::SetBrightness { brightness } => {
                Self::SetBrightness { brightness }
            }
            CollectionActionWire::SetCoverCommand { command } => Self::SetCoverCommand { command },
            CollectionActionWire::SetCoverPosition { position } => {
                Self::SetCoverPosition { position }
            }
            CollectionActionWire::TurnOffClimate {} => Self::TurnOffClimate {},
            CollectionActionWire::SetClimateTemperature {
                target,
                temperature,
                unit,
            } => Self::SetClimateTemperature {
                target,
                temperature,
                unit,
            },
            CollectionActionWire::LockAll {} => Self::LockAll {},
            CollectionActionWire::PauseMedia {} => Self::PauseMedia {},
            CollectionActionWire::SetAudioMute { mute } => Self::SetAudioMute { mute },
        };
        if let Self::SetClimateTemperature {
            temperature, unit, ..
        } = action
        {
            validate_temperature(temperature, unit)?;
        }
        Ok(action)
    }
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCommandInput {
    pub canvas_id: String,
    pub item_id: String,
    #[serde(flatten)]
    pub command: CollectionAction,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberOutcome {
    Dispatched,
    Failed,
    Skipped,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemberCommandResult {
    pub card_id: String,
    pub view_id: String,
    pub entity_id: String,
    pub outcome: MemberOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutcome {
    Complete,
    Skipped,
    Partial,
    Failed,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionCommandOutput {
    pub space_id: String,
    pub canvas_id: String,
    pub item_id: String,
    pub outcome: CommandOutcome,
    pub members: Vec<MemberCommandResult>,
}

fn valid_command_id(id: &str) -> bool {
    let edge_ws = |c: char| c.is_whitespace() || c == '\u{FEFF}';
    !id.is_empty()
        && !id.starts_with(edge_ws)
        && !id.ends_with(edge_ws)
        && !id.chars().any(char::is_control)
        && !id.contains(['\u{2028}', '\u{2029}', '\u{FEFF}'])
        && id.chars().count() <= 512
}

impl<'de> Deserialize<'de> for CollectionCommandInput {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(
            tag = "action",
            rename_all = "camelCase",
            rename_all_fields = "camelCase",
            deny_unknown_fields
        )]
        enum Wire {
            SetPower {
                canvas_id: String,
                item_id: String,
                power: bool,
            },
            SetBrightness {
                canvas_id: String,
                item_id: String,
                #[serde(deserialize_with = "brightness")]
                brightness: f64,
            },
            SetCoverCommand {
                canvas_id: String,
                item_id: String,
                command: CoverCommand,
            },
            SetCoverPosition {
                canvas_id: String,
                item_id: String,
                #[serde(deserialize_with = "cover_position")]
                position: f64,
            },
            TurnOffClimate {
                canvas_id: String,
                item_id: String,
            },
            SetClimateTemperature {
                canvas_id: String,
                item_id: String,
                target: ClimateSetpointTarget,
                temperature: f64,
                unit: TemperatureUnit,
            },
            LockAll {
                canvas_id: String,
                item_id: String,
            },
            PauseMedia {
                canvas_id: String,
                item_id: String,
            },
            SetAudioMute {
                canvas_id: String,
                item_id: String,
                mute: bool,
            },
        }
        let input = match Wire::deserialize(deserializer)? {
            Wire::SetPower {
                canvas_id,
                item_id,
                power,
            } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::SetPower { power },
            },
            Wire::SetBrightness {
                canvas_id,
                item_id,
                brightness,
            } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::SetBrightness { brightness },
            },
            Wire::SetCoverCommand {
                canvas_id,
                item_id,
                command,
            } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::SetCoverCommand { command },
            },
            Wire::SetCoverPosition {
                canvas_id,
                item_id,
                position,
            } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::SetCoverPosition { position },
            },
            Wire::TurnOffClimate { canvas_id, item_id } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::TurnOffClimate {},
            },
            Wire::SetClimateTemperature {
                canvas_id,
                item_id,
                target,
                temperature,
                unit,
            } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::SetClimateTemperature {
                    target,
                    temperature,
                    unit,
                },
            },
            Wire::LockAll { canvas_id, item_id } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::LockAll {},
            },
            Wire::PauseMedia { canvas_id, item_id } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::PauseMedia {},
            },
            Wire::SetAudioMute {
                canvas_id,
                item_id,
                mute,
            } => Self {
                canvas_id,
                item_id,
                command: CollectionAction::SetAudioMute { mute },
            },
        };
        if input.canvas_id == "_"
            || !valid_command_id(&input.canvas_id)
            || !valid_command_id(&input.item_id)
        {
            return Err(serde::de::Error::custom(
                "Explicit non-blank canvasId and itemId are required",
            ));
        }
        if let CollectionAction::SetClimateTemperature {
            temperature, unit, ..
        } = input.command
        {
            validate_temperature(temperature, unit).map_err(serde::de::Error::custom)?;
        }
        Ok(input)
    }
}
#[path = "collection_panel.rs"]
mod collection_panel;
pub use collection_panel::*;

impl CommandOutcome {
    /// For an admitted action only. An empty optional role has no work to dispatch.
    pub fn from_members(members: impl IntoIterator<Item = MemberOutcome>) -> Self {
        let mut dispatched = false;
        let mut failed = false;
        for outcome in members {
            match outcome {
                MemberOutcome::Dispatched => dispatched = true,
                MemberOutcome::Failed => failed = true,
                MemberOutcome::Skipped => {}
            }
        }
        match (dispatched, failed) {
            (true, true) => Self::Partial,
            (true, false) => Self::Complete,
            (false, true) => Self::Failed,
            (false, false) => Self::Skipped,
        }
    }
}
