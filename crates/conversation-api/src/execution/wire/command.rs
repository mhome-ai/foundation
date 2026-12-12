//! Unprepared cloud inputs. Only the executing Agent host can attach ContextBoundary.
use serde::{Deserialize, Serialize};

use crate::execution::{
    Actor, AgentCommand, ContextContractError, Interaction, InvocationContext, Message, RunOptions,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteeringInput {
    pub request_id: String,
    pub actor: Actor,
    pub message: Message,
}

/// Lion routes user input and a selected execution plan; it cannot prepare runtime facts.
/// Local Core admits equivalent inputs directly through its Agent host, without this transport.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Enqueue {
        context: InvocationContext,
        message: Message,
        options: RunOptions,
    },
    SubmitInteraction {
        context: InvocationContext,
        interaction: Interaction,
    },
    Steer {
        context: InvocationContext,
        inputs: Vec<SteeringInput>,
    },
    Cancel {
        context: InvocationContext,
    },
}

impl Command {
    #[must_use]
    pub fn context(&self) -> &InvocationContext {
        match self {
            Self::Enqueue { context, .. }
            | Self::SubmitInteraction { context, .. }
            | Self::Steer { context, .. }
            | Self::Cancel { context } => context,
        }
    }

    pub(crate) fn validate_context_inputs(&self) -> Result<(), ContextContractError> {
        use crate::execution::agent::validate_user_message;
        match self {
            Self::Enqueue { message, .. } => validate_user_message(message),
            Self::Steer { context, inputs } => {
                if inputs.is_empty() {
                    return Err(ContextContractError("empty steering batch"));
                }
                for input in inputs {
                    validate_user_message(&input.message)?;
                    if !input.actor.valid_for(&context.space, &context.surface_id) {
                        return Err(ContextContractError(
                            "steering actor does not match invocation",
                        ));
                    }
                }
                Ok(())
            }
            Self::SubmitInteraction { interaction, .. } => interaction.validate(),
            Self::Cancel { .. } => Ok(()),
        }
    }
}

/// Conversion does not prepare facts or grant admission. The host must attach the input boundary.
impl From<Command> for AgentCommand {
    fn from(command: Command) -> Self {
        match command {
            Command::Enqueue {
                context,
                message,
                options,
            } => Self::Enqueue {
                context,
                message,
                options,
                context_boundary: None,
            },
            Command::SubmitInteraction {
                context,
                interaction,
            } => Self::SubmitInteraction {
                context,
                interaction,
                context_boundary: None,
            },
            Command::Steer { context, inputs } => Self::Steer {
                context,
                inputs: inputs
                    .into_iter()
                    .map(|input| crate::execution::SteeringInput {
                        request_id: input.request_id,
                        actor: input.actor,
                        message: input.message,
                        context_boundary: None,
                    })
                    .collect(),
            },
            Command::Cancel { context } => Self::Cancel { context },
        }
    }
}
