# Agent Context Inbox v1

Foundation defines portable context values and the passive host Inbox transport.
Agent owns reusable Inbox policy; Core and Tiger are its local and cloud hosts.
Lion owns business mutations, recipient selection, authenticated routing, facts
and cloud storage adapters. Publishing these contracts alone enables no behavior.

## Passive notifications and user input

A notification identifies changed sections. It is not an Agent command, user
message, model instruction or execution request. It never resolves a model, starts
or wakes a run, changes an in-flight tool batch, or requests a model-consumption
receipt. Genuine user requests, steering and interaction answers are the only
consumption boundaries. Notifications between user inputs may coalesce by section.

At a user-input boundary the host captures hot and cold markers, reads only the
changed business sections, freezes a complete snapshot, and conditionally saves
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
storage write failures are observable drops, without retry loops or background
reconciliation. Cold persisted markers survive process replacement. User
preparation and existing Runtime checkpoint reliability retain their own failure
semantics. No generic message bus, long-lived idle-cloud owner lease or exactly-once
notification guarantee is introduced.

## Host transport

`wire::InboxMessage` is an independent, closed document carried on the existing
authenticated host connection. It is separate from `Envelope`/`AgentCommand`.
Its version, connection session and request identity bind all storage/fact replies
to the original immutable request. Deployments bound frame sizes and pending RPCs;
a request ID does not create a durable outbox or a retry policy.

| Message | Direction | Meaning |
| --- | --- | --- |
| `notify` | Lion to owning Tiger | At most six section equality tokens; no reply, execution admission or LLM |
| `load` / `loaded` | Host to storage / reply | Read durable prepared facts, sequence, CAS revision and cold markers; complete required subscriptions |
| `refresh` / `refreshed` | Host to facts adapter / reply | Render host-selected changed sections under authenticated Thread authority |
| `commit` / `committed` | Host to storage / reply | Atomically save the prepared boundary and remove captured cold markers if the loaded revision still matches |
| `spill` / `stored` | Host to storage / reply | One storage attempt for evicted or released hot markers; reply means storage completion only |
| `failed` | Storage/facts adapter to host | Failure of an RPC; never an acknowledgement or retry request for `notify` |

`load`, `refresh` and `commit` require a live dispatch and independently verified
stored actor. `loaded.refresh_all` covers first use and changes concurrent with
subscription installation: register recipients before reading new facts, and only
commit the registration version with successful prepared facts. A failed read or
commit must not mark the one-time refresh complete. Personal/shared recipient
partitions and mutation-to-section mappings belong to business adapters.

The `revision` is an opaque nonnegative JSON-safe storage CAS number. `sequence`
is the last prepared user input, not a source or notification counter. An unprepared
Thread has sequence zero, no snapshot and `refresh_all=true`. For a batch of newly
prepared steering inputs the host assigns ordered positive sequences and commits
the final boundary. The store verifies authority, the expected revision, increasing
sequence and captured-token removal in one transaction/CAS. A false `saved` result
consumes nothing. Already admitted Runtime inputs retain their original boundaries.

A `spill` merges only named sections into an existing Thread. `commit` removes only
tokens equal to its captured values. Neither operation clears newer markers or
unmentioned sections. Each token is 1-128 ASCII letters, digits or `._:-`; tokens
have equality meaning only. Snapshot replies must match the request authority.
Shape validation never substitutes for authentication, membership or a stored
personal owner, especially for private Messaging surfaces that do not encode one.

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

The previously published `ContextUpdate`, `ContextReceipt`, `context_update`
command and `context_queued` disposition remain decodable v1 compatibility types.
They are retired from this design: hosts must not send them for passive delivery,
Runtime must not use them to schedule work, and owners must not maintain the old
sequence/receipt delivery mechanism. Their retained validation protects old wire
readers; it is not a second supported Inbox implementation or rollout switch.

## Conformance and rollout

The host Inbox schema/corpus are exported as `schemas.hostInbox` and
`fixtures.hostInbox` in `@mhome/conversation-protocol`. Rust and strict AJV validate
closed fields, bounded markers, snapshot/sequence shape and message variants.
Typed validators additionally enforce reply kind, session/request correlation,
private visibility and snapshot/request authority. Store conformance must verify
independent ownership, conditional writes, non-resurrection and late spills.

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
