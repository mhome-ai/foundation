# Now attention

`/app/now/attention/list` is a Space-read Facade routed by Space execution mode.
Input is an empty object inside `FacadeCall.input`. Identity comes from the
verified caller, never an input user ID. Existing Dialog, Twin and reconnect events invalidate the view. Time boundaries
also refresh it while the page is visible.

All eligible items use one score:
`100 * relation * time * (0.625 * impact + 0.375 * necessity)`.
There are no source or severity tiers. Personal owner: 1; household: 0.8;
other personal owner: 0. Round scores to four decimal places, then sort descending
and by stable ID ascending for ties. The display threshold is 20.

Recipients control visibility and are not ownership. Without explicit business
ownership, shared household facts remain household facts, even if delivered to
one user. Personal ownership must be declared by the business source.

Decay uses the original occurrence time and a configured half-life; retries,
reads and redelivery must not reset it. Window relevance rises from zero at
start to one at peak, remains one until deadline, and is zero at deadline.
Persistent relevance stays one until the underlying condition is cleared.
Unknown observations do not clear a previously active condition. Expiration of a
request invalidates that request, but does not resolve a separate device issue.

The policy manifest and conformance fixtures are canonical across Rust and Java.
Unknown reasons and invalid time models have zero score. Policy updates do not
change business lifecycle state. Ordinary running, recent activity, scheduled
execution and notification priority alone do not establish attention eligibility.

The output contains items, evaluatedAt, nextRefreshAt, policyVersion and
sourceErrors. Source failures must not be represented as an authoritative empty
view. Actions continue through their business Facades with fresh permission and
state checks. Only confirmed completion removes an item; accepting a device
command is not confirmation that the condition was resolved.

Current adapters read pending Dialogs from their authoritative store, applying the
current audience, expiry and status on each read. Optional `attentionContext`
can declare `dialog.pending`, `task.userDecision` or `schedule.decisionRequired`.
Without it, pending Dialogs use household association and a 15-minute half-life.
Task failure, notification priority and schedule trigger times are not inferred
as user-decision facts.

Standard device facts cover safety alarms (`state.waterDetection` `wet`/`dry`,
`state.smokeDetector` `alarmState` `detected`/`clear`, and
`state.carbonMonoxideDetector` `alarmState` `detected`/`clear`) and explicit
device maintenance conditions (`state.waterTank` `state` `critical`/`normal`,
`state.vacuum` `state` `error` vs healthy operating states normalized to
`normal`, and detector diagnostics on `state.smokeDetector` and
`state.carbonMonoxideDetector` where `faultState == "fault"`,
`serviceState == "expired"`, or `contaminationState == "critical"` map to
`maintenance` vs explicitly healthy diagnostics normalized to `normal`). Other
readings, including `warning`/`unknown`/`testing`, do not create an incident and
do not resolve an existing incident. Detector maintenance observations use a
separate optional `condition: "maintenance"` record (`device:<entityId>:<capabilityId>:maintenance`)
so safety alarms and maintenance issues never overwrite each other. The small
retained device projection preserves each episode across restarts and Space
execution-mode migration. Its CAS revision is owned by Attention, independent of rebuildable Twin cache
counters. Source ingestion persists a bounded set of ordered facts before
replacing the Twin cache: latest report, latest detection and latest explicit
clear. Their sequence comes from the existing durable `nowAttention` increment
namespace. A delayed detection survives a newer unknown, but cannot supersede a
newer explicit clear. A delayed clear cannot remove a newer detection. Unknown
changes verification only. The incident ID remains stable until another clear
boundary is observed. Delayed notification delivery does not replay source facts.

List reconciliation only bootstraps an absent source record from canonical Twin
state, including retained-history recovery; a live source record wins a racing
bootstrap. Afterwards the durable source facts own lifecycle state. Device
metadata and retained episodes cover cold/missing caches. The portable Attention
payload contains `entityId`, `capabilityId`, optional `condition` (omitted for
the primary condition; `"maintenance"` for detector maintenance diagnostics),
and nullable `latest`, `detected`, `cleared` observations (`sequence`,
`timestamp`, `value`). Imports preserve the source sequence floor as well as the
separate CAS revision. This keeps source ordering valid after a restart, a cache
rebuild and execution-mode migration.

Additional live Space-owned recovery adapters read directly from authoritative
persisted stores without inventing secondary queues:
- `task.manualRecovery` (`source.kind: "automation"`, `source.id: "<automationId>"`):
  persisted incomplete Automation mutations (`RunLifecycle` pending `create`,
  `update`, or `delete` markers, i.e. `saveIncomplete`), excluding internal
  Group projection automations. Ordinary failed executions remain ineligible.
  Completion or deletion clears the marker and immediately removes the item.
- `system.manualRecovery` (`source.kind: "integration"`, `source.id: "<integrationId>"`):
  persisted broken Integration connections (`ConnectInfo` statuses
  `disconnect_remote_failed`, `disconnect_local_failed`, `cleanup_pending`, or
  `unavailable`). Normal `active` and in-flight `disconnecting` connections
  remain ineligible. Reconnecting or finishing cleanup clears the item.

All timestamps are epoch milliseconds. `sourceUpdatedAt` is the underlying
state-change timestamp, not a heartbeat or proof of current connectivity.
`verificationRequired` marks a retained issue whose current reading is unknown.
Only one execution owner serves a Space; local and cloud candidates are not
merged into a second queue. Source errors remain visible alongside usable items.
