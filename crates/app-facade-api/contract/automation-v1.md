# Automation controls and display names

These Space-scoped public operations accept user programs, including temporary Task Flows.
Generated Twin and Group programs remain internal resources. User Automation
definitions and runtime checks admit only `interface.ui.visibility: full`
capabilities and reject both `internal` and `protocol` capabilities (including
provider overrides inheriting a stricter canonical parent visibility).

- `/app/automation/start` accepts `automationId` and optional `timezone` and
  `locationSymbol` for execution text. Authenticated actor information is server-owned.
  Recurring programs are enabled; Task Flows are activated and triggered.
- `/app/automation/stop` accepts `automationId`, disables the program and cancels
  all its instances, including durable waits. Completed actions are not undone.
- Both return a control receipt with `automationId`, `accepted: true` and
  `stateStatus`. Known observation includes boolean `enabled` and `running`;
  unknown observation omits both and carries `AUTOMATION_STATE_UNAVAILABLE`.
  Both are Facade success. A short Task Flow may already be idle when start
  returns. Essential preserves the same receipt and warnings as YAML. Input,
  authority, prerequisite and control failures remain canonical errors. See
  [control receipts](automation-control-v1.md); never replay accepted control
  to repair an observation failure.
- `/app/automation/rename` accepts only Standard Automations (`AutomationUtil.is_std`),
  excluding Group entity IDs. Twin, Group, Temporary and other prefixed internal
  programs cannot be renamed here. Rename a Group through its Group operation.
  It accepts `automationId` and a nonblank `name`, and returns
  `{automationId, name}`. It changes display metadata without parsing, compiling,
  replacing script source, creating a snapshot or restarting a generation. Public
  list/detail and UI labels use this display name. Ordinary source edits preserve it;
  snapshot rollback restores the snapshot's configuration.
- `/app/automation/description/update` accepts `automationId`, `expectedScriptHash`
  and at least one of `description` or nonempty `varDescription`. It validates the
  exact source hash and parses the rewritten description. `name` is rejected; use
  rename. The script's authored root name remains available in the script itself.

Inputs are closed objects. The schema is `schema/automation.v1.schema.json`.

## Definition save preconditions

A successful definition save enables a Task Flow, whether newly created or
replacing an enabled or disabled definition. `restoreEnabled` has no effect on
Task Flows. Saving does not trigger their tasks. For Recurring updates,
`restoreEnabled` defaults to `true` and preserves the previous enabled intent;
`false` leaves the saved Recurring definition disabled. The backend owns this
policy. A later explicit stop remains a separate, effective operation.

`/app/automation/save` creates when `automationId` is absent. Updating an existing
Automation requires `expectedScriptHash`, copied from the definition originally
read through detail/get. Creation must omit it. The source identity covers YAML,
companion source files and SDK version, excluding diagnostics and display names.
The Facade compares the original identity under its existing edit lock before
snapshots, compilation, stopping, Widget changes or definition writes. A mismatch
returns `PRECONDITION_FAIL` (`AUTOMATION_CHANGED` in the message); a deleted target
returns `NOT_FOUND`. Neither result creates, replaces or disables an Automation.
A definition change during lock acquisition is also a precondition failure.

Callers retain their draft and stop. They must not reread a fresh hash and replay
the old draft, retry, merge or overwrite automatically. A later save requires a
new decision based on the current definition. CLI passes the caller's hash and
performs no extra read. New creation needs no additional read. Full/Essential
select response presentation and do not change the version precondition.

For `/app/automation/save`, `/app/presentation/automation/overview/save` and
`/app/automation/snapshot/rollback`, the definition
is committed before the optional attempt to restore the enabled state. If that
attempt is rejected or unconfirmed, the Facade returns `partial` with the
Automation ID and `restoreIssue` (`failed` or `unconfirmed`). Rollback also
includes the snapshot ID. Its `enabled` field is omitted when the post-write
observation is unavailable. A newer user stop or definition change supersedes a
pending restoration without changing the successful definition save. Read
current state before deciding whether to enable.

`/app/automation/delete` returns `success` when all targets complete and `partial`
when `deletedIds` and `failedIds` both contain IDs. A batch with no completed
targets returns `error` with its per-target details. These outcomes apply to direct
calls and prepared commits, in Full and Essential presentation.

A partially deleted definition remains available for deletion with the same ID.
Existing cleanup steps tolerate resources already removed by an earlier attempt.
An already absent and cleaned definition is a completed delete target.

## Single execution control and evidence

- `/app/automation/instance/list` takes `{automationId}` and returns
  `{instances: [{threadId, instanceId, revision, phase, startedAt}]}`. Only active
  runs are listed, oldest start first. `phase` is `EXECUTING`, `WAITING`, `QUEUEING`
  or `STOPPING`. Full times are epoch milliseconds; Essential uses Home time.
- `/app/automation/instance/stop` takes `{automationId, threadId, instanceId}`.
  It fences that instance, captures its execution facts durably, and closes it.
  It leaves other instances and future recurring triggers enabled. The response
  is `{automationId, threadId, instanceId, state, outcome}`. `STOPPING` means the
  executing worker has not completed capture; repeat the same request to observe
  completion. `FINISHED` reports the authoritative terminal outcome. A run that
  completed before the stop request keeps its actual outcome; ordinary success
  may already have discarded its details. Already performed effects are not undone.
  A started external call without a result is uncertain, not a confirmed failure.
- `/app/automation/diagnostic/get` takes only `{automationId}` and returns
  `{diagnostics}`. Every retained execution record includes its complete `logs`
  array. Records and logs are newest first; there is no public cursor, limit,
  separate metadata listing or per-instance log request. The backend consumes
  internal journal pages without removing events or truncating their contents.
  Each thread exposes its latest 10 retained terminal instances across revisions.
  Failed/interrupted, DEBUG and explicitly stopped/captured executions share this
  quota; ordinary successful runs retain no completed execution detail. Active
  captures are additional. Retention has no age expiry and is unchanged by reads.
  Internal storage may buffer about 20 records before trimming to 10; buffered
  older records remain unavailable. Deleting the Automation removes its evidence.
  Missing or damaged log bodies set that record's `logsMissing` to true and yield
  a `partial` Facade outcome with `DIAGNOSTIC_LOGS_UNAVAILABLE` warnings. Metadata,
  other instances and all successfully read log events remain available. An empty
  retained record list is a successful `{diagnostics: []}` response.

Events contain `sequence`, `timestamp`, `kind`, `operationId`, `level`, `message`
and `details`. Ordinary events describe actual action/read requests, their results,
and scheduled waits. Paired events share an operation ID. Schema-declared sensitive
request fields are excluded. DEBUG adds internal compiler/interpreter flow. JSONL
storage uses epoch milliseconds; Essential renders timestamps in Home time without
changing stored instants. Agent fetches source through the standard source interface;
execution records never duplicate the original Plan or source.

Management events and last-run state remain separate; ordinary completed runs do not
append activity history. Checkpoints persist only new immutable JSONL segments and a
constant-size head reference, plus runtime memory. An empty segment is not written.
The Plan is fetched by automation/thread and must match the run's revision; a missing
or changed Plan ends the old run. Generation and ownership checks still apply.
A process crash can lose events since its last checkpoint. Explicit stop confirms
completion only after available evidence has been saved, before checkpoint cleanup.
