# Device UI presentation

[Canonical capability compatibility](capability-compatibility-v1.md) governs schema evolution and write admission.

Device-specific UI adapters use `/app/presentation/device/*`. All three are
read-only, use the standard App Facade envelope and follow Space-mode execution:
cloud Spaces execute in the cloud; local Spaces execute on their selected Hub.
They have no native Agent, external CLI Skill, MCP or CLI entrypoint. Shared
`/app/device/state/get`, list, detail and bounded history remain domain APIs.

- `/app/presentation/device/view/get`, `{deviceId}`: `{deviceId, primaryViewId, views, widgets, twin}`.
  Reads the unique hidden Device render definition, preserving exact Widget/Twin
  bindings. Disabled devices can have empty definitions. Multiple anchors fail rather
  than choosing an arbitrary visible Card. Widgets contain configuration, never values. The optional `twin` metadata is
  returned even when a known device has no render anchor.
- `/app/presentation/device/history/series/get`, `{deviceId, capabilityIds?: []}`:
  `{deviceId, series}` with per-capability decoded `states`, `events`, `logs`. Empty
  capability selection reads all series. This preserves chart structure; the shared
  Device history Facade returns the complete retained matching business timeline.
  Both use the same pure retained-fact reader and source retention window. Series
  adds no per-capability count clipping and never triggers compaction or cache
  repair. See history-v1.md.
  Each selected series may include a display-only `valueOptions` map keyed by
  the exact top-level payload field, for example
  `{"lockState":[{"value":"notFullyLocked","title":"Not fully locked"}]}`.
  The canonical capability determines the vocabulary. Use request fields for
  command logs and response fields for state and event data. Resolve each
  field's own dictionary, including dictionaries owned by a composite.
  Return one entry per distinct observed String code with a known title,
  sorted by code. Include elements of repeated String fields. Exclude other
  fields, missing metadata and empty option lists. Prefer the current Space
  language and fall back to English. Clients display the original value
  when a title is absent and refresh open history on presentation changes.
  Missing display metadata never suppresses a series. Original observations,
  their order and repetitions, and the shared history API are unchanged.
- `/app/presentation/device/online/list`, `{entityIds?: []}`:
  `{devices:[{entityId,state,observedAtSec?,changedAtSec?,updatedAtSec?,revision?,reason?}]}`. Normalizes and
  deduplicates selected IDs, preserves request order, and returns one row per selected
  Device whose provider supports managed availability detection (unsupported Devices are
  omitted). `state` is explicit tri-state `"online" | "offline" | "unknown"`: never-observed
  supported Devices return `state: "unknown"` with `reason: "not_observed"` and omit
  `observedAtSec`, `changedAtSec`, `updatedAtSec`, and `revision`; stale observations resolve to
  their configured stale state (`unknown` or `offline`) with `reason: "stale"`. An empty
  selection returns no rows. It never probes a device or reads physical `TwinLatest`.
  A failed per-device read omits only that observation and adds ordered `items` as
  defined by [independent reads](resource-read-failures-v1.md#device-online-status).
  Never substitute `unknown`, an offline observation or a cached state for a read error.
  The shared
  `/app/device/state/get` and `/app/entity/state/get` APIs project the same canonical
  `state.online` observation into `latest`.

Device details and Device Group State tabs read static bindings first, then use
shared selected `/app/device/state/get` and `/app/widget/value/get` observations. Canvas
content reuses static Card assembly; it does not call the single-device view API.
History renderers request chart series only when needed. The Devices directory
publishes its reliable Device definitions before independent display metadata or
online reads finish. Each failed section retains its own error/retry; unavailable
online is unknown, and unavailable rooms do not mean unassigned. Canvas similarly
keeps definitions and reliable/cached values while exposing scoped observation
errors and retry. These reads never refresh
providers, change Twin lifecycle or initialize new business resources.

The backend adapters own visibility, unique render-anchor validation and existing
series filtering. Managers, persistence tables, group aggregation, generated
Automations and push protocols are unchanged. Only the namespaced UI routes are registered.

Use the [Integration presentation dictionary](integration-presentation-v1.md)
for current state codes and discovery choices. Share this metadata across
devices in the same Space and Integration. History retains its observed-only projection.
