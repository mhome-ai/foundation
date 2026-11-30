# Device lifecycle outcomes

`/app/device/enable` and `/app/device/disable` accept `{ids}` for exact physical
Device IDs. Tenant and Space come from authenticated context. All IDs and enable
metadata are validated before projection commits. Groups use their separate
application lifecycle.

Enable data contains `requestedIds`, `enabledIds`, `alreadyEnabledIds`, `pendingIds`
and `issues`. Disable uses `disabledIds` and `alreadyDisabledIds` instead. ID arrays
preserve normalized request order. Each issue contains `deviceId`, `stage`, `code`
and `message`. Stages are `projection`, `cleanup` or `confirmation`. Issues are
ordered by requested Device, retaining stage order within one Device.

Preparation errors before commits return an ordinary error. Once commit or cleanup
work has started, retain per-Device commit errors and confirm the persisted final
lifecycle. A failure for one Device does not erase another Device's completion.
`pendingIds` means the requested final lifecycle could not be confirmed, not that
no effects occurred. An issue may remain even when final lifecycle is confirmed:
a command can commit before its error is received. Do not turn an unknown result
into a successful or effect-free failure result.

A nonempty `pendingIds` or `issues` returns `partial`; clean completion returns
`success`. Confirmation-read failures preserve previous confirmations and return
the remaining IDs as pending with their confirmation issues. Failed commits get
one confirmation read and do not consume the asynchronous confirmation wait by
themselves. Full and Essential retain the same result fields; clients do not
rebuild this outcome.

Disable persists `disabling` before cleaning derived resources and writes
`disabled` only when cleanup completes. Failed or interrupted cleanup stays
retryable through the same disable operation, including after a restart. Enable
rejects `disabling`. No additional lifecycle database or automatic retry service
is introduced. Source devices, Device identity and retained Device history remain.

List, selected detail and the Device UI entry expose `lifecycle`. `active` is its
boolean projection (`enabled` only); generated Card presence is separate metadata.
UI displays unfinished cleanup and offers retry-disable. Refresh after either
successful or failed mutations reads the authoritative state; local UI toggles do
not manufacture a completed lifecycle.
