//! Presentation-only collections. They never create a business Group or entity.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const PRESENTATION_UPDATE: &str = "/app/dashboard/canvas/composition/presentation/update";
pub const COMMAND: &str = "/app/dashboard/canvas/composition/command";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cardinality {
    pub min: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<usize>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompositionInput {
    pub cardinality: Cardinality,
    pub blueprint_ids: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemberBinding {
    pub card_id: String,
    pub view_id: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompositionBlueprint {
    pub blueprint_id: String,
    pub inputs: BTreeMap<String, CompositionInput>,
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
impl CompositionBlueprint {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_blueprint_id(&self.blueprint_id) || self.inputs.is_empty() {
            return Err("Invalid Collection Blueprint identity or inputs".into());
        }
        let mut required = false;
        for (role, input) in &self.inputs {
            if role.is_empty()
                || !role.as_bytes()[0].is_ascii_lowercase()
                || !role.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || input
                    .cardinality
                    .max
                    .is_some_and(|max| max < input.cardinality.min)
                || input.blueprint_ids.is_empty()
                || input.blueprint_ids.iter().any(|id| !valid_blueprint_id(id))
                || input.blueprint_ids.iter().collect::<BTreeSet<_>>().len()
                    != input.blueprint_ids.len()
            {
                return Err(format!("Invalid composition role: {role}"));
            }
            required |= input.cardinality.min > 0;
        }
        if !required {
            return Err("Composition needs a required role".into());
        }
        Ok(())
    }
}
pub fn valid_blueprint_id(id: &str) -> bool {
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
/// Search is bounded for author-defined overlapping roles; uncertainty keeps Grid.
pub fn match_blueprints(
    catalog: &[CompositionBlueprint],
    members: &[MemberView],
) -> Option<BlueprintBinding> {
    if members.len() < 2
        || members
            .iter()
            .any(|m| m.group || m.card_id.trim().is_empty() || m.view_id.trim().is_empty())
        || members
            .iter()
            .map(|m| &m.card_id)
            .collect::<BTreeSet<_>>()
            .len()
            != members.len()
    {
        return None;
    }
    let mut found = None;
    let mut identities = BTreeSet::new();
    for blueprint in catalog {
        if !identities.insert(&blueprint.blueprint_id) || blueprint.validate().is_err() {
            return None;
        }
        let roles: Vec<_> = blueprint.inputs.iter().collect();
        let candidates: Vec<Vec<usize>> = members
            .iter()
            .map(|m| {
                roles
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, r))| r.blueprint_ids.contains(&m.blueprint_id))
                    .map(|(i, _)| i)
                    .collect()
            })
            .collect();
        if candidates.iter().any(Vec::is_empty) {
            continue;
        }
        // Solve forced roles without recursion (the initial catalog is entirely disjoint).
        if candidates.iter().all(|c| c.len() == 1) {
            let mut result: BTreeMap<String, Vec<MemberBinding>> = roles
                .iter()
                .map(|(name, _)| ((*name).clone(), vec![]))
                .collect();
            for (m, c) in members.iter().zip(&candidates) {
                result.get_mut(roles[c[0]].0).unwrap().push(MemberBinding {
                    card_id: m.card_id.clone(),
                    view_id: m.view_id.clone(),
                });
            }
            if roles.iter().any(|(name, r)| {
                result[*name].len() < r.cardinality.min
                    || r.cardinality
                        .max
                        .is_some_and(|max| result[*name].len() > max)
            }) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(BlueprintBinding {
                blueprint_id: blueprint.blueprint_id.clone(),
                roles: result,
            });
            continue;
        }
        if members.len() > 256 {
            return None;
        }
        let mut solutions = Vec::new();
        let mut budget = 10_000;
        assign(
            0,
            &candidates,
            &roles,
            &mut vec![0; roles.len()],
            &mut vec![],
            &mut solutions,
            &mut budget,
        );
        if budget == 0 || solutions.len() > 1 {
            return None;
        }
        if let Some(solution) = solutions.pop() {
            if found.is_some() {
                return None;
            }
            let mut result: BTreeMap<String, Vec<MemberBinding>> = roles
                .iter()
                .map(|(name, _)| ((*name).clone(), vec![]))
                .collect();
            for (m, index) in members.iter().zip(solution) {
                result.get_mut(roles[index].0).unwrap().push(MemberBinding {
                    card_id: m.card_id.clone(),
                    view_id: m.view_id.clone(),
                });
            }
            found = Some(BlueprintBinding {
                blueprint_id: blueprint.blueprint_id.clone(),
                roles: result,
            });
        }
    }
    found
}
fn assign(
    index: usize,
    candidates: &[Vec<usize>],
    roles: &[(&String, &CompositionInput)],
    counts: &mut Vec<usize>,
    chosen: &mut Vec<usize>,
    solutions: &mut Vec<Vec<usize>>,
    budget: &mut usize,
) {
    if *budget == 0 || solutions.len() > 1 {
        return;
    }
    *budget -= 1;
    if index == candidates.len() {
        if roles
            .iter()
            .enumerate()
            .all(|(i, (_, r))| counts[i] >= r.cardinality.min)
        {
            solutions.push(chosen.clone());
        }
        return;
    }
    for (i, (_, r)) in roles.iter().enumerate() {
        if counts[i]
            + candidates[index..]
                .iter()
                .filter(|c| c.contains(&i))
                .count()
            < r.cardinality.min
        {
            return;
        }
    }
    for role in &candidates[index] {
        if roles[*role]
            .1
            .cardinality
            .max
            .is_some_and(|max| counts[*role] >= max)
        {
            continue;
        }
        counts[*role] += 1;
        chosen.push(*role);
        assign(
            index + 1,
            candidates,
            roles,
            counts,
            chosen,
            solutions,
            budget,
        );
        chosen.pop();
        counts[*role] -= 1;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresentationMode {
    Grid,
    Blueprint,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub w: i32,
    pub h: i32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompositionPresentation {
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
    pub composition_id: String,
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
pub struct CompositionCommandInput {
    pub canvas_id: String,
    pub composition_id: String,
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
pub struct CompositionCommandOutput {
    pub space_id: String,
    pub canvas_id: String,
    pub composition_id: String,
    pub outcome: CommandOutcome,
    pub members: Vec<MemberCommandResult>,
}

fn valid_command_id(id: &str) -> bool {
    let edge_ws = |c: char| c.is_whitespace() || c == '\u{FEFF}';
    !id.is_empty()
        && !id.starts_with(edge_ws)
        && !id.ends_with(edge_ws)
        && !id.contains(['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}', '\u{FEFF}'])
        && id.chars().count() <= 512
}

impl<'de> Deserialize<'de> for CompositionCommandInput {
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
                composition_id: String,
                power: bool,
            },
            SetBrightness {
                canvas_id: String,
                composition_id: String,
                #[serde(deserialize_with = "brightness")]
                brightness: f64,
            },
            SetCoverCommand {
                canvas_id: String,
                composition_id: String,
                command: CoverCommand,
            },
            SetCoverPosition {
                canvas_id: String,
                composition_id: String,
                #[serde(deserialize_with = "cover_position")]
                position: f64,
            },
            TurnOffClimate {
                canvas_id: String,
                composition_id: String,
            },
            SetClimateTemperature {
                canvas_id: String,
                composition_id: String,
                target: ClimateSetpointTarget,
                temperature: f64,
                unit: TemperatureUnit,
            },
            LockAll {
                canvas_id: String,
                composition_id: String,
            },
            PauseMedia {
                canvas_id: String,
                composition_id: String,
            },
            SetAudioMute {
                canvas_id: String,
                composition_id: String,
                mute: bool,
            },
        }
        let input = match Wire::deserialize(deserializer)? {
            Wire::SetPower {
                canvas_id,
                composition_id,
                power,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::SetPower { power },
            },
            Wire::SetBrightness {
                canvas_id,
                composition_id,
                brightness,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::SetBrightness { brightness },
            },
            Wire::SetCoverCommand {
                canvas_id,
                composition_id,
                command,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::SetCoverCommand { command },
            },
            Wire::SetCoverPosition {
                canvas_id,
                composition_id,
                position,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::SetCoverPosition { position },
            },
            Wire::TurnOffClimate {
                canvas_id,
                composition_id,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::TurnOffClimate {},
            },
            Wire::SetClimateTemperature {
                canvas_id,
                composition_id,
                target,
                temperature,
                unit,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::SetClimateTemperature {
                    target,
                    temperature,
                    unit,
                },
            },
            Wire::LockAll {
                canvas_id,
                composition_id,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::LockAll {},
            },
            Wire::PauseMedia {
                canvas_id,
                composition_id,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::PauseMedia {},
            },
            Wire::SetAudioMute {
                canvas_id,
                composition_id,
                mute,
            } => Self {
                canvas_id,
                composition_id,
                command: CollectionAction::SetAudioMute { mute },
            },
        };
        if input.canvas_id == "_"
            || !valid_command_id(&input.canvas_id)
            || !valid_command_id(&input.composition_id)
        {
            return Err(serde::de::Error::custom(
                "Explicit non-blank canvasId and compositionId are required",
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
