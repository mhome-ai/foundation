# Resource read boundaries

[Canonical capability compatibility](capability-compatibility-v1.md) governs schema evolution and write admission.

Business reads separate persisted definitions/configuration from current observations,
chronological history, and one-hop resource relationships. Tenant and Space are taken
from authenticated request context. All targets require Space read authority and
follow the Space execution authority on both local Core and cloud.

## Shared business reads

| Target | Input | Business data |
| --- | --- | --- |
| `/app/device/detail/get` | `{ids}` | Existing ordered `items` with `device` definitions, capabilities, group membership, physical Twin enablement or Group application state, source metadata; no online or state fields |
| `/app/device/state/get` | `{ids}` | Ordered `items` with `resource: {entityId, latest}`; `latest` includes live managed availability observation (`basic.device.state.online`) when supported |
| `/app/entity/list` | `{entityType, includeGroups?, integrationId?, connectId?}` | Public `{metadata, entity}` rows and per-ID failures. See [Entity reads](entity-read.md) |
| `/app/entity/detail/get` | `{entityType, ids}` | Selected public pairs identical to list rows, under ordered `items[].resource` |
| `/app/entity/state/get` | `{entityType, ids}` | Ordered `items` with `resource: {entityId, latest}`; `latest` includes live managed availability observation (`<domain>.<entity>.state.online`) when supported; no source refresh; see [Entity contract](entity-v1.md) |
| `/app/widget/list` | `{type?, excludeSources?}` | Summaries: id, displayName, description, type, tag, optional pendingDeletion; Data adds dataType/repeated. No list mode or full-definition catalog |
| `/app/widget/detail/get` | `{ids}` | Existing ordered `items` with `widget` configuration; no value, next or nextTimestamp |
| `/app/widget/value/get` | `{ids}` | Ordered `items` with `resource: {widgetId, revision, value, next?, nextTimestamp?}` |
| `/app/automation/status` | `{ids}` | Ordered `items` with `resource: {automationId, enabled, runnable, lastExecution, running, blocked, lastRunAt}`; temporary programs also include `expireAt` |
| `/app/graph/relations/get` | `{resource: {kind, id}}` | `{resource, relations: [{from, relation, to, capabilityIds?}]}` |

Device list and detail discriminate status using `group`: physical Devices (`false`)
always include boolean `active` and `lifecycle` (`enabled`, `disabling`, `disabled`) and omit `applyState`; Groups (`true`) always include
`applyState` (`applying`, `ready`, `failed`, `deleting`) and omit `active` and `lifecycle`. Both Full
and Essential preserve these fields. `active` describes physical Twin enablement,
not on/off or reachability. `active` is true only for `enabled`; `disabling` means cleanup has not completed, and is not an ordinary disabled device. UI offers retry-disable for that state and does not offer enable. The persisted Twin lifecycle is authoritative; Card presence never determines enablement. The legacy Device UI entry also carries that lifecycle. Group state comes from its stored definition, never a
Twin lookup; `ready` confirms application, not member reachability. Group diagnostics
and application errors are available through Group detail. Device enable/disable
accepts physical IDs only. This does not add Group enablement or alter lifecycle writes.

Device discovery keeps externally visible `capabilities` (`C_client` for clients,
`C_agent` for Agent/MCP discovery) and separate default `visibleCapabilities` after
schema shadow. `visibility: internal` capabilities never appear in external lists,
cached attributes, state/history reads, or external `/app/capability/invoke*` calls;
`visibility: protocol` capabilities appear in client discovery and remain callable
by client SDKs through generic invocation, while excluded from Agent/MCP discovery,
general UI capability lists and Automation authoring. Empty visibility is
authoritative; unknown projections omit it without falling back to full support.
Both Full and Essential preserve this distinction. See [Entity discovery](entity-v1.md).

See [Device lifecycle outcomes](device-lifecycle-v1.md) for batch writes and retry behavior.

Observation batches accept one or more IDs, reject blanks, trim and deduplicate preserving
request order. Every normalized ID gets `{requestedId, found, resource?}`; missing
resources have `found: false, reason: "not_found"`. A known Device with no observations
has `found: true` and `latest: []`. Managed availability is projected into `latest` as the
canonical `<domain>.<entity>.state.online` observation (`state: "online" | "offline" | "unknown"`,
`supported: true`, optional `observedAt`, optional `reason`) only when the Twin's provider supports
availability detection; unsupported Twins omit that capability and observation.
Device and Entity state isolate Group-definition, per-ID recovery and decoding failures:
`found: false, reason: "unavailable", problem` omits resource. Reliable remaining
results yield partial; all-unavailable diagnostics are in error.details.items.
The complete input and Space authority are checked before fan-out. Unattributable
mandatory shared-cache and online reads still fail the request. Full/Essential
retain the same IDs, reasons and diagnostics; see resource-read-failures-v1.md.

Device state supports visible physical devices and Device groups. General Entity state
also requires entityType, supports same-type Groups and respects source visibility;
saved Locations read their Twin observations, including retained weather matching
the saved coordinates. Weather from an old address is omitted without refreshing
the source. Known AppClient and MessagingClient endpoints return empty latest without querying Twin. Automation status
accepts user program IDs, including retained one-time programs, not groups or internal
Twin programs. Widget value supports Data, Button and Circadian resources. JSON null
is a value, not a missing resource. Button values may be null.

`latest` contains one record per capability: `capabilityId`, optional `state`, `event`,
`log`. These preserve the decoded Twin observation objects and their second timestamps,
including live runtime-derived observations from `TwinAvailabilityManager` (which are never
persisted into physical `TwinLatest` or reconstructed from history).
They contain no persistence tenant/Space keys. Ordinary capability reads use stored latest
snapshots and retain the existing history fallback on cache miss; they do not refresh providers.
Definition reads do not load observations, history, related programs or visible Cards.

Graph kinds are `device`, `entity`, `automation`, `widget`, `card`. Directional relations
are Automation `uses` Device/Entity (with capability IDs), Automation `owns` Widget,
visible Card `presents` a resource, and generated Automation `implements` Device.
Generated program references are not editable user programs. Existing Managers and
indexes own these relationships; this read introduces no graph database or traversal.
It returns IDs, not recursively expanded definitions, scripts, names or runtime data.
Public Card references require committed membership in a Dashboard Canvas or Pod Deck.
Card bodies and relations can be written before placement. The graph only exposes
them after placement. Hidden Device render anchors still supply generated Automation
relationships.

Full uses the standard `{status, data}` result with structured business data. Essential
uses the same envelope with YAML `data`; timestamps are presented in the Home timezone.
Device list additionally omits connection/manufacturer metadata in Essential. New
observation and graph reads preserve their bounded business fields in Essential.

## UI-only reads

Device-specific rendering, chart series and selected online reads use the
[`/app/presentation/device/*` contract](device-presentation-v1.md). They are UI
adapters, separate from the shared definition/state/history contracts.

- `/app/dashboard/canvas/content/get`, `{canvasId}`: Canvas metadata plus Cards' static
  titles, view bindings, layouts, settings, metadata and selected Widget definitions.
  Each entity Card includes the same `twin` metadata, loaded once per entity in the
  batch. No observations, history, related automations or suggestions are loaded.

`twin` contains `entityId`, `entityType`, `integration`, `capabilities`,
`visibleCapabilities`, `blueprintIds`, `attributes`, `available`, and optional `problem`. Attributes use canonical non-internal data capability IDs as
keys and preserve typed JSON values, including units, false, zero and empty arrays, excluding `visibility: internal` data capabilities.
`capabilities` retains externally visible support (`full` and `protocol` on client views; `full` only in Agent/MCP discovery), including shadowed dependencies, while excluding `visibility: internal` capabilities.
`visibleCapabilities` is the authoritative presentation subset computed from schema
shadow declarations. Use it to select visible actions and default client protocol
entrypoints (such as WebRTC families); use `capabilities` to validate helper
operations. An
empty visible list is meaningful and must never fall back to the complete list.
Both lists come from the same Twin projection. Clients do not infer replacement
from Provider names or capability priorities. Explicit calls are not redirected by
shadow. Projection changes use the existing entity-update refresh path below.

Only immutable entity-only data is cached here; mutable or parameterized data is
invoked explicitly when needed. These reads never fetch providers. A missing key
means no cached value is available, not a null/empty result. Group `available` is
true only for a ready definition whose runtime revision matches its Twin projection.
Applying/failed/mismatched projections return empty `attributes` and a `problem`,
while retaining identity and capability/Blueprint IDs for rendering. Clients disable
actions while unavailable, including retained Widget controls. This availability is
projection usability, not device reachability or on/off state. Retained observations
and history are not deleted by projection failure.

Ordinary source synchronization preserves immutable caches for unchanged entity
identity/connection/capabilities. Schema publication does not expire them. Explicit
device refresh rereads attributes and reconciles related Groups. These are write-side
operations; definition reads remain cache-only.

`/twin/entityUpdate` pushes `{spaceId, entityIds}` after cached metadata changes.
Open views refresh their definition batches; other Spaces and unrelated entities
are ignored. A new definition owns its capability membership: old observations
for removed capabilities must not be merged back into the current view. History
remains available through its separate read.

The frontend batches selected observations after reading definitions. Automation Cards
also read selected Automation definitions for their name and type. Selected IDs are sent in one request per owning resource read; there is no arbitrary
item-count cap or client pagination. The Facade validates and deduplicates IDs. History is requested by an
open detail renderer; relationships by the view that displays them. Pushes received
during a snapshot request are applied after it lands. Switching scopes or disposing
controllers prevents late responses from landing in another Space.

House continues to use `/app/presentation/entity/get` and legacy Twin reads as its
separate development boundary. Pod Deck retains its existing complete Card content
reader. These consumers are not silently migrated to static Canvas responses.

Generated Twin program inspection retains its internal `/automation/get`,
`/automation/status` and `/automation/info` UI readers. These IDs are not accepted
by the shared user-program Automation detail/status contract. User program detail
pages use the shared definition, status and graph readers.

## Widget presentation

Widget detail uses an explicit public definition DTO on Core and cloud, including
revision and a boolean repeated flag. It excludes runtime value/next/nextTimestamp.
Essential omits global/baseId/steps/stepUnits; editable constraints, optional
`unit` preference, options and complete Circadian schedules remain. Full preserves
the full definition DTO.
History timestamps are epoch seconds; nextTimestamp and explicitly typed Timestamp
values are epoch milliseconds in Full. Essential presents these dates in the Home
IANA timezone, with UTC fallback for missing/invalid timezone configuration. Numeric
values, Duration values and schedule wall-clock times are not inferred to be dates.

Widget resources use `displayName` as their only human-readable name. Display names
may repeat; identity and references use Widget IDs. Configuration patches may omit
`displayName` to preserve it. Essential and Full both retain this name.

Device definition list/detail rows may carry `parent`, a provider-local physical
device grouping key scoped by Space, Integration and Connection. It does not name
a Core Device Group or require a separate parent Entity. Optional `setupStatus`
(`pending`, `failed`, `ready`) describes initial provider admission independently
of user enablement and subsequent online/offline observations. Essential device
lists retain both fields.

### Latest execution result

`lastExecution` is null until the current definition revision has a completed execution.
Otherwise it contains `{revision, threadId, instanceId, finishedAt, outcome}`.
`finishedAt` is UTC epoch milliseconds in Full responses; Essential uses the declared
display timezone. `outcome` is one of `SUCCEEDED`, `FAILED`, `INTERRUPTED`, `CANCELLED`.
This is the latest completed execution, not a permanent health flag or an assessment
of every branch/member. Saving a new revision hides the previous result. Enable and
disable alone preserve it. Out-of-order reports cannot replace a newer result.
The small activity summary is independent of detailed diagnostic retention and does
not add an activity-history row. Suppression follows the existing runtime outcome;
there is no separate suppressed terminal state. The durable `corrupted` flag is removed.

`lastExecution.failureCode` is an optional best-effort reason for a committed
`FAILED` outcome. It does not determine success/failure and has no companion stage
field. Known raw operation codes are retained; missing, malformed, ambiguous or
unknown reasons are omitted. Consumers must fall back to the ordinary outcome
label for absent or unrecognized codes. The shared cases in
`fixtures/automation-failure-codes.json` define current recognized codes.

`SUPPRESSED` means the whole Automation was rejected at its entry/resume gate.
`STEP_SUPPRESSED` means an unhandled action suppression caused execution to fail;
the diagnostic retains its original `SUPPRESSED` code. A resume gate can reject a
run after earlier actions succeeded. Neither classification claims that nothing
ran. Successful continue/fallback paths and successful Group commands with failed
members remain successful and have no summary failure code.

Sequential/repeat failures propagate the unhandled action reason. An exhausted
alternative uses its last attempted branch. Parallel execution retains a reason
only when exactly one branch failed. Selected then/else actions are covered;
internal context/condition evaluation and wait setup/cleanup may remain generic. An
unclassified fatal runtime fault must not reuse a prior handled action's reason.
Old generated Plans can remain generic until normal regeneration; no automatic
migration is required. The summary is independent of diagnostic-log retention.

Independent read failure and partial-result rules are defined in
[resource-read-failures-v1.md](resource-read-failures-v1.md).
