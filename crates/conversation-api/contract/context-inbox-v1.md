# Agent Context Inbox v1

This is a shared contract for the Agent runtime, Core and Lion/Tiger. It is not an
implemented message platform. Foundation supplies DTOs, validation, schemas and
fixtures; consumers own persistence, subscriptions, ordering and model projection.
Publishing this contract alone does not enable any product behavior.

## Stable model input

`llm-api::CompletionRequest.static_prefix_messages` explicitly counts immutable
leading System messages. `Some(0)` is meaningful. `None` preserves legacy requests;
new Context-role input requires an explicit value. The Core/Node service carries
the same value as `staticPrefixMessages`. All adapters must validate the layout.

`MessageRole::Context` is canonical runtime-origin data at its exact history
position, not a provider wire role, user turn or extra system authority. It holds
nonblank text only, without tool calls, artifacts or continuation. Adapters lower
it at that position using their supported wire representation. They must never
hoist it into the static prefix, invent a model tool call or rewrite prior signed
reasoning. A provider-specific user block does not become a canonical user turn.
The fixed instructions explain the update convention. Business string values are
data and must be safely encoded; their origin does not authorize arbitrary text
to override policy, approvals or tool access.

Cache markers use the declared prefix boundary, not the last System message.
Native tool definitions remain a separate input: activating a deferred Skill may
change that prefix and require cache rebuilding. These contracts do not guarantee
provider cache residency or a specific hit rate. Skill bodies enter history as
real loader tool results, not Context messages or fabricated tool exchanges.

## Snapshot authority and revisions

`ContextAuthority` includes the Space (and tenant when applicable) plus the data
audience. Personal facts are restricted to that authenticated user on a personal
surface. Group transcripts use Space-visible facts. This binding check is not
membership authentication or tool authorization; consumers retain their live ACLs.
Cache and storage keys include the whole authority, never just section/revision.

`ContextSnapshot` holds all six sections and a complete generation vector.
`user_space`, `home_timezone` and `display_units` come from the same committed
source snapshot. Empty section strings and empty unit maps are legitimate values.
A failed read must not be converted to an empty successful snapshot.

Section generation strings are opaque equality tokens. `ContextCursor` supplies
ordering: an epoch and a nonnegative integer no larger than 2^53-1. The authority
owner persists the sequence; it does not restart on each process start. Epochs
cannot be ordered. Epoch replacement or an unavailable base requires explicit
snapshot recovery rather than guessing that a newer-looking token is acceptable.

`ContextUpdate` is cumulative from one exact cursor to a later cursor in that
epoch. Gaps are allowed only because the delta includes every section changed
since that exact base. Changed generations require replacement values. Unchanged
generations cannot carry different values. The Home triple is present together
or absent together. Omitted/null optional fields mean absent; `""` and `{}` clear
values. `apply_to` validates the entire transition before returning a new snapshot;
it does not partially modify the base on failure.

## Logical Inbox and input barriers

The owner can store one shared immutable snapshot per authority/version and keep
Thread references and applied progress. It need not fan out full snapshots into
every idle Thread. This contract intentionally specifies no tables, brokers,
topic registry, generic subscriptions or cross-product event replay.

`ContextBoundary` captures a snapshot and a positive **Thread Inbox sequence** at
admission into the ordered Runtime Inbox. The sequence is distinct from the
authority cursor. The existing public waiting queue remains editable/reorderable
until its owner claims a request for Runtime. The owner assigns this boundary
at that handoff; this does not reorder already admitted Runtime inputs or change
frozen execution settings. Consumers
serialize Context updates and user inputs in the owner's accepted order. They
must never refill an existing boundary from a later current-state lookup.

For `Shanghai -> New York -> user U1 -> Tokyo`, coalescing can produce
`New York -> U1 -> Tokyo`, never `Tokyo -> U1`. A user boundary freezes the previous
coalescing interval. A pending model call, completed delivery and task result are
also barriers; task results and user inputs are not state updates to coalesce.
There is no globally ordered clock across unrelated authorities.

Enqueue, each SteeringInput, QueuedRun and interaction resumption carry optional
`context_boundary` for coordinated adoption. Once a Thread uses this protocol,
Runtime must require boundaries for subsequent ordered inputs; absence cannot
silently revert it to per-step loading. Legacy callers remain decodable while
consumers are upgraded. No legacy field is aliased to a new Context boundary.

The `context_update` Agent command is passive and bound to the authenticated live
dispatch. It cannot carry a model plan, checkpoint recovery metadata or generation
lookup request. Its snapshot contains everything necessary for consumption.
`context_queued` acknowledges memory admission only. The owner retains durable
pending state until checkpoint-coupled consumption succeeds. Lost notifications
are repaired from that state when attaching/recovering the next dispatch.

Idle updates do not start an LLM run or rewrite the Thread checkpoint/history.
Before a new user input, Runtime appends preceding updates to the history tail.
During a run it applies updates before the next model request, after the complete
tool batch has settled. Updates cannot split a tool call/result group. An update
arriving during a final answer does not by itself cause another model request.
It remains pending for the next run.

Normal updates neither cancel approvals nor change saved/approved arguments.
They take effect after the saved tool batch finishes, before future model/tool
work. Revocation and cancellation use existing control and authorization paths;
they are not deferred until a model reads a Context message.

## Durable consumption

The Runtime checkpoint holds the effective snapshot, applied Inbox sequence and
activated Skill state. Compaction and route changes reconstruct current facts and
required Skill instructions from this state, not by interpreting user quotations.
Thread history remains the prompt journal; UI transcripts remain separate.

`ThreadCommit.context_receipt` must match a supplied durable event's receipt and
be committed atomically with local control/history. Adapters validate this before
commit using the actual ThreadKey; both event and recovery routing must match
that key. Private Messaging surfaces do not encode a product user ID. Their
storage adapter supplies the owner from the independently authenticated, stored
Thread binding to `validate_context_receipt`; missing or mismatched ownership
is an error, including on idle commits with no event or recovery context. Do not
derive this owner from the receipt or the commit's claimed invocation. Client and
Node surfaces can bind the owner from the actual key; an independently supplied
owner must agree with it. These checks do not replace live membership/ACL checks.
Runtime verifies the opaque checkpoint describes the same applied state.
`ContextReceipt::validate_after` permits exact retries and coalesced sequence gaps,
but rejects regression, changed authority and implicit epoch replacement.

Cloud delivery carries the receipt in `DurableEvent`. Tiger first uploads the
immutable checkpoint. Lion then conditionally selects the checkpoint head and
commits consumption with its event receipt. Only that selection acknowledges the
Inbox boundary. Upload completion or command admission never does. If an event
is deduplicated, use the already selected receipt/head, not a new offered receipt.
Stale dispatches/fences cannot acknowledge consumption. Lost ACKs retry with the
same event identity; orphaned uploads do not advance the cursor.

The snapshot-plus-subscription handshake must cover changes concurrent with
attachment. A notification can be a hint, but durable pending state cannot rely
solely on a best-effort in-memory or Redis publish.

## Acceptance and consumer rollout

Foundation tests cover the shared Rust/JSON/AJV corpus, closed fields, audience
binding, generation/base checks, Home atomicity, passive command restrictions,
input origin, receipt order/storage and static prefix layout. The npm descriptor
exports `schemas.contextInbox`, `fixtures.contextInbox` and this contract for Java
and JavaScript consumers. Relational rules (equal authority, matching generation,
cursor ordering) require typed validation in addition to JSON Schema.

After publication, consumer work must additionally prove: atomic snapshot and
subscription; zero per-step and child-workflow context reads; coalescing barriers;
idle/no-extra-LLM behavior; actual deferred tool execution; approval preservation;
SQLite and S3/head/ACK crash windows; compaction/model changes; cross-node live
delivery; and real local/cloud public-interface E2E. Fake fixtures do not prove
those runtime, persistence, provider-cache or product behaviors.

Keep Foundation's own internal path dependencies. Downstream registry pins and
source overrides are not changed by this source stage. Publish the reviewed
contracts and then explicitly synchronize consumers before their implementation
and integration tests. No publication is authorized by this document.
