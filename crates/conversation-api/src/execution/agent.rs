//! Commands accepted by the transport-independent Runtime.

use serde::{Deserialize, Serialize};

use crate::execution::{InvocationContext, Message, MessageId, RunId, UseCase};

/// One independently identified user input joining an existing run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteeringInput {
    pub request_id: String,
    pub actor: crate::execution::Actor,
    pub message: Message,
    /// Immutable boundary captured at Runtime input admission, never at a later model step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_boundary: Option<super::ContextBoundary>,
}

/// Mutation policy for tools that can change application state.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessMode {
    /// Operations requiring approval are denied without creating an interaction.
    /// Operations requiring no approval remain available.
    NoAccess,
    /// Mutating tools pause after prepare and require a user decision.
    #[default]
    Interactive,
    /// Mutating tools may be committed without a user interaction.
    FullAccess,
}

/// Per-run policy supplied by a deployment rather than selected through conditional compilation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunOptions {
    /// Logical LLM route selected by the deployment.
    pub use_case: UseCase,

    /// Tool mutation policy.
    pub access_mode: AccessMode,
    /// Whether this run may expose any tools to the model.
    pub allow_tools: bool,
    /// Maximum LLM/tool loop steps requested by the caller.
    pub max_steps: u32,
    /// Optional maximum normalized credits the run may consume.
    pub credit_budget: Option<u64>,
    /// Requests additional sanitized diagnostic observations when enabled.
    pub debug: bool,
}

/// User decisions submitted to a waiting run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    /// Batch identifier emitted by `InteractionRequired`.
    pub batch_id: MessageId,
    /// One response for every waiting item in the batch.
    pub responses: Vec<crate::InteractionResponse>,
}

impl Interaction {
    pub(crate) fn validate(&self) -> Result<(), super::ContextContractError> {
        if self.batch_id.as_str().trim().is_empty() {
            return Err(super::ContextContractError("missing interaction batch id"));
        }
        if self.responses.is_empty() {
            return Err(super::ContextContractError("empty interaction responses"));
        }
        if self
            .responses
            .iter()
            .any(|item| item.action_id.trim().is_empty())
        {
            return Err(super::ContextContractError("missing interaction action id"));
        }
        Ok(())
    }
}

/// Durable request waiting to enter the Runtime execution loop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedRun {
    /// Invocation identity frozen when the request is accepted.
    pub context: InvocationContext,
    /// User-supplied multimodal message.
    pub message: Message,
    /// Runtime policy frozen when the request is accepted.
    pub options: RunOptions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_boundary: Option<super::ContextBoundary>,
}

impl QueuedRun {
    /// Returns the stable run identifier used for queue idempotency.
    #[must_use]
    pub fn run_id(&self) -> &RunId {
        &self.context.run_id
    }
}

/// Semantic commands understood by the Runtime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum AgentCommand {
    /// Adds input at the next complete model/tool boundary of the named run.
    Steer {
        context: InvocationContext,
        inputs: Vec<SteeringInput>,
    },
    /// Enqueues a new user message.
    Enqueue {
        /// Invocation identity and ownership.
        context: InvocationContext,
        /// User-supplied multimodal message.
        message: Message,
        /// Runtime policy for this run.
        options: RunOptions,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_boundary: Option<super::ContextBoundary>,
    },
    /// Supplies a response to a pending interaction.
    SubmitInteraction {
        /// Invocation identity and ownership.
        context: InvocationContext,
        /// Submitted interaction.
        interaction: Interaction,
        /// Applied after the saved tool batch completes, without changing approved arguments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_boundary: Option<super::ContextBoundary>,
    },
    /// Requests cancellation of the current run.
    Cancel {
        /// Invocation identity and ownership.
        context: InvocationContext,
    },
}

impl AgentCommand {
    /// Validate private execution inputs after ingress authentication. User text cannot create
    /// Context-role messages or private context boundaries for another audience.
    pub fn validate_context_inputs(&self) -> Result<(), super::ContextContractError> {
        use super::ContextContractError;
        match self {
            Self::Enqueue {
                context,
                message,
                context_boundary,
                ..
            } => {
                validate_user_message(message)?;
                if let Some(boundary) = context_boundary {
                    boundary.validate_for(context)?;
                }
                Ok(())
            }
            Self::SubmitInteraction {
                context,
                interaction,
                context_boundary,
            } => {
                interaction.validate()?;
                if let Some(boundary) = context_boundary {
                    boundary.validate_for(context)?;
                }
                Ok(())
            }
            Self::Steer { context, inputs } => {
                if inputs.is_empty() {
                    return Err(ContextContractError("empty steering batch"));
                }
                let bounded = inputs[0].context_boundary.is_some();
                let mut previous = 0;
                for input in inputs {
                    validate_user_message(&input.message)?;
                    if input.context_boundary.is_some() != bounded {
                        return Err(ContextContractError(
                            "mixed context boundary modes in steering batch",
                        ));
                    }
                    let mut invocation = context.clone();
                    invocation.actor = input.actor.clone();
                    if !input.actor.valid_for(&context.space, &context.surface_id) {
                        return Err(ContextContractError(
                            "steering actor does not match invocation",
                        ));
                    }
                    if let Some(boundary) = &input.context_boundary {
                        boundary.validate_for(&invocation)?;
                        if boundary.sequence <= previous {
                            return Err(ContextContractError(
                                "steering boundaries must retain ingress order",
                            ));
                        }
                        previous = boundary.sequence;
                    }
                }
                Ok(())
            }
            Self::Cancel { .. } => Ok(()),
        }
    }
}

pub(crate) fn validate_user_message(message: &Message) -> Result<(), super::ContextContractError> {
    use super::{ContextContractError, MessageRole};
    if message.role != MessageRole::User
        || message.continuation.is_some()
        || message.content.iter().any(|part| {
            !matches!(
                part,
                super::ContentPart::Text { .. } | super::ContentPart::Artifact { .. }
            )
        })
    {
        Err(ContextContractError(
            "user ingress cannot supply runtime or model messages",
        ))
    } else {
        Ok(())
    }
}
