//! Public one-hop reads. A catalog version is a precondition, never authority.
use crate::{object_reference::ObjectReference, FacadeProblem, FacadeResponse};
use core_api::home_graph::Relation;
pub use core_api::home_graph::{Cardinality, Direction, ReadMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DESCRIBE: &str = "/app/graph/describe";
pub const EXPAND: &str = "/app/graph/expand";
pub const MAX_PARENTS: usize = 100;

// An omitted field is optional. An explicit null is never a value.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

fn nonblank(value: &str) -> Result<(), &'static str> {
    if value.trim().is_empty() {
        Err("Expected nonblank text")
    } else {
        Ok(())
    }
}

fn check_type(reference: &ObjectReference, expected: &str) -> Result<(), &'static str> {
    let (ObjectReference::EntityRef { object_type, .. }
    | ObjectReference::TwinRef { object_type, .. }) = reference;
    if object_type != expected {
        return Err("Reference type does not match navigation");
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeInput {
    #[serde(rename = "type")]
    pub object_type: String,
}

impl DescribeInput {
    pub fn validated(&self) -> Result<(), &'static str> {
        nonblank(&self.object_type)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Navigation {
    pub name: String,
    pub relation_id: String,
    pub direction: Direction,
    pub target_type: String,
    pub cardinality: Cardinality,
    pub read_mode: ReadMode,
}

impl Navigation {
    /// Call only for a direction visible to this principal.
    pub fn from_relation(relation: &Relation, direction: Direction) -> Option<Self> {
        let (_, target, endpoint) = relation.endpoints(direction)?;
        Some(Self {
            name: endpoint.name.clone(),
            relation_id: relation.relation_id.clone(),
            direction,
            target_type: target.into(),
            cardinality: endpoint.cardinality,
            read_mode: relation.read_mode,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DescribeData {
    pub catalog_id: String,
    #[serde(rename = "type")]
    pub object_type: String,
    pub navigations: Vec<Navigation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpandInput {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub catalog_id: Option<String>,
    pub relation_id: String,
    pub direction: Direction,
    pub parents: Vec<ObjectReference>,
}

impl ExpandInput {
    pub fn validated(&self) -> Result<(), &'static str> {
        if let Some(id) = &self.catalog_id {
            nonblank(id)?;
        }
        nonblank(&self.relation_id)?;
        if self.parents.len() > MAX_PARENTS {
            return Err("At most 100 parents are allowed");
        }
        self.parents.iter().try_for_each(ObjectReference::validate)
    }

    /// The caller supplies the current, authorized relation and view version.
    /// Check even empty batches before dispatching a reader.
    pub fn validate_for(&self, catalog_id: &str, relation: &Relation) -> Result<(), &'static str> {
        self.validated()?;
        if self
            .catalog_id
            .as_deref()
            .is_some_and(|id| id != catalog_id)
        {
            return Err("RELATION_CATALOG_CHANGED");
        }
        if self.relation_id != relation.relation_id {
            return Err("Unexpected relation ID");
        }
        let (parent, _, _) = relation
            .endpoints(self.direction)
            .ok_or("RELATION_DIRECTION_UNSUPPORTED")?;
        self.parents.iter().try_for_each(|p| check_type(p, parent))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Complete,
    Incomplete,
    Unavailable,
    NotFound,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationMatch {
    pub target: ObjectReference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProblemDetails {
    pub slot: usize,
    pub reference: ObjectReference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemProblem {
    pub code: String,
    pub message: String,
    pub details: ProblemDetails,
}

// Decode references directly. Internally tagged Serde enums would first
// buffer arbitrary context numbers, losing the original locator literals.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpandItem {
    pub slot: usize,
    pub outcome: Outcome,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub matches: Option<Vec<RelationMatch>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub problem: Option<ItemProblem>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub observed_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpandData {
    pub items: Vec<ExpandItem>,
}

impl ExpandData {
    fn validate(&self) -> Result<(), &'static str> {
        if self.items.len() > MAX_PARENTS {
            return Err("Too many outcomes");
        }
        for (slot, item) in self.items.iter().enumerate() {
            if slot != item.slot {
                return Err("Expected outcomes in parent order");
            }
            match (item.outcome, item.matches.as_deref(), &item.problem) {
                (Outcome::Complete, Some(_), None)
                | (Outcome::Incomplete, Some([_, ..]), Some(_))
                | (Outcome::Unavailable, None, Some(_))
                | (Outcome::NotFound | Outcome::Unsupported, None, None) => (),
                _ => return Err("Invalid relation outcome"),
            }
            if item
                .observed_at_ms
                .is_some_and(|ms| item.matches.is_none() || ms > 9_007_199_254_740_991)
            {
                return Err("Invalid relation observation time");
            }
            if let Some(problem) = &item.problem {
                nonblank(&problem.code)?;
                nonblank(&problem.message)?;
                if problem.details.slot != slot {
                    return Err("Problem slot mismatch");
                }
                problem.details.reference.validate()?;
            }
            for m in item.matches.iter().flatten() {
                m.target.validate()?;
            }
        }
        Ok(())
    }

    /// Correlate a result with the request before returning any business data.
    pub fn validate_for(
        &self,
        input: &ExpandInput,
        relation: &Relation,
    ) -> Result<(), &'static str> {
        self.validate()?;
        if self.items.len() != input.parents.len() || input.relation_id != relation.relation_id {
            return Err("Relation result does not match request");
        }
        let (_, target, endpoint) = relation
            .endpoints(input.direction)
            .ok_or("RELATION_DIRECTION_UNSUPPORTED")?;
        for (item, parent) in self.items.iter().zip(&input.parents) {
            if let Some(problem) = &item.problem {
                if !problem.details.reference.same_binding(parent) {
                    return Err("Problem parent mismatch");
                }
            }
            if let Some(matches) = &item.matches {
                if endpoint.cardinality == Cardinality::Optional && matches.len() > 1 {
                    return Err("Conflicting single-valued relation");
                }
                for m in matches {
                    check_type(&m.target, target)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn outcome(data: Value) -> FacadeResponse {
    let Ok(batch) = serde_json::from_value::<ExpandData>(data.clone()) else {
        return FacadeResponse::error("INVALID_RESPONSE", "Expected relation outcomes");
    };
    if let Err(message) = batch.validate() {
        return FacadeResponse::error("INVALID_RESPONSE", message);
    }
    if !batch.items.is_empty()
        && batch
            .items
            .iter()
            .all(|i| i.outcome == Outcome::Unavailable)
    {
        return FacadeResponse::error("RESOURCE_UNAVAILABLE", "No relation lookup succeeded.")
            .with_details(data);
    }
    let warnings: Vec<_> = batch
        .items
        .into_iter()
        .filter_map(|i| i.problem)
        .map(|p| FacadeProblem {
            code: p.code,
            message: p.message,
            details: Some(serde_json::json!(p.details)),
        })
        .collect();
    if warnings.is_empty() {
        FacadeResponse::success(data)
    } else {
        FacadeResponse::Partial { data, warnings }
    }
}
