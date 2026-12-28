# Independent resource read failures

Independent resource reads isolate errors at the smallest boundary whose outcome
is known. Facades own the complete outcome; adapters preserve it. Atomic writes,
prepare/commit and dependent workflows retain their separate failure contracts.

Validate the complete request and Space authority first. Invalid input and
permission/authentication failures fail the request. A failed common enumeration
or mandatory shared read fails the request when no reliable complete scope can be
established. Never catch such errors and return an empty successful directory.
Storage batch readers must report unresolved failures, never omit failed keys as
if they were absent. Isolate only failures whose affected resource is known.

For selected reads preserve normalized request order, one item per unique ID.
`found: true` carries a definition. `found: false, reason: not_found` means the
resource is confirmed absent in the authorized view. `found: false,
reason: unavailable` carries a structured `problem` and means the read failed;
it does not establish absence. Consumers must inspect `reason`, not infer
absence or delete local records from `found: false` alone.

A known definition whose optional projection failed remains `found: true`.
Retain its identity and authoritative definition fields and attach `problem`.
Omit unknown derived fields; empty arrays, false, zero and null are values, not
failure substitutes. Device Group member projections use
`GROUP_MEMBERS_UNAVAILABLE`; their persisted applyState is unchanged by a read.

Complete lookups, including any number of confirmed not_found items, return
`success`. Item/projection failures with reliable remaining results return
`partial` with data and ID-scoped warnings. If every selected lookup is
unavailable, return `error` with per-item diagnostics in error.details.items.
A directory that enumerated all definitions retains unavailable definitions and
returns partial; it does not silently shorten the directory.

Full and Essential preserve identical outcomes, item identity, reason and
problem/warnings. Essential may omit executable source and localize display
values. UI renders healthy results and local errors; tools retain the canonical
result. No client read/rebuild fallback, automatic absence inference or hidden
retry is introduced. Required evidence for a dependent mutation remains required.

## Capability definitions

`/app/integration/capability/detail/get` returns visible definitions in
`capabilities` and one `items` receipt per distinct capability ID in first-request
order. Each receipt contains `requestedId`, `found`, and optional `reason` and
`problem`. Definitions remain keyed by `capabilityId`. Missing and hidden IDs both
return `not_found`. An unresolved visibility owner yields `unavailable` without
disclosing a definition. Mandatory shared reads and authority errors fail the request.

When documentation is requested, a missing exact guide retains the definition
and adds a `CAPABILITY_DOCUMENTATION_UNAVAILABLE` problem with
`details.requestedId`. Omit `yamlContent` and `examples` for that ID. Reading
metadata alone never requires a guide. Clients preserve the Facade outcome
and use the receipts directly.

## Device online status

`/app/presentation/device/online/list` keeps the compact `devices` response for a
complete read, including an empty selection. When an individual online projection
fails, retain every healthy observation in `devices`. Add `items` in normalized
request order, one receipt per distinct ID. Here `requestedId` identifies the
device and `found` refers only to its online projection. A present observation
(including a real `unknown`) is found. A missing or unsupported projection is
`found: false, reason: not_found` and says nothing about device existence.
An unreadable projection is `found: false, reason: unavailable` with an
`AVAILABILITY_UNAVAILABLE` problem carrying `details.requestedId`.

Apply the selected-read outcomes above, including warnings on partial results,
per-ID receipts in `error.details.items` when all reads fail, and request errors
without per-ID receipts on authorization or shared storage failures.

## Recent device activity

`/app/device/activity/recent/list` validates Space read access and the entire
`since` window before reading the Space device inventory. Authorization,
enumeration and shared read failures fail the request. Keep each readable
in-window update, including one from another capability of the affected device.
Availability contributes only a committed transition at its change time.
Never generate an activity from a problem, a heartbeat or a read-time expiry.

A complete read keeps the original `since`, `from`, `until` and `updates` shape,
including `updates: []` for a quiet window or empty inventory. When any device
has a read problem, include `items` with one receipt per enumerated device in
ascending device ID order. `requestedId` is the device ID. Here `found` describes
the activity read, independent of device existence. It is true for a complete
read (including a quiet device), or when some matching activity survives a
projection failure. Affected items have a `problem` with `details.requestedId`.
Use `AVAILABILITY_UNAVAILABLE` for an unreadable availability projection and
`RESOURCE_UNAVAILABLE` for a failed latest read, including failure of both.
A device with a read problem and no usable in-window update has
`found: false, reason: unavailable`.

Return `partial` and one warning per affected device whenever any device has
a useful result. This can include an empty updates array. When every device
read is unavailable, return `error` with code `RESOURCE_UNAVAILABLE` and
`error.details.items`. Full and Essential preserve the same IDs and problems.
Consumers keep useful updates and show incomplete results alongside the affected
device IDs. Only a successful empty read confirms no matching activity.

## Current entrypoints

- Space invitation list uses authoritative pending memberships, then isolates
  each Space lookup in `items`. Known Spaces survive missing inviter profiles
  with a scoped problem and omitted inviter fields. Its backend-owned
  `invitations` projection contains usable invitations. All unavailable lookups
  fail with `error.details.items`; mandatory enumeration and authentication
  failures remain request errors. See `space-presentation-v1.md`.

- Device list and detail retain Group definitions when their member/Twin
  projection fails; the Group's capabilities, visible capabilities and Blueprint IDs remain unknown.
- Automation detail uses `items: [{requestedId, found, reason?, automation?,
  problem?}]`, not an uncorrelated automations array. The list endpoint retains
  its automations summaries array. Automation definitions use the entire Automation
  as the failure boundary: unreadable source, capabilities or exposed declarations
  make that selected item unavailable, with no partial Automation object. Other
  selected Automations remain independent. Tags are an explicit lightweight filter
  exception and may degrade to an empty array. Full/Essential keep the same outcome.
  Source/internal program ID rejection remains
  request validation; known user program and Automation Group lookups are isolated.

- Device and Entity state retain ordered items when a selected Group or observation
  read fails. An unavailable item has no resource or fabricated latest/online values.
  All-unavailable diagnostics live in error.details.items; shared cache/online reads
  and strict visibility consumers still fail the request. Location aliases retain
  the caller's requestedId in diagnostics.

- Group detail, general Entity list/detail and reference candidates retain known
  definitions when member/runtime projection fails; unknown capabilities, visible capabilities, tags,
  active and issue are omitted. Selected Group definition/name failures use
  unavailable items, never not_found.
- Integration batch detail completes mandatory shared context reads before
  selected-ID lookups. Per-ID detail failures are isolated; shared failures remain
  request errors.
- Widget selected values strictly decode only value/next, preserving legal null.
  Configuration reads never decode runtime value/next. Detail and presentation
  rows retain known definitions and omit failed configuration/value projections.

- Dashboard management list/detail project Widget identity summaries, without decoding
  unrelated configuration or observations. Weather type is defined by its source;
  an unreadable detail location retains the Card and its `status: found`, with
  an item-scoped problem. Confirmed missing Cards remain `status: not_found`.
- Canvas static content and Automation overview retain each Widget definition when
  a configuration/value projection fails. Unknown fields are omitted and the Widget
  carries a problem. Canvas entity metadata is similarly scoped after mandatory
  shared context reads. Even if every optional Widget projection fails, known
  Card/Automation definitions remain useful and the outcome is partial, not empty.

The Device static view uses the same Card/Widget projection boundary and diagnostics.

## Notifications and Dialogs

The Space retains Notifications for 24 hours from the source timestamp. Dialogs
are retained while pending and for three days after their terminal transition.
There is no count cutoff. List returns every retained record visible to the
caller. `/app/dialog/detail` takes `dialogIds` and `/app/notification/detail`
takes `notificationIds`. Each takes one nonempty array of nonblank strings.
Trim and deduplicate IDs in first-seen order before lookup. Each selected item
uses `requestedId`, `found`, and either `resource` or a scoped reason as above.
Audience-invisible and expired-out-of-retention records are absent in this view.

A Dialog whose owner cannot be verified is unavailable, never actionable.
When this affects a list, retain the usable `dialogs` and add `items` with
one receipt per visible ID (definitions stay in `dialogs`). All unavailable
returns error.details.items. A partial list cannot establish absence for an
unavailable ID. A known closed owner expires pending input without replaying
defaults. Reply validates the live owner independently and never retries.
