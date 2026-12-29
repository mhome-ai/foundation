//! Public Interaction Flow session protocol exposed to MeowLink clients.
//!
//! This is deliberately a current-step projection. It contains no complete
//! definition graph, handler operations, variable references, or Node routes.
//!
//! After dispatch, a failed Submit reports
//! `error.details.flowCommand = { commandId, outcome }` on the full Facade result,
//! including for Custom Connect. Only a matching `rejected` receipt lets the
//! next explicit user attempt use a new command ID. An `unknown` outcome, a
//! missing reply or an invalid receipt requires checking the original session.
//! Start and status both return InteractionFlowStatus. A declared Plugin
//! invocation carries that same result in its Flow state's field. Public initial
//! values apply once, before hydration of the first page.
//! A stale completion can be released only when a not_dispatched proof
//! matches its commandId, sessionId and expectedRevision. Expiry alone does
//! not clear a previous uncertain attempt.
//! Read-only status never executes a handler. Only reload resumes an acknowledged
//! step whose next page is unavailable, without reissuing the original submit.
//! A cancelled command can replay its receipt while it is retained. The error
//! `FLOW_SESSION_EXPIRED` means there is no live session to continue. It does
//! not establish whether a remote action or durable submission completed.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub const STATUS_TARGET: &str = "/app/interaction-flow/status";
pub const RELOAD_TARGET: &str = "/app/interaction-flow/reload";
pub const START_TARGET: &str = "/app/interaction-flow/start";
pub const PROTOCOL_SCHEMA: &str = include_str!("../schema/interaction-flow-app.v1.schema.json");
pub const RESOLVE_TARGET: &str = "/app/interaction-flow/resolve";
pub const NEXT_TARGET: &str = "/app/interaction-flow/next";
pub const BACK_TARGET: &str = "/app/interaction-flow/back";
pub const COMPLETE_TARGET: &str = "/app/interaction-flow/complete";
pub const SUBMISSION_STATUS_TARGET: &str = "/app/interaction-flow/submission/status";
pub const SUBMISSION_RETRY_TARGET: &str = "/app/interaction-flow/submission/retry";
pub const CANCEL_TARGET: &str = "/app/interaction-flow/cancel";

pub const REQUEST_TARGETS: &[&str] = &[
    START_TARGET,
    STATUS_TARGET,
    RELOAD_TARGET,
    RESOLVE_TARGET,
    NEXT_TARGET,
    BACK_TARGET,
    COMPLETE_TARGET,
    CANCEL_TARGET,
    SUBMISSION_STATUS_TARGET,
    SUBMISSION_RETRY_TARGET,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum InteractionFlowSource {
    Plugin {
        node_type: String,
        node_id: String,
        flow_id: String,
        #[serde(
            default,
            deserialize_with = "core_api::interaction_flow::deserialize_subject_id",
            skip_serializing_if = "Option::is_none"
        )]
        subject_id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowStartRequest {
    pub command_id: String,
    pub source: InteractionFlowSource,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowResolveRequest {
    pub session_id: String,
    pub command_id: String,
    pub expected_revision: u64,
    #[serde(default)]
    pub input: HashMap<String, Value>,
    pub vars: Vec<String>,
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowTransitionRequest {
    pub session_id: String,
    pub command_id: String,
    pub expected_revision: u64,
    #[serde(default)]
    pub input: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowCompleteRequest {
    pub session_id: String,
    pub command_id: String,
    pub expected_revision: u64,
}

/// Uses the caller-known source and completion command ID; no live Flow is required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowSubmissionRequest {
    pub source: InteractionFlowSource,
    pub submission_id: String,
}

pub use core_api::interaction_flow::FlowSubmissionResponse as InteractionFlowSubmissionResponse;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowCancelRequest {
    pub expected_revision: u64,
    pub session_id: String,
    pub command_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowEphemeralMediaKindView {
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
pub enum FlowMediaView {
    Asset {
        /// Custom Connect projects a verified package reference as
        /// asset:flow/{resourceKey}/{sha256}/{sizeBytes}.{png|svg}.
        /// Read through the current session and page, never as a public URL.
        src: String,
        alt: String,
    },
    Ephemeral {
        kind: FlowEphemeralMediaKindView,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data_url: Option<String>,
        alt: String,
        source_var: String,
        available: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowDisplayView {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_var: Option<String>,
    pub available: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowPresentationView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<FlowMediaView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<FlowDisplayView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowConfirmSummaryItemView {
    pub label: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowConfirmSummaryView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub items: Vec<FlowConfirmSummaryItemView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowFieldValueTypeView {
    String,
    Boolean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowFieldControlView {
    Text,
    Password,
    LongText,
    Select,
    Boolean,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowFormFieldView {
    pub var: String,
    pub value_type: FlowFieldValueTypeView,
    pub control: FlowFieldControlView,
    pub required: bool,
    pub repeat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_source_id: Option<String>,
    /// A successfully materialized empty list is distinct from an unresolved source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_text: Option<String>,
    pub read_only: bool,
    pub sensitive: bool,
    pub has_value: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rows: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowResolutionState {
    Unresolved,
    Ready,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowResolutionProblem {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub recoverable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowResolutionView {
    pub var: String,
    pub state: FlowResolutionState,
    pub refreshable: bool,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<FlowResolutionProblem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowFormView {
    #[serde(default)]
    pub fields: Vec<FlowFormFieldView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExternalAuthCompletionModeView {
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
pub enum FlowStepViewContent {
    Form {
        presentation: FlowPresentationView,
        form: FlowFormView,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit_label: Option<String>,
    },
    ExternalAuth {
        presentation: FlowPresentationView,
        authorization_url: String,
        completion_mode: ExternalAuthCompletionModeView,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        poll_after_ms: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowView {
    pub session_id: String,
    pub revision: u64,
    pub step_id: String,
    pub content: FlowStepViewContent,
    #[serde(default)]
    pub values: HashMap<String, Value>,
    pub resolutions: Vec<FlowResolutionView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_step_id: Option<String>,
    pub ready_to_complete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_summary: Option<FlowConfirmSummaryView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowCompleteResponse {
    pub completed: bool,
    /// Present when final material was accepted by the business owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submission: Option<InteractionFlowSubmissionResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowCancelResponse {
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowStatusRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionFlowReloadRequest {
    pub session_id: String,
    pub expected_revision: u64,
}

/// Status of an owned live interaction, separate from a final business receipt.
/// Blocked states never include editable content or the original request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum InteractionFlowStatus {
    Active { view: Box<InteractionFlowView> },
    Busy { session_id: String },
    Uncertain { session_id: String, revision: u64 },
    ReloadRequired { session_id: String, revision: u64 },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../fixtures/interaction-flow.conformance.json"
        ))
        .unwrap()
    }

    #[test]
    fn session_recovery_is_exclusive_and_rejects_mutation_on_read() {
        let mut corpus = fixture();
        let schema: Value = serde_json::from_str(PROTOCOL_SCHEMA).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        for state in [
            json!({"status":"active","view":corpus["view"]}),
            json!({"status":"busy","sessionId":"s"}),
            json!({"status":"uncertain","sessionId":"s","revision":0}),
            json!({"status":"reload_required","sessionId":"s","revision":7}),
        ] {
            corpus["sessionStatus"] = state.clone();
            assert!(validator.is_valid(&corpus));
            let r: InteractionFlowStatus = serde_json::from_value(state.clone()).unwrap();
            assert_eq!(serde_json::to_value(r).unwrap(), state);
            corpus["sessionStatus"]["input"] = json!({});
            assert!(!validator.is_valid(&corpus));
            assert!(serde_json::from_value::<InteractionFlowStatus>(
                corpus["sessionStatus"].clone()
            )
            .is_err());
        }
        assert!(serde_json::from_value::<InteractionFlowStatusRequest>(
            json!({"sessionId":"s","commandId":"danger"})
        )
        .is_err());
        assert!(serde_json::from_value::<InteractionFlowCancelRequest>(
            json!({"sessionId":"s","commandId":"c"})
        )
        .is_err());
        assert!(serde_json::from_value::<InteractionFlowReloadRequest>(
            json!({"sessionId":"s","expectedRevision":2,"input":{}})
        )
        .is_err());
    }

    #[test]
    fn subject_limits_are_identical_on_start_and_submission_sources() {
        let mut flow = fixture();
        let schema: Value = serde_json::from_str(PROTOCOL_SCHEMA).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        for (value, valid) in [
            (json!("a".repeat(150)), true),
            (json!("🐾".repeat(256)), true),
            (json!("喵".repeat(257)), false),
            (json!(""), false),
            (Value::Null, false),
        ] {
            flow["startRequest"]["source"]["subjectId"] = value.clone();
            flow["submissionRequest"]["source"]["subjectId"] = value;
            assert_eq!(validator.is_valid(&flow), valid);
            let start =
                serde_json::from_value::<InteractionFlowStartRequest>(flow["startRequest"].clone());
            let submission = serde_json::from_value::<InteractionFlowSubmissionRequest>(
                flow["submissionRequest"].clone(),
            );
            assert_eq!(start.is_ok(), valid);
            assert_eq!(submission.is_ok(), valid);
            if valid {
                assert_eq!(
                    serde_json::to_value(start.unwrap()).unwrap(),
                    flow["startRequest"]
                );
            }
        }
    }

    #[test]
    fn public_source_cannot_choose_a_handler_or_route() {
        let request = serde_json::from_value::<InteractionFlowStartRequest>(json!({
            "source": {
                "kind": "plugin",
                "nodeType": "camera",
                "nodeId": "camera-1",
                "flowId": "provider.connect",
                "subjectId": "onvif",
                "handler": "steal",
                "target": "/camera/arbitrary"
            }
        }));
        assert!(request.is_err());
    }

    #[test]
    fn view_is_a_current_step_projection_without_definition_or_handlers() {
        let view: InteractionFlowView = serde_json::from_value(fixture()["view"].clone()).unwrap();
        let value = serde_json::to_value(view).unwrap();
        assert!(value.get("steps").is_none());
        assert!(value.get("resolvers").is_none());
        assert!(value.to_string().find("handler").is_none());
    }

    #[test]
    fn submission_identity_is_independent_of_a_live_session_and_owner_is_not_public() {
        let mut fixture = fixture();
        let request: InteractionFlowSubmissionRequest =
            serde_json::from_value(fixture["submissionRequest"].clone()).unwrap();
        assert_eq!(request.submission_id, "command-3");
        assert!(REQUEST_TARGETS.contains(&SUBMISSION_STATUS_TARGET));
        assert!(REQUEST_TARGETS.contains(&SUBMISSION_RETRY_TARGET));
        let accepted = json!({"completed":false,"submission":{"status":"accepted"}});
        let response: InteractionFlowCompleteResponse =
            serde_json::from_value(accepted.clone()).unwrap();
        assert!(!response.completed);
        assert!(response.result.is_none());
        assert_eq!(serde_json::to_value(response).unwrap(), accepted);
        let schema: Value = serde_json::from_str(PROTOCOL_SCHEMA).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        fixture["completeResponse"] = accepted;
        assert!(validator.is_valid(&fixture));
        fixture["submissionRequest"]["owner"] = json!("forged-owner");
        assert!(serde_json::from_value::<InteractionFlowSubmissionRequest>(
            fixture["submissionRequest"].clone()
        )
        .is_err());
        assert!(!validator.is_valid(&fixture));
    }

    #[test]
    fn public_view_round_trips_resolution_states_media_and_confirmation() {
        let schema: Value = serde_json::from_str(PROTOCOL_SCHEMA).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        let mut flow = fixture();
        let mut view: InteractionFlowView = serde_json::from_value(flow["view"].clone()).unwrap();
        assert_eq!(serde_json::to_value(&view).unwrap(), flow["view"]);
        assert!(validator.is_valid(&flow));
        let FlowStepViewContent::Form {
            form,
            presentation,
            submit_label,
        } = &mut view.content
        else {
            panic!()
        };
        assert_eq!(form.fields[0].options, Some(vec![]));
        assert_eq!(
            form.fields[0].option_source_id.as_deref(),
            Some("$discovery")
        );
        assert!(form.fields[1].sensitive && form.fields[1].has_value);
        assert!(!view.values.contains_key("$password"));
        assert!(matches!(
            &presentation.media[1],
            FlowMediaView::Ephemeral {
                kind: FlowEphemeralMediaKindView::Image,
                data_url: Some(_),
                ..
            }
        ));
        assert!(matches!(
            view.resolutions[2].state,
            FlowResolutionState::Failed
        ));
        assert!(view.resolutions[2].error.as_ref().unwrap().recoverable);
        assert_eq!(submit_label.as_deref(), Some("Continue"));
        form.fields[0].options = None;
        view.resolutions[0].state = FlowResolutionState::Unresolved;
        flow["view"] = serde_json::to_value(&view).unwrap();
        assert!(flow["view"]["content"]["form"]["fields"][0]
            .get("options")
            .is_none());
        assert!(validator.is_valid(&flow));
        view.content = FlowStepViewContent::ExternalAuth {
            presentation: FlowPresentationView::default(),
            authorization_url: "https://example.org/authorize".into(),
            completion_mode: ExternalAuthCompletionModeView::Poll,
            poll_after_ms: Some(1000),
        };
        view.resolutions.clear();
        view.ready_to_complete = true;
        view.confirm_summary = Some(FlowConfirmSummaryView {
            title: Some("Save camera".into()),
            items: vec![
                FlowConfirmSummaryItemView {
                    label: "Camera".into(),
                    value: json!("001"),
                },
                FlowConfirmSummaryItemView {
                    label: "Unavailable".into(),
                    value: Value::Null,
                },
            ],
        });
        flow["view"] = serde_json::to_value(&view).unwrap();
        flow["startResponse"] = json!({"status":"active","view":view});
        assert!(validator.is_valid(&flow));
        flow["startResponse"] = json!({"status":"reload_required","sessionId":"s","revision":2});
        assert!(validator.is_valid(&flow));
        flow["startResponse"] = flow["view"].clone();
        assert!(!validator.is_valid(&flow));
        flow.as_object_mut().unwrap().remove("startResponse");
        assert_eq!(
            serde_json::from_value::<InteractionFlowView>(flow["view"].clone()).unwrap(),
            view
        );
        let problem: FlowResolutionProblem =
            serde_json::from_value(json!({"code":"UNAVAILABLE","message":"Unavailable"})).unwrap();
        assert!(!problem.recoverable);
    }

    #[test]
    fn public_schema_rejects_legacy_private_and_malformed_fields() {
        let schema: Value = serde_json::from_str(PROTOCOL_SCHEMA).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        for (path, key, value) in [
            ("/content/presentation", "renderer", json!("typedForm")),
            (
                "/content/form/fields/0",
                "optionUnavailableText",
                json!("none"),
            ),
            (
                "/content/form/fields/0",
                "optionsRef",
                json!({"root":"$discovery"}),
            ),
            (
                "/content/form/fields/0",
                "options",
                json!([{"label":"Host","value":"host","private":"hidden"}]),
            ),
            ("/content/form/fields/1", "sensitive", json!(false)),
            (
                "/content/presentation/media/0",
                "src",
                json!("javascript:alert(1)"),
            ),
            (
                "/content/presentation/media/1",
                "valueRef",
                json!({"root":"$secret"}),
            ),
            (
                "/content/presentation/displays/0",
                "value",
                json!({"token":"secret"}),
            ),
            ("/resolutions/0", "available", json!(true)),
            ("/resolutions/0", "state", json!("loading")),
            ("/resolutions/2/error", "details", json!({})),
            ("/content", "submitLabel", json!("  ")),
            (
                "",
                "confirmSummary",
                json!({"items":[{"label":"Name","value":{"private":"secret"}}]}),
            ),
            ("", "notice", json!(true)),
        ] {
            let mut f = fixture();
            f["view"].pointer_mut(path).unwrap()[key] = value;
            assert!(!validator.is_valid(&f), "accepted {path}/{key}");
        }
        for key in ["sensitive", "required"] {
            let mut f = fixture();
            f["view"]["content"]["form"]["fields"][0]
                .as_object_mut()
                .unwrap()
                .remove(key);
            assert!(!validator.is_valid(&f));
            assert!(serde_json::from_value::<InteractionFlowView>(f["view"].clone()).is_err());
        }
    }
}
