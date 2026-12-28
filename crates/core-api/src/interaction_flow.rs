//! Canonical Interaction Flow definition and Core-to-Node wire contract.
//!
//! Definitions describe presentation, typed inputs, transitions, and logical
//! operations. They never select a Node instance or transport target. MeowCore
//! binds an executor when it creates a session and owns all routing decisions.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[cfg(test)]
mod tests;
mod validation;

pub const PROTOCOL_VERSION: u32 = 1;
pub const NODE_PROTOCOL_SCHEMA: &str =
    include_str!("../schema/interaction-flow-node.v1.schema.json");
pub const MAX_SUBJECT_ID_CHARS: usize = 256;

/// Shared by the App source and the Node definition request. Omission is
/// handled by serde(default). A supplied value must be a non-empty string.
pub fn deserialize_subject_id<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let id = String::deserialize(deserializer)?;
    if id.is_empty() || id.chars().count() > MAX_SUBJECT_ID_CHARS {
        return Err(serde::de::Error::custom(
            "subjectId must have 1 to 256 characters",
        ));
    }
    Ok(Some(id))
}

pub const MAX_STEPS: usize = 64;
pub const MAX_RESOLVERS: usize = 128;
pub const MAX_FIELDS_PER_STEP: usize = 64;
pub const MAX_VALUE_REF_PATH: usize = 32;
pub const MAX_HANDLER_ARGS: usize = 128;
pub const MAX_OPTIONS: usize = 1024;
pub const MAX_TITLE_CHARS: usize = 1024;
pub const MAX_BODY_CHARS: usize = 64 * 1024;
pub const MAX_MEDIA_PER_STEP: usize = 8;
pub const MAX_DISPLAYS_PER_STEP: usize = 16;
pub const MAX_PUBLIC_PATHS: usize = 64;
pub const MAX_EPHEMERAL_MEDIA_PATHS: usize = 16;
pub const MAX_OUTCOMES: usize = 32;
pub const MAX_LABEL_CHARS: usize = 1024;
pub const MAX_FIELD_TEXT_CHARS: usize = 4096;
pub const MAX_MIN_ROWS: u32 = 100;

pub fn definition_target(node_type: &str) -> String {
    format!("/{node_type}/interaction-flow/definition")
}

pub fn execute_target(node_type: &str) -> String {
    format!("/{node_type}/interaction-flow/execute")
}

pub fn complete_target(node_type: &str) -> String {
    format!("/{node_type}/interaction-flow/complete")
}

pub fn submission_target(node_type: &str, retry: bool) -> String {
    let action = if retry { "retry" } else { "status" };
    format!("/{node_type}/interaction-flow/submission/{action}")
}

pub fn close_target(node_type: &str) -> String {
    format!("/{node_type}/interaction-flow/close")
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowValueRef {
    pub root: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FlowArgument {
    Value { value: Value },
    Ref { value_ref: FlowValueRef },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowEphemeralMediaKind {
    Image,
    Qr,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FlowMediaItem {
    Asset {
        src: String,
        alt: String,
    },
    Ephemeral {
        kind: FlowEphemeralMediaKind,
        value_ref: FlowValueRef,
        alt: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowDisplayItem {
    pub label: String,
    pub value_ref: FlowValueRef,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowPresentation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<FlowMediaItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<FlowDisplayItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowConfirmSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<FlowConfirmSummarySpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowConfirmSummarySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub items: Vec<FlowDisplayItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowForm {
    #[serde(default)]
    pub fields: Vec<FlowFormField>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowFieldValueType {
    String,
    Boolean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowFieldControl {
    Text,
    Password,
    LongText,
    Select,
    Boolean,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowFormField {
    pub var: String,
    pub value_type: FlowFieldValueType,
    pub control: FlowFieldControl,
    pub required: bool,
    #[serde(default)]
    pub repeat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value_ref: Option<FlowValueRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_ref: Option<FlowValueRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_text: Option<String>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub sensitive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rows: Option<u32>,
}

impl FlowFormField {
    pub fn is_sensitive(&self) -> bool {
        matches!(self.control, FlowFieldControl::Password) || self.sensitive
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FlowTransitionTarget {
    Step {
        step_id: String,
        #[serde(default)]
        irreversible: bool,
    },
    Finish {
        #[serde(default)]
        irreversible: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FlowOutcomeTarget {
    Step {
        step_id: String,
        #[serde(default)]
        irreversible: bool,
    },
    Finish {
        #[serde(default)]
        irreversible: bool,
    },
    #[serde(deserialize_with = "deserialize_stay")]
    Stay,
}

// Serde ignores extra keys on internally tagged unit variants, even under
// deny_unknown_fields. A retry cannot carry a step ID or a Back barrier.
fn deserialize_stay<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    Empty::deserialize(deserializer).map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FlowSubmitRouting {
    Then {
        target: FlowTransitionTarget,
    },
    Outcomes {
        outcomes: HashMap<String, FlowOutcomeTarget>,
    },
}

/// Only an explicit submission executes this handler. Resolution may read a
/// stored output but must never invoke an action to materialize that output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowSubmitAction {
    /// Pure checks can be attempted again after an interrupted request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub handler: FlowHandler,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_as: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub public: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ephemeral_media: Vec<String>,
    pub routing: FlowSubmitRouting,
}

/// An irreversible target cuts Back navigation on successful traversal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FlowTransition {
    Step {
        step_id: String,
        #[serde(default)]
        irreversible: bool,
    },
    Finish {
        #[serde(default)]
        irreversible: bool,
    },
    Submit {
        action: FlowSubmitAction,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowHandler {
    pub operation: String,
    #[serde(default)]
    pub args: Vec<FlowArgument>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowValueResolver {
    pub output_var: String,
    pub handler: FlowHandler,
    #[serde(default)]
    pub refreshable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub public: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ephemeral_media: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExternalAuthCompletionMode {
    Callback,
    Poll,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FlowStepContent {
    Form {
        presentation: FlowPresentation,
        form: FlowForm,
    },
    ExternalAuth {
        presentation: FlowPresentation,
        authorization_url_ref: FlowValueRef,
        completion_mode: ExternalAuthCompletionMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        poll_after_ms: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowStep {
    pub id: String,
    pub content: FlowStepContent,
    pub transition: FlowTransition,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowLifecycleHandlers {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complete: Option<FlowHandler>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<FlowHandler>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire: Option<FlowHandler>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowDefinition {
    pub protocol_version: u32,
    pub flow_id: String,
    pub start_step_id: String,
    pub steps: HashMap<String, InteractionFlowStep>,
    #[serde(default)]
    pub resolvers: HashMap<String, FlowValueResolver>,
    #[serde(default)]
    pub lifecycle: FlowLifecycleHandlers,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<FlowConfirmSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowValidationError {
    message: String,
}

impl FlowValidationError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for FlowValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FlowValidationError {}

impl InteractionFlowStep {
    pub fn presentation(&self) -> &FlowPresentation {
        match &self.content {
            FlowStepContent::Form { presentation, .. }
            | FlowStepContent::ExternalAuth { presentation, .. } => presentation,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowDefinitionRequest {
    pub flow_id: String,
    #[serde(
        default,
        deserialize_with = "deserialize_subject_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub subject_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowDefinitionResponse {
    pub definition_revision: String,
    pub source_session_id: String,
    pub definition: InteractionFlowDefinition,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowExecuteRequest {
    pub flow_id: String,
    pub source_session_id: String,
    pub definition_revision: String,
    pub operation: String,
    pub operation_id: String,
    #[serde(default)]
    pub args: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowExecuteResponse {
    pub data: Value,
}

/// Core supplies the owner from the authenticated request, never from App input.
/// The owner and Node scope fence both the final material and its receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowSubmissionRequest {
    pub flow_id: String,
    pub submission_id: String,
    pub owner: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowCompleteRequest {
    pub submission: FlowSubmissionRequest,
    pub source_session_id: String,
    pub definition_revision: String,
    pub operation: String,
    #[serde(default)]
    pub args: Vec<Value>,
}

/// Accepted means final material is durable and explicit retry is possible.
/// It does not claim the business installation completed or that no attempt is running.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase", deny_unknown_fields)]
pub enum FlowSubmissionResponse {
    NotFound {},
    Accepted {},
    Completed { result: Value },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowCloseReason {
    Completed,
    Cancelled,
    Expired,
    StartFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowCloseRequest {
    pub flow_id: String,
    pub source_session_id: String,
    pub operation_id: String,
    pub reason: FlowCloseReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowCloseResponse {
    pub closed: bool,
}
