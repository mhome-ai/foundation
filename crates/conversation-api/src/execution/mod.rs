//! Consumer-owned contracts for the Agent runtime.
//!
//! This crate contains transport-neutral domain types and ports. Implementations live in the local
//! `MeowCore` composition or the private Tiger cloud composition.

pub mod agent;
pub mod context;
pub mod context_inbox;
pub use context_inbox::{
    ContextAudience, ContextAuthority, ContextBoundary, ContextContractError, ContextCursor,
    ContextSnapshot, MAX_CONTEXT_SEQUENCE,
};
pub mod error;
pub mod event;
pub mod facade;
pub mod facade_response;
pub mod stored;
pub use facade_response::{FacadeProblem, FacadeResponse, FacadeStatus, ResponseDetail};
pub mod id;
pub mod llm;
pub mod operational_context;
pub mod storage;
pub mod suggestion;
pub use suggestion::{
    ExecutionContext, SuggestionInvocationContext, SuggestionPayer, SuggestionTrigger,
};
mod tool_result;
pub use tool_result::{essential_yaml, tool_result_text};

pub use crate::{
    ConversationSurface, InteractionAnswer, InteractionCard, InteractionKind, InteractionResponse,
    InteractionTone, PendingInteractionItem,
};
pub use agent::{AccessMode, AgentCommand, Interaction, QueuedRun, RunOptions, SteeringInput};
pub use artifact_api::{
    ARTIFACT_URL_PREFIX, ArtifactKind, ArtifactMetadata, ArtifactProxyPolicy, ArtifactReference,
    ArtifactUri, ProxyArtifactMetadata, ProxyArtifactReference, StoredArtifactReference,
    StoredArtifactUri,
};
pub use context::{Actor, InvocationContext, SpaceContext};
pub use error::{ExternalError, ExternalErrorKind};
pub use event::{
    AgentEvent, AgentObservation, DurableEvent, EventPublisher, InteractionRequest, Observer,
};
pub use facade::{
    AppFacade, FacadeRequest, FacadeResult, Preparation, PreparedAction, StoredImageInspector,
};
pub use id::{
    ActionId, ClientId, EventId, MessageId, OperationId, RunId, SpaceId, TenantId, ThreadId, UserId,
};
pub use llm::{
    Completion, CompletionRequest, ContentPart, Continuation, FinishReason, INPUT_AUDIO,
    INPUT_FILE, INPUT_IMAGE, INPUT_VIDEO, Llm, LlmFailure, Message, MessageRole, ModelCapabilities,
    ModelConstraints, ModelProfile, TokenUsage, ToolCall, ToolDefinition, ToolEffect, ToolPolicy,
    UsageSummary, UseCase, input_modality_for_kind, payload_input_modalities,
};
pub use operational_context::{ContextGeneration, ContextSource, OperationalContext};
pub use storage::{
    Checkpoint, ClaimNextOutcome, CommitOutcome, HistoryMutation, QueueSnapshot, QueueStore,
    Revision, RunControl, RunCoordinator, RunLease, RuntimeSnapshot, StoreError, ThreadCommit,
    ThreadKey, ThreadRecord, ThreadStore,
};

pub mod wire;

// Serde's internally tagged unit variants otherwise discard their remaining
// map even with deny_unknown_fields on the enum. Preserve the public unit
// variant API while requiring an empty payload after the tag is consumed.
pub(crate) fn deserialize_empty_variant<'de, D>(deserializer: D) -> Result<(), D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    <Empty as serde::Deserialize>::deserialize(deserializer).map(|_| ())
}
