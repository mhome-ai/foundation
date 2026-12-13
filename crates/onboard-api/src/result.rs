//! A restricted view of the device journal, shared by authorized Hub readers.
//! It cannot authorize effects, create credentials, or reconstruct a Plan.
use crate::{hex, id, Phase, Plan, Product, Role, State, Status, MAX_SAFE_TIMESTAMP};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationResult {
    pub operation_id: String,
    pub generation: String,
    pub phase: Phase,
    pub state: State,
    #[serde(deserialize_with = "Option::deserialize")]
    pub reason: Option<String>,
    pub updated_at_ms: u64,
}

impl Status {
    /// Only project a complete, internally consistent source record.
    pub fn operation_result(&self, product: &Product) -> Result<OperationResult, &'static str> {
        self.validate(product)?;
        Ok(OperationResult {
            operation_id: self.plan.operation_id.clone(),
            generation: self.plan.generation.clone(),
            phase: self.phase,
            state: self.state,
            reason: self.reason.clone(),
            updated_at_ms: self.updated_at_ms,
        })
    }
}

impl OperationResult {
    /// Call with the actual authenticated peer's saved Product and approved
    /// Plan. The compact result alone does not authenticate a Hub or Space.
    pub fn validate(&self, product: &Product, plan: &Plan) -> Result<(), &'static str> {
        plan.validate(product)?;
        if self.operation_id != plan.operation_id || self.generation != plan.generation {
            return Err("operation result belongs to another installation or operation");
        }
        validate_progress(
            product,
            self.phase,
            self.state,
            self.reason.as_deref(),
            self.updated_at_ms,
        )
    }
}

pub(super) fn validate_progress(
    product: &Product,
    phase: Phase,
    state: State,
    reason: Option<&str>,
    updated_at_ms: u64,
) -> Result<(), &'static str> {
    let has = |role| product.components.iter().any(|c| c.role == role);
    if !(1..=MAX_SAFE_TIMESTAMP).contains(&updated_at_ms)
        || (state == State::Complete) != (phase == Phase::Complete)
        || (phase == Phase::Host && !has(Role::Host))
        || (phase == Phase::Pod && !has(Role::Pod))
        || (phase == Phase::Wave && !has(Role::Wave))
        || reason.is_some_and(|r| !id(r))
        || (!matches!(state, State::Running | State::Complete) && reason.is_none())
    {
        return Err("invalid operation progress");
    }
    Ok(())
}

/// The SHA-256 hash here covers the uncompressed operating public point.
/// It is distinct from a Hub key ID. Never forward this object to the UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaveGrantFact {
    pub grant_id: String,
    pub attempt_id: String,
    pub key_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaveBinding {
    pub grant: WaveGrantFact,
    pub onboarding: OperationResult,
}

impl WaveBinding {
    /// Check the current authenticated operating connection's exact grant.
    /// A matching grant does not make an unfinished product complete.
    pub fn validate(
        &self,
        product: &Product,
        plan: &Plan,
        expected: &WaveGrantFact,
    ) -> Result<(), &'static str> {
        if !product.components.iter().any(|c| c.role == Role::Wave)
            || &self.grant != expected
            || !hex(&expected.grant_id, 32)
            || !hex(&expected.attempt_id, 32)
            || !hex(&expected.key_hash, 64)
        {
            return Err("invalid Wave operating grant");
        }
        self.onboarding.validate(product, plan)
    }
}
