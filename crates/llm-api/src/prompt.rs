//! Provider-independent prompt positioning. This module never chooses a provider wire role.
use crate::{CompletionRequest, ContentPart, Message, MessageRole};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PromptLayoutError {
    MissingStaticPrefix,
    PrefixOutOfBounds,
    NonSystemPrefix,
    SystemOutsidePrefix,
    InvalidContextMessage,
}

impl std::fmt::Display for PromptLayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::MissingStaticPrefix => "runtime context requires an explicit static prefix",
            Self::PrefixOutOfBounds => "static prefix exceeds the message count",
            Self::NonSystemPrefix => "static prefix must contain only system messages",
            Self::SystemOutsidePrefix => "system instructions occur outside the static prefix",
            Self::InvalidContextMessage => "runtime context must contain text without continuation",
        })
    }
}

impl std::error::Error for PromptLayoutError {}

impl CompletionRequest {
    /// Checks the canonical layout before provider lowering. Does not promise cache residency.
    pub fn validate_prompt_layout(&self) -> Result<(), PromptLayoutError> {
        validate_prompt_layout(&self.messages, self.static_prefix_messages)
    }
}

pub(crate) fn validate_prompt_layout(
    messages: &[Message],
    prefix: Option<usize>,
) -> Result<(), PromptLayoutError> {
    for message in messages {
        if message.role == MessageRole::Context {
            if prefix.is_none() {
                return Err(PromptLayoutError::MissingStaticPrefix);
            }
            if message.continuation.is_some()
                || message.content.is_empty()
                || message.content.iter().any(
                    |part| !matches!(part, ContentPart::Text { text } if !text.trim().is_empty()),
                )
            {
                return Err(PromptLayoutError::InvalidContextMessage);
            }
        }
    }
    if let Some(prefix) = prefix {
        let Some((head, history)) = messages.split_at_checked(prefix) else {
            return Err(PromptLayoutError::PrefixOutOfBounds);
        };
        if head
            .iter()
            .any(|message| message.role != MessageRole::System)
        {
            return Err(PromptLayoutError::NonSystemPrefix);
        }
        if history
            .iter()
            .any(|message| message.role == MessageRole::System)
        {
            return Err(PromptLayoutError::SystemOutsidePrefix);
        }
    }
    Ok(())
}
