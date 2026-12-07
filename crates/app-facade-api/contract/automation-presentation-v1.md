# Automation UI presentation

All targets use the normal App Facade envelope. Reads require Space read authority; editor and mutation targets require Space write authority.
They are UI entrypoints, not Agent/CLI/MCP tools. Inputs reject unknown fields.
Full and Essential use the same business read scope; UI requests Full.

| Target | Input | Output and read boundary |
| --- | --- | --- |
| `/app/presentation/automation/names/get` | `{ids}`: one or more selected, trimmed/deduplicated IDs | `{automations: {id: label}}`. Missing IDs omitted. Selected definition metadata only; no source downloads, parsing, state, history or graph reads. |
| `/app/presentation/automation/list` | `{type: "RECURRING" \| "TASK_FLOW"}` | `{automations}`: current-type regular user programs, with labels, runnable/last-execution/expiry metadata, enabled/running/blocked, last-run `timestamp`, status timestamps and tags. No temporary-program, Group, Widget, snapshot, graph or authored-source expansion. |
| `/app/presentation/automation/group-candidates/list` | `{}` | `{candidates:[{entityId,name}]}`: runnable regular Recurring programs eligible for Automation Groups. Uses the same eligibility predicate as membership validation; excludes temporary, generated and Group IDs. Reads stored metadata only, without source, runtime state or history. UI displays the returned candidates without rebuilding eligibility. |
| `/app/presentation/automation/overview/get` | `{automationId}`: nonblank, trimmed | `{id,name,type,enabled,runnable,lastExecution,blocked,saveIncomplete?,widgets}`. Selected metadata, status, cloud quota display state and owned Widget configuration/current values. No source, graph traversal, running history or snapshots. Missing definition is not-found. |
| `/app/presentation/automation/placements/get` | `{automationId}`: nonblank, trimmed | `{canvases:[{id,name,containsAutomation}]}`. Matches both owned Widget-to-Card relations and dedicated Automation Cards by `meta.automationId`, against Canvas leaf IDs including composition members. Backends read current-Space Card records to resolve these business references; responses contain only Canvas labels and membership flags. Retains existing default-canvas initialization when the Space has none. |

Labels use saved preferredName, then the script-derived saved name, then the
existing unknown-label fallback. Metadata reads never require source storage to
be available. Names and overview permit generated-program inspection within the
authorized Space; this does not widen user-program mutation Facades. Group
management remains in the Group domain.

Core filters the regular definition table by type in SQL and uses selected state
reads. Cloud definition storage is partitioned by Space, so list reads that
partition's stored metadata and filters by type before loading state. It does not
hydrate source bodies or read the temporary/Group stores. This is not a promise
of a type-specific physical index. Billing display and lifecycle state retain
their existing authorities; enabled, runnable and running are independent.

List items, selected summaries and overview may include `pendingOperation`
(`create`, `update` or `delete`). Omission means the definition is ready for
ordinary management. An incomplete creation can only be deleted; an incomplete
update can be saved again or deleted; an incomplete deletion can be continued
by deleting the same ID. All three states block new execution. The
`saveIncomplete` field remains available to older clients and is true when a
pending operation is present.

List Full timestamps are milliseconds. Essential renders explicit timestamp
fields in the Space's Home timezone. Widget values retain their existing Widget
DTO semantics; their numbers are not interpreted as timestamps.

The frontend loads only the active list type, caches visited types within the
active Space, applies realtime events to loaded rows, and invalidates inactive
caches on incomplete updates or reconnect. Unloaded tab counts are unknown,
not zero. Overview and placements are separate on-demand reads. Snapshot panels
continue using `/app/automation/snapshot/list` only when opened. This endpoint returns the newest 100 saved version summaries in both Full and Essential, never executable source or restore configuration. Rollback loads the selected source internally; backup/sync retain independent complete readers.

Automation detail includes `runnable` from its already-loaded definition; Group
entries omit it. Automation status exposes the current revision's `lastExecution`, when known,
and temporary `expireAt` from creation/last-run timestamps. Ordinary configuration
editor initialization supplies the metadata it already loaded, so subsequent
runtime hydration only needs status.

## Selected summaries and configuration editing

`/app/presentation/automation/summaries/get` accepts the same selected
`{ids}` as names. It returns `{items:[{requestedId,found,resource}]}` in normalized input
order. A found resource contains ListItem fields plus `automationId`, `temp`,
nullable `lastRunAt` and `expireAt`. Missing items omit resource. It supports
stored Standard, Temporary and generated programs; it does not load script
bodies, parse source, expand Widgets, snapshots or graphs. Public program status
also uses metadata rather than downloading authored source.

| Target | Input | Result / retained behavior |
| --- | --- | --- |
| `/app/presentation/automation/overview/init` | `{automationId?,inspireId?,inspireVersion?,snapshotId?,args?}` | Existing editor session, required installs, AutomationOverview and already-loaded metadata. snapshotId requires a nonblank automationId and edits that same existing program; it cannot create a new program. Snapshot takes precedence over existing program, then Inspire. Uses the authenticated Client and existing staged-Inspire developer session. |
| `/app/presentation/automation/overview/config/provide` | `{sessionId,var,input}` | Existing option query and editor revision. |
| `/app/presentation/automation/overview/config/update` | `{sessionId,var,inputs?,widgetize?}` | Existing config evaluation, diagnostics and revision. |
| `/app/presentation/automation/overview/save` | `{sessionId,automationId?,expectedScriptHash?,inspireId?,inspireVersion?,snapshotId?,preferredName?,debug?,addCard?,canvasIds?}` | `{automationId,scriptHash,runnable,enabled?,restoreIssue?}`. debug=true compiles and saves DEBUG report mode on both Core and Cloud; omitted/false selects STANDARD. Saving a Task Flow always enables it without executing its tasks. Updating a Recurring definition preserves its previous enabled intent; restoration runs after releasing the edit lock, is fenced by the saved revision, and cannot override a newer stop. A committed save with failed/unconfirmed restoration or an unavailable post-save enabled observation returns `partial`; unknown enabled is omitted. New saves retain existing creation semantics and saving never triggers a Task Flow. Existing single-save guard, Client ownership, prepare/save/complete revision checks and internal normalized-source persistence. Legacy snapshotId/addCard/canvasIds are accepted but do not perform placement. Adding a Dashboard Card is a separate user operation. |
| `/app/presentation/automation/overview/cancel` | `{sessionId}` | Canonical acknowledgement without data. Existing Client ownership check and session cleanup. |
| `/app/presentation/automation/copy` | `{automationId,name?}` | `{automationId,runnable,enabled}`. Copies the existing script/template metadata using the internal save operation. |
| `/app/presentation/automation/enroll` | `{automationId,name?}` | `{automationId,runnable,enabled}`. Existing enrollment behavior. |
| `/app/presentation/automation/share` | `{automationId}` | Existing `{sharedId}` from the share service, using trusted caller identity. |
| `/app/presentation/automation/generated/enable` | `{automationId}` | Canonical ControlOutput receipt. Enables listening; does not force execution. |
| `/app/presentation/automation/generated/disable` | `{automationId}` | Canonical ControlOutput receipt after disabling. |
| `/app/presentation/automation/generated/run` | `{automationId,timezone?,locationSymbol?}` | Canonical acknowledgement without data. Forces the existing stored generated program's threads, including Recurring programs. Runtime execution remains asynchronous. |

An opened editor owns its source baseline and unsaved draft. Passive definition
notifications may refresh the read-only overview but must not remount a dirty or
saving editor, cancel its session or replace its source hash. A version conflict
keeps the draft and reports the existing precondition error without retry or
merge. The user's explicit cancel/reload discards it. A committed save drives
session completion/reinitialization from its receipt; a newer unsaved edit remains
available under the existing prepare/complete revision protocol.

If the first Overview save fails after recording a pending creation, the Full
error has code `PRECONDITION_FAIL` and details
`{automationId, pendingOperation: "create"}`. The returned ID can be passed to
`/app/automation/delete` even when the definition is absent. A failure before
that marker is recorded preserves the original error and the existing editing
session. Start a fresh template session for a new creation.

Generated control accepts only stored `P-`, `S-`, `G-` program IDs. It does not
rename generated programs, control Group entities, or widen public user-program
start/stop. Actor and Client come from trusted ingress, never arbitrary sideData.
Enable/disable use the same `ControlOutput` and `AUTOMATION_STATE_UNAVAILABLE`
warning as public start/stop (see [control receipts](automation-control-v1.md)
and `automation.v1.schema.json#/$defs/controlOutput`). Validate input, Space
authority and the required existing status before invoking control. Missing or
unreadable prerequisites and a failed/rejected control remain errors. Only after
explicit acceptance can failed status/running observation become `stateStatus:
unknown`, with both unknown flags omitted. Full/Essential preserve the receipt
and warning. Clients read status independently to settle unknown; they never
replay control to obtain state. `generated/run` retains its separate asynchronous
submission acknowledgement and does not promise completion.

Activity logging is best effort and cannot turn a successful control into a
failure. These UI targets are not automatically exposed to Agent/CLI/MCP.

The script-source editor and all legacy `/automation/*` Controller routes are
retired. Configuration editing retains the existing internal save behavior;
public `/app/automation/save` retains its independent validated-source contract
for Agent/CLI/MCP. Internal compiler/format capabilities remain available.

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

Selected definition detail parses only the saved YAML declarations it exposes.
Failure to decode source, capabilities or declarations makes that Automation item
`unavailable`: omit its entire `automation` object and retain its ID-scoped problem.
Other selected Automations remain readable. A confirmed absence is `not_found`;
a failed shared status read remains a request error. Tags are lightweight filters:
unreadable Core tags may degrade to an empty array, as in list. Strict dependent
reads and writes do not fabricate empty source or capability lists. No derived
metadata cache or extra database fields are required.

Editor initialization has two existing response branches: an `automationOverview`
for editing, or nonempty `requiredInstalls` without an overview. Initial selections
are applied only to an available overview. Core preserves both branches through
the Cloud bridge. Runtime observation refresh is an independent summary read and
preserves the editor session and unsaved configuration.

Overview init for an existing Automation returns its current `scriptHash` alongside
the editor session. Snapshot-based editing returns the live definition hash,
not the historical snapshot hash, and fails if the live target no longer exists.
Overview save requires that original hash as `expectedScriptHash` for an update;
creation omits it. The hash is checked by the storage-owning Facade under the same
edit lock as persistence. Conflicts do not complete/evict the session or discard
local edits; callers stop and retain the draft, without retry, merge or reload.
An existing-definition session is bound to the ID opened at initialization,
including snapshot editing. Save must supply that exact `automationId` and its
original version; a different or omitted ID is `BAD_REQUEST`, even if the caller
knows the other definition's hash. A creation session reserves its own ID at
prepare, never accepts a caller-chosen target, and retains the reservation across
failed attempts. After creation commits, saving newer retained edits requires the
returned ID and version. Omitting the version cannot overwrite an existing row.
Rejected identity/version checks retain the session and its unsaved configuration.
A committed save returns its new `scriptHash`, including partial restoration
receipts. The editor advances its baseline to that receipt even when newer edits
remain unsaved. Existing-definition saves preserve the current display name;
`preferredName` is a creation hint and rename remains a separate operation.
