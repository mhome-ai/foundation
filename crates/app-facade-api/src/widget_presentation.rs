//! Bounded, type-specific Widget reads for App presentation.
use crate::resource_read::ResourceIdsInput;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const CONFORMANCE: &str = include_str!("../fixtures/widget-presentation.v1.json");

pub const LIST: &str = "/app/presentation/widget/list";
pub const NAMES: &str = "/app/presentation/widget/names/get";
pub const DEFAULTS: &str = "/app/presentation/widget/defaults/get";

/// Canonical Data Widget data types accepted by standalone and Dashboard creation.
pub const DATA_WIDGET_TYPES: &[&str] = &[
    "Number",
    "Bool",
    "String",
    "Temperature",
    "TemperatureDiff",
    "Duration",
    "Weight",
    "Length",
    "Speed",
    "DateGeneral",
    "TimeGeneral",
    "Timestamp",
];

/// Optional Data Widget constraint/preference fields clearable via `clearFields`.
pub const DATA_WIDGET_CLEARABLE_FIELDS: &[&str] = &["min", "max", "step", "unit"];

/// Canonical unit codes permitted for a NumberUnit Data Widget family.
pub fn number_unit_codes(data_type: &str) -> Option<&'static [&'static str]> {
    match data_type {
        "Duration" => Some(&["ms", "sec", "min", "hour", "day"]),
        "Temperature" => Some(&["C", "F", "K"]),
        "TemperatureDiff" => Some(&["dC", "dF", "dK"]),
        "Weight" => Some(&["g", "kg", "mg", "oz", "lb"]),
        "Length" => Some(&["m", "cm", "km", "mm", "inch", "foot", "yard", "mile"]),
        "Speed" => Some(&["kmh", "mph"]),
        _ => None,
    }
}

/// Deterministic fallback unit code when neither a current value nor `unit` preference is set.
pub fn default_number_unit(data_type: &str) -> Option<&'static str> {
    match data_type {
        "Duration" => Some("min"),
        "Temperature" => Some("C"),
        "TemperatureDiff" => Some("dC"),
        "Weight" => Some("g"),
        "Length" => Some("cm"),
        "Speed" => Some("kmh"),
        _ => None,
    }
}

/// True iff `data_type` is a NumberUnit family and `unit` is a canonical unit code of that family.
pub fn is_valid_number_unit(data_type: &str, unit: &str) -> bool {
    number_unit_codes(data_type).is_some_and(|codes| codes.contains(&unit))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetType {
    Data,
    Button,
    Circadian,
}
impl WidgetType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Button => "button",
            Self::Circadian => "circadian",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    pub r#type: WidgetType,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultsInput {}

/// An omitted type retains the existing shared summary catalog.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SummaryInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<WidgetType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_sources: Vec<String>,
}
impl SummaryInput {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.exclude_sources.iter().any(|source| {
            !matches!(
                source.as_str(),
                "widget" | "automation" | "special" | "twin" | "weather"
            )
        }) {
            return Err("excludeSources contains an unsupported source");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListOutput {
    /// Whitelisted control fields, revision and only the active Circadian curve preview.
    pub items: Vec<Value>,
    pub automation_names: BTreeMap<String, String>,
}
pub type NamesInput = ResourceIdsInput;
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NamesOutput {
    pub names: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_requires_one_known_type_and_summary_filters_are_explicit() {
        for input in [
            r#"{}"#,
            r#"{"type":"all"}"#,
            r#"{"type":"data","history":true}"#,
        ] {
            assert!(serde_json::from_str::<ListInput>(input).is_err());
        }
        assert!(serde_json::from_str::<DefaultsInput>(r#"{"history":true}"#).is_err());
        for kind in ["data", "button", "circadian"] {
            let input: ListInput =
                serde_json::from_value(serde_json::json!({"type":kind})).unwrap();
            assert_eq!(input.r#type.as_str(), kind);
        }
        let input: SummaryInput =
            serde_json::from_str(r#"{"type":"data","excludeSources":["automation"]}"#).unwrap();
        input.validate().unwrap();
        assert!(SummaryInput {
            exclude_sources: vec!["typo".into()],
            ..Default::default()
        }
        .validate()
        .is_err());
    }
}
