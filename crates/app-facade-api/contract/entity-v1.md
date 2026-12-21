# General Entity reads

All reads use authenticated tenant and Space. Device, Automation and Widget types
belong to their dedicated domains. Location, AppClient and MessagingClient are
built-in Entity types. The two client catalogs accept an exact type without a
Provider or Connection filter. They do not enumerate Groups or Web sessions.
Resolve every retained client ID again within the authorized Space. See
[chat selection and delivery](messaging-route-updates.md).

- `/app/entity/list`: `{entityType, includeGroups?, integrationId?, connectId?}` returns `{entities: [EntityMetadata]}` for the
  exact type, including same-type Groups by default. `includeGroups:false` reads only
  ordinary entities. A Provider filter selects ordinary source resources only;
  `connectId` requires `integrationId`. There is one list, with no mode or refresh.
- `/app/entity/detail/get`: `{entityType, ids}` returns ordered deduplicated
  `{items: [{requestedId, found, reason?, entity?}]}`. `entity` is exactly the same
  metadata model as a list row; callers with known IDs need not list first.
- `/app/entity/state/get`: `{entityType, ids}` (one or more nonblank IDs before
  deduplication) returns ordered `{items: [{requestedId, found, reason?, resource?, problem?}]}`.
  `resource` is `{entityId, latest: [{capabilityId, state?, event?, log?}]}`.
  Ordinary observations come from persisted latest state without refreshing a Provider;
  managed Twin availability (`<domain>.<entity>.state.online`) is projected at read time from
  `TwinAvailabilityManager` with explicit `online | offline | unknown` tri-state when the Twin
  supports availability detection (unsupported Twins omit it). Groups read their own
  observations without expanding members.
  Saved Locations read their Twin observations, including retained current weather
  only when its coordinates match the saved Location. Weather from an old address
  is omitted; reads do not fetch replacement weather. Existing AppClient and
  MessagingClient endpoints return `latest: []`. Failed per-ID Group or observation reads use `unavailable`
  with a structured problem and no resource; they never imply absence or empty state.
  Mixed reliable/failed reads are partial; all-unavailable returns error with
  error.details.items. Input, authority and mandatory shared-read failures remain
  request errors. Missing resources use
  `found: false, reason: "not_found"` and omit resource. No observations is not missing.
- `/app/entity/history/list` remains independent and returns all retained matching records, with optional explicit time bounds.

Metadata contains id, name, entityType, integration?, connectId?, active, capabilities, visibleCapabilities, mediaEligibility?, data,
tags (Blueprint IDs), availabilityStatus?, issue, group and entityIds (Group members).
Runtime projection separates internal execution support `S` from external
projections: `capabilities` (`C = S ∩ {visibility != internal}`) retains the
complete public callable set and excludes `interface.ui.visibility: internal`
capabilities (including `basic.app.command.*Webrtc*` on `AppClient` and raw
media/WebRTC transport leaves on devices); `visibleCapabilities` (`V = C - shadow(S)`)
is the default UI/Agent discovery set after author-declared shadow rules over
`S`. Both use the same capability-part notation. Explicit external calls may
still use a shadowed public capability, never an `internal` one. Optional
`mediaEligibility` (`{liveVideo?, listenAudio?}`) reports structural live-media
entry-point availability derived from `S` without probing providers; omitted
fields mean unknown.
An empty visible list is authoritative; an omitted list means its projection is
unknown and must not fall back to the complete set. No caller recomputes shadow.
It contains no current capability values. Full retains the complete metadata.
Essential omits Blueprint tags, ordinary entityIds, absent optional values and
redundant built-in data identity fields, while preserving `mediaEligibility`. It preserves arbitrary Integration data,
including Provider-local data.id, falsy values and Group entityIds. State payloads
are not trimmed; only declared observation timestamps are localized by the shared
presentation-time rules. No arbitrary business-data timestamp inference is used.

List, detail and state respect installed Provider and persisted source visibility.
Ordinary reads accept Provider-owned Twins only. Groups are read from independent
definitions; their derived Twins cannot masquerade as ordinary entities.
Provider-defined types resolve installation through their parent Integration.
Built-ins are scoped to the current Space and reject Provider filters.

## Device sources

`/app/device/list` accepts `{includeGroups?, integrationId?, connectId?}` with the
same source filter semantics. Its rows contain standard Device metadata, never
card relationships or current observations. UI Resources and House compose domain
reads; they do not require a multi-type backend catalog.

`/app/device/source/resolve` is a read-only onboarding helper. Input is
`{integrationId, connectId?, sourceIds}` (one or more nonblank opaque IDs before
ordered deduplication). A connected Provider requires one exact Connection; a
direct Provider omits it. Each result is `{requestedSourceId, found, entityId?,
reason?}`. Missing IDs return `not_found`; multiple canonical IDs for one source
identity fail the request. Only installed, visible Provider-owned Devices match.
The operation never synchronizes sources or returns metadata, state or cards.
Source synchronization remains `/app/integration/entity/refresh`; onboarding reads
standard Device metadata only after an explicitly successful synchronization.

General Entity list/detail and reference candidates retain Group definitions when
optional projection fails. `capabilities`, `visibleCapabilities`, `tags`, `active` and `issue` are omitted
when unknown, with `problem`; confirmed empty/false values remain valid. Selected
definition failures are unavailable items. Selected reference-name reads preserve
the same ID order and diagnostics. See [independent reads](resource-read-failures-v1.md).
