# Agent Context snapshots v1 and passive host Inbox v2

Foundation defines portable context values and the passive host Inbox transport.
Agent owns reusable Inbox policy; Core and Tiger are its local and cloud hosts.
Lion owns business mutations, recipient selection, authenticated routing, facts
and cloud storage adapters. Publishing these contracts alone enables no behavior.

## Passive notifications and user input

A notification identifies changed fact dependencies. It is not an Agent command, user
message, model instruction or execution request. It never resolves a model, starts
or wakes a run, changes an in-flight tool batch, or requests a model-consumption
receipt. Genuine user requests, steering and interaction answers are the only
consumption boundaries. Notifications between user inputs may coalesce by dependency.

At a user-input boundary the host captures hot and cold markers, reads only the
changed business facts, freezes a complete snapshot, and conditionally saves
that snapshot with its Thread input sequence. It clears only captured tokens after
that save succeeds, then submits the ordinary user command with `ContextBoundary`.
A token received during preparation remains pending for a subsequent user input.
The host serializes preparation for a Thread; a storage revision conflict reloads
and repeats user preparation, not passive notification delivery.

This is lazy materialization of current facts. A notification token is not a
historical value: if several mutations commit before the business read, the read
may return their latest state. Once a user boundary has been prepared, neither a
later notification nor replay of that user input may refill it from current facts.
Runtime's user-input idempotency remains separate from notification coalescing.

## Ownership, routing and cold storage

The shared Agent component bounds hot memory by Thread count, estimated bytes and
user activity. Notifications do not extend activity. Local Core can retain hot
Threads between runs and persist evictions to its SQLite adapter.

Cloud execution ownership is per dispatch, not permanent Thread affinity. Lion
routes a notification to the authenticated Tiger session that currently owns the
Thread, or records it in cold storage when no execution owner exists. Tiger must
close hot admission and attempt to persist its remaining markers before normal
execution-owner release. Notifications reaching a closing/already-closed hot
entry take the cold-storage path. User inputs routed through another Lion are
prepared only at the executing Tiger, after routing; Lion must not freeze context
from an unrelated instance's memory.

Late spill storage uses the independently stored Thread authority, without
requiring the old dispatch to remain active. The authenticated connection and
current Space lifecycle still apply. The store must not recreate an archived or
deleted Thread. An old session cannot issue new storage RPCs on another session.
Thread absence and authority mismatch must not become successful writes.

All passive delivery and spill attempts are best effort. A crash can lose
unpersisted hot markers. Bounded notification overflow, transport errors and
storage write failures are observable drops, without notification retry loops.
Observed disconnect/overflow requires a sticky local observation generation outside
the data queue; the next genuine input lazily reconciles its current facts. Unknown
publisher loss remains accepted; there is no global cold-Thread sweep. Cold persisted markers survive process replacement. User
preparation and existing Runtime checkpoint reliability retain their own failure
semantics. The runtime-independent Inbox contract adds no event log, long-lived idle-cloud
owner lease or exactly-once notification guarantee.

## Host transport

`wire::InboxMessage` is an independent, closed document carried on the existing
authenticated host connection. It is separate from `Envelope`/`AgentCommand`.
Its version, connection session and request identity bind all storage/fact replies
to the original immutable request. Deployments bound frame sizes and pending RPCs;
a request ID does not create a durable outbox or a retry policy.

| Message | Direction | Meaning |
| --- | --- | --- |
| `notify` | Lion to owning Tiger | At most 128 fact dependency equality tokens; no reply, execution admission or LLM |
| `load` / `loaded` | Host to storage / reply | Read durable prepared facts, sequence, CAS revision and cold markers; complete required subscriptions |
| `refresh` / `refreshed` | Host to facts adapter / reply | Render host-selected changed fact dependencies under authenticated Thread authority |
| `commit` / `committed` | Host to storage / reply | Atomically save the prepared boundary and remove captured cold markers if the loaded revision still matches |
| `spill` / `stored` | Host to storage / reply | One storage attempt for evicted or released hot markers; reply means storage completion only |
| `failed` | Storage/facts adapter to host | Failure of an RPC; never an acknowledgement or retry request for `notify` |

`load`, `refresh` and `commit` require a live dispatch and independently verified
stored actor. `loaded.refresh_all` covers first use and changes concurrent with
subscription installation: register recipients before reading new facts, and only
commit the registration version with successful prepared facts. A failed read or
commit must not mark the one-time refresh complete. Personal/shared recipient
partitions and mutation-to-dependency mappings belong to business adapters.

The `revision` is an opaque nonnegative JSON-safe storage CAS number. `sequence`
is the last prepared user input, not a source or notification counter. An unprepared
Thread has sequence zero, no snapshot and `refresh_all=true`. For a batch of newly
prepared steering inputs the host assigns ordered positive sequences and commits
the final boundary. The store verifies authority, the expected revision, increasing
sequence and captured-token removal in one transaction/CAS. A false `saved` result
consumes nothing. Already admitted Runtime inputs retain their original boundaries.

A `spill` merges only named dependencies into an existing Thread. `commit` removes only
tokens equal to its captured values. Neither operation clears newer markers or
unmentioned dependencies. Each token is 1-128 ASCII letters, digits or `._:-`; tokens
have equality meaning only. Snapshot replies must match the request authority.
Shape validation never substitutes for authentication, membership or a stored
personal owner, especially for private Messaging surfaces that do not encode one.

## Fact dependency keys (host v2)

The host transport is version 2. Version 1 and its coarse keys are rejected; no
legacy decoder, dual publication or automatic startup data conversion is provided.
`refresh.dependencies` replaces `refresh.sections`. A marker key is one of:

| Key | Authoritative fact |
| --- | --- |
| space_metadata | Space name and metadata |
| home_location | Selected Home location, coordinates/address/timezone |
| space_preferences | Units/language and preferences |
| space_members | Joined members and their display projection |
| user_profile | Personal profile (only under personal Thread authority) |
| agent_identity | Agent identity |
| agent_memory | Agent memory |
| integration_catalog | Selected catalog guide and language/channel projection |
| integration_membership | Installed membership and connection-set reconciliation |
| integration_connection:<id> | Capabilities of exactly the named connection |

Connection IDs are 1–128 ASCII letters, digits or `._:-`. There are at most
128 distinct dependencies in a map/refresh request. Tokens retain equality-only
semantics. On overflow the host marks a baseline required outside the overflowing
queue, rather than truncating a wire document or inventing a wildcard key.
A refresh carrying dirty dependencies must bypass unproven cached values for them;
unchanged facts may be reused. New owner/cache miss/observed gap builds one fresh
baseline before the empty-pending fast path. Membership reconciliation enumerates
connections, removing vanished entries and loading new entries; a baseline does
not require a marker per connection. `refresh.refresh_all=true` explicitly requires a full authoritative baseline,
including already known connections, even when a previous snapshot exists. This
flag is mandatory when `previous` is null. Baseline requests may have an empty
dependency set. With a matching previous snapshot and `refresh_all=false`, an
empty set means the owner captured no changes. The fact host still checks its
local invalidations, cache continuity and member freshness deadline. It reuses
unchanged facts and reads only what needs refreshing. This does not allow empty
notification or spill markers.
Generation checks prevent late loads overwriting a newer invalidation.

All facts are still assembled into the existing six-section canonical snapshot;
these dependency keys do not change prompt-history replacement/compaction semantics.
Raw host documents are bounded at 2 MiB before decoding, independent of marker limits.
Facade results no longer contain `context_invalidation`: domain commit publication
and consumer-owned dependencies replace endpoint-name generation decoration.

Stored old cold-marker names require an explicit stopped-writer cutover before
new admission. Clear only derived markers/prepared caches and force a fresh baseline;
preserve Thread authority, sequence, messages, approvals and checkpoints. This
contract does not authorize automatic conversion, DB deletion or history erasure.

## Stable model input

`llm-api::CompletionRequest.static_prefix_messages` counts immutable leading
System messages. `Some(0)` is meaningful; `None` is retained for callers without
context boundaries. Context-role input requires an explicit count. Core/Node
transports carry `staticPrefixMessages`; adapters validate the layout.

`MessageRole::Context` is runtime-origin data at its exact history position. It
is not a provider wire role, user turn or extra system authority. It holds nonblank
text only, without tool calls, artifacts or continuation. Adapters lower it at
that position, never hoist it into the static prefix, invent a tool exchange or
rewrite previous signed reasoning. Business strings remain encoded data and
cannot override policy, approvals or tool access.

Runtime appends changed facts immediately before the corresponding genuine user
input. Passive arrivals alone never alter the running model/tool loop. Frozen
approval arguments remain unchanged. Revocation and cancellation use their own
live authorization/control paths and do not wait for a model to read a notice.

Cache markers use the declared prefix boundary. Native tool definitions remain a
separate input; changing them may rebuild that prefix. Deferred Skill bodies enter
history through actual loader tool results. These contracts promise no particular
provider-cache residency or hit rate.

## Snapshot and checkpoint data

`ContextAuthority` includes Space, tenant where applicable, and personal/shared
audience. Cache and storage keys include the whole authority. `ContextSnapshot`
contains all six sections and a complete generation vector. The Home text,
timezone and display units form one snapshot. Empty section values can be valid;
a failed read must never become an empty successful snapshot.

Generation strings are opaque equality tokens. The snapshot cursor identifies
prepared facts and must pass its existing shape validation; it does not imply an
active source-update stream. `ContextBoundary` adds the positive Thread input
sequence. Runtime checkpoints retain the effective snapshot and Skill activation
for compaction and later runs. Thread history is the prompt journal; UI transcripts
remain separate. Saving Inbox facts does not acknowledge model use.

## Execution ownership and unprepared wire commands

The cloud execution envelope is version 2. Its `CommandRequest.command` is a
closed `wire::Command`: enqueue, submit_interaction, steer or cancel. It cannot
carry `context_generation`, `context_boundary`, or a passive context command.
The execution host converts it to the runtime `AgentCommand` and prepares the
boundary before admission. No conversion fabricates an initial snapshot.
Live steering carries neither LLM plan nor checkpoint; resumed steering requires
both. The keys `llm_plan`, `base_checkpoint` and `abandoned_run_id` must always
be present, with explicit null when unused. Enqueue and interaction require a
selected LLM plan. Interaction requires a nonblank batch ID and at least one
response. Context
ownership does not move model routing, approval decisions or business authority.

| Responsibility | Shared Agent / executing host | Business adapter |
| --- | --- | --- |
| Static prompt, history position, Skill activation | Shared Agent runtime | None |
| Hot Inbox policy and coalescing | Shared Agent component, hosted by Core/Tiger | Notification routing only |
| Capture pending markers and choose refresh dependencies | Core/Tiger at genuine input | Honor selected dirty reads; do not choose an execution boundary |
| Current business facts and permission checks | Request through typed port | Core local repositories or Lion business services |
| Snapshot data rendering/caching | Accept only matching authority | May render/cache typed facts and equality metadata; never model messages |
| Freeze facts to a user-input sequence | Core/Tiger | Conditional storage of the host-selected boundary |
| Cold storage, checkpoint persistence | Through storage ports | SQLite locally; Lion cloud storage adapter remotely |
| Apply facts to runtime history | Shared Agent runtime | None |

A cloud user-input preparation can issue authenticated load/refresh/commit RPCs to
Lion. This is the data/storage direction, not a second context scheduler. Local
Core uses direct local adapters for the same responsibilities. Neither provider
is consulted at every model loop step. Background notices cannot create a user
input or consume a marker as if the model had seen it.

`ContextUpdate`, `OperationalContextDelta`, `ContextReceipt`, the `context_update`
command and `context_queued` disposition are removed. Durable Agent events and
Thread commits no longer carry Context consumption receipts. Keep the actual
snapshot generation vector and authority validation; those identify prepared
facts, not publisher-side scheduling. Retired fields are rejected, including
explicit nulls. Do not substitute dummy generation values or keep compatibility
readers to satisfy an older dispatch contract.

## Conformance and rollout

The host Inbox schema/corpus are exported as `schemas.hostInbox` and
`fixtures.hostInbox` in `@mhome/conversation-protocol`. Rust and strict AJV validate
closed fields, bounded markers, snapshot/sequence shape and message variants.
Typed validators additionally enforce reply kind, session/request correlation,
private visibility and snapshot/request authority. Store conformance must verify
independent ownership, conditional writes, non-resurrection and late spills.

The published `fixtures.ownerInputs` corpus covers enqueue, interaction, live steering,
resumed steering and cancel at execution envelope v2. Consumer tests must encode real
Java dispatch commands and pass those bytes through the actual Rust ingress decoder
before Inbox preparation; synthetic sender generations must not mask a mismatch.

Consumer acceptance must prove no model or business reads on notification, bounded
hot memory, cold restart recovery, coalescing, captured-token preservation,
subscription installation, failed-read preservation, prepared-input idempotency,
normal owner release, late notification routing, cross-instance user routing,
compaction, deferred Skills and unchanged approval arguments. Unit fixtures do not
prove real database, transport, provider-cache or public-interface E2E behavior.

After publishing the contract, synchronize exact consumer dependencies before
implementation validation. Remove Lion's Java hot cache, sweep timer and pre-route
context preparation when Tiger owns the path; keep business subscriptions, facts
and conditional cold storage. Do not run mixed owners as a compatibility fallback.
