# mhome-llm-api

Canonical Rust model contract: messages, ordered content parts, model tool schemas, completion
requests/responses, finish reasons, usage and private opaque continuation. `service` defines the
Node targets `/model/complete`, `/model/decide` and `/model/capabilities`. The Node completion
request always uses the Space's chat selection. The Hub owns routing. Node installation
and management contracts remain in Core API. Nodes receive the completion message and
finish reason. Usage and route receipts stay inside the Hub. The shared operation types
cover typed decision batches, capability discovery and public transcripts.
The model operation schema and conformance fixtures ship alongside the message schema.

A continuation records a versioned format, an opaque compatibility key and a losslessly serialized
provider payload. Its Debug implementation redacts the payload. Adapters own codecs and key
construction; callers must retain it with its original assistant message and must never show it as
user-visible content. A changed route starts a new model context instead of forging reasoning.

`schema/message.v1.schema.json` is the offline message contract. Conversation's self-contained
execution schema embeds the same definitions and has a drift test. Only Rust consumers currently
use this package, so it does not introduce an unused npm package.

## Invocation policy

Agent callers own `ModelConstraints`. `input` is a closed `image|video|audio|file`
list; `text` is implied and rejected if listed. True tool/structured flags require
confirmed capability; empty `input` and false flags impose no requirement.
Deployments validate `payload ⊆ constraints.input ⊆ capabilities.input` without
inferring requirements from payloads. Callers must declare their needs correctly.
`structured_output` remains a capability requirement, not an output format; callers
not using schema-constrained output leave it false.

`GenerationParameters` belongs to deployment model configuration. Resolve and freeze
it with the selected route; Agent cannot override reasoning or temperature. Explicit
settings are desired preferences. Adapters clamp reasoning effort onto the model's
supported list (nearest neighbor, ties pick the lower effort) and omit it only when
that list is empty. Saved preferences are not rewritten. Model-specific temperature
interactions remain adapter responsibilities.

Continuation payloads remain opaque, attached to the original assistant message,
and must survive persistence and subsequent tool/user turns without modification.
Adapters own encoding and route compatibility checks.

Version 2 removes the unused `ModelConstraints.reasoning` field. Move such settings
to deployment generation configuration. Unknown constraint fields are rejected.

Version 3 replaces `vision: bool` on `ModelConstraints` and `ModelCapabilities`
with `input: list<string>`. There is no `vision` alias. Artifact kind and MIME
must agree; adapters must not downgrade undeclared modalities to text.

## Runtime context and cache boundaries

`MessageRole::Context` identifies runtime-origin, text-only operational updates
at their original history position. It is not a provider wire role or a user
turn. It cannot carry private continuation or forged tool results.
Canonical output omits absent `continuation`, and JSON Schema rejects an explicit
null. Rust decoding tolerates null as absent for input compatibility; serialization
then omits it. Context messages must omit the field in canonical output and may
never carry a non-null continuation.
`CompletionRequest.static_prefix_messages` explicitly counts immutable leading
System messages; the Core/Node service carries `staticPrefixMessages`. Validate
with `validate_prompt_layout()` before provider lowering. Context messages require
an explicit boundary; legacy requests without Context may omit it.

Adapters preserve the boundary and history positions; they never lift updates
into System instructions. Tool definitions remain separate and can still change
when deferred tools become available. This contract does not implement provider
projection or guarantee cache hits. Existing Rust struct literals and exhaustive
role matches must adopt the added fields/role when upgrading to 3.6.0.
