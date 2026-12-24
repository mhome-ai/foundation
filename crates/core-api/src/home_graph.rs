//! Logical relations in a selected HomeGraph catalog. No user authority,
//! runtime handles or object membership is carried by this resource.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Forward,
    Reverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cardinality {
    #[serde(rename = "0..1")]
    Optional,
    #[serde(rename = "0..*")]
    Many,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadMode {
    Business,
    Snapshot,
    External,
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub name: String,
    pub cardinality: Cardinality,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Relation {
    pub relation_id: String,
    pub from_type: String,
    pub to_type: String,
    pub read_mode: ReadMode,
    pub forward: Endpoint,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "reverse"
    )]
    pub reverse: Option<Endpoint>,
}

fn reverse<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<Endpoint>, D::Error> {
    Endpoint::deserialize(de).map(Some)
}

impl Relation {
    /// Parent type, target type and navigation, in traversal order.
    pub fn endpoints(&self, direction: Direction) -> Option<(&str, &str, &Endpoint)> {
        match direction {
            Direction::Forward => Some((&self.from_type, &self.to_type, &self.forward)),
            Direction::Reverse => Some((&self.to_type, &self.from_type, self.reverse.as_ref()?)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RelationCatalog {
    pub catalog_id: String,
    pub relations: Vec<Relation>,
}

impl RelationCatalog {
    /// Structural checks only. The linker also checks the selected types,
    /// their members and the authority of each implementing source.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.catalog_id.trim().is_empty() {
            return Err("Missing relation catalog ID");
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for relation in &self.relations {
            if relation.relation_id.trim().is_empty() || !ids.insert(&relation.relation_id) {
                return Err("Missing or duplicate relation ID");
            }
            for direction in [Direction::Forward, Direction::Reverse] {
                let Some((parent, target, nav)) = relation.endpoints(direction) else {
                    continue;
                };
                if [parent, target, &nav.name]
                    .iter()
                    .any(|s| s.trim().is_empty())
                {
                    return Err("Missing endpoint type or navigation name");
                }
                if !names.insert((parent, &nav.name)) {
                    return Err("Ambiguous navigation on type");
                }
            }
        }
        Ok(())
    }
}
