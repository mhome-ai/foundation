# Canvas layout and card combo

[Canonical capability compatibility](capability-compatibility-v1.md) governs schema evolution and write admission.

## Blueprint presentation and collection commands

Combo items may carry `presentation: {mode, blueprintId, roles, gridSizes,
fusionSizes}`. Mode is `grid` or `fused`. Roles bind exact `cardId`/`viewId` pairs covering every member once.
`gridSizes` and `fusionSizes` preserve independent sm/md/lg widths/heights; active
root `layouts` remain the only placement authority. Grid members are validated
against gridSizes while fusion is active. Missing presentation retains Grid.
The initial templates accept only ordinary logical-device Cards, excluding
business Group Cards. Offline observations never change template selection.

Creation always keeps ordinary Grid; a unique full-coverage match is offered
as ready eligibility for explicit opt-in fusion. Explicit `/app/dashboard/canvas/combo/presentation/update`
takes `{canvasId, comboId, expectedRevision, mode}` and returns the ordinary
layout snapshot. Switching to Grid restores saved grid size at the current anchor,
or finds a nearby free placement without moving other roots. Split and one-leaf
cleanup use the same collision-safe recovery. Copy remaps Card references in roles;
move keeps them. Changed primary views invalidate bindings. Missing templates or
renderers show a generic member entry at the active size; reads never resize or
rewrite saved Canvas layout. Re-entering fusion validates the current definitions.

`/app/dashboard/canvas/collection/command` takes `{canvasId, itemId,
action: "setPower", power: boolean}` or `{canvasId, itemId,
action: "setBrightness", brightness: number}` (1..100). It requires Space write
authority but no Canvas expectedRevision: it snapshots and validates current
membership/binding, permissions and supported commands before dispatch. The server
deduplicates actual entity/capability targets; ordinary on/off members are skipped
for brightness, never switched as a side effect. No business Group is created.
The same endpoint accepts these strictly closed Batch 3 actions for ready static
fused groups and ready dynamic scene cards (never changes Canvas revision):

- `{canvasId, itemId, action: "setCoverCommand", command: "open"|"close"|"stop"}`.
- `{canvasId, itemId, action: "setCoverPosition", position: number}`: finite 0..100 inclusive.
- `{canvasId, itemId, action: "turnOffClimate"}`: no other payload fields.

Cover commands require the bound cover pattern, visible `command.coverControl`
and positive discovery evidence. Require an advertised command or setting.
Prefer `opening`, then `tiltOpening` when only tilt is supported. The single-axis
action must satisfy every `requiredSettings` entry. Unknown requirements, a
required second axis or missing evidence prevent dispatch. Clamp known limits
per member. Travel `position` is never used.
Thermostats send `setThermostatMode {hvacMode:"off"}`,
respecting known `supportedSettings` and `selectableHvacModes`. This changes HVAC
only, matching the single-device HVAC control; it does not force an independent
fan mode or shared setpoint. Standalone fans send `setFan {mode:"off"}` only when
selectable, else `{speed:0}` only when writable speed is explicitly advertised;
otherwise skip. Only supported bound patterns participate. Unsupported and
duplicate targets retain explicit member-scoped reasons. Immutable attributes come
from the Twin. Mutable attributes use the provider data reader. An unreadable
declared attribute prevents dispatch to that member. Temperature bounds support
C, F and K. Disabled members skip with `device_disabled`.

Preflight precedes fan-out. At most eight members execute concurrently, with
ordered receipts and up to 15 seconds per member within the request budget.
Authorization failure before dispatch rejects the call. After a dispatch, retain
receipts and fail revoked and unstarted attempts as unauthorized. No automatic
retry, persistent operation receipt or cross-device rollback is implied.

Output is `{spaceId, canvasId, itemId, outcome, members}`. Members carry
`{cardId, viewId, entityId, outcome: dispatched|failed|skipped, reason?}`.
With any dispatch the outcome is `complete` unless a member failed (`partial`).
With no dispatch, any failure yields `failed` and all skips yield `skipped`.
A declared action on a ready item with an empty optional target role returns
`{outcome:"skipped",members:[]}` with outer success and zero warnings.
An undeclared action is `BAD_REQUEST` even if its target would be empty. The outer status for partial and failed results is `partial`, with one
warning per failure. Complete and skipped return success. Household history
records the action, target IDs, public parameters and outcome, excluding raw
member errors. Canvas content retains useful cards with partial status and
ID-scoped warnings for failed combo or collection projections.

Canvas, combo, collection and excluded entity IDs have 1–512 Unicode
scalars with no outer whitespace or embedded CR, LF, U+0085, U+2028, U+2029 or
U+FEFF. A canvas ID cannot be `_`, including recommendation requests.
Expected revision is in 0–2147483646. `dispatched` means acceptance, not physical
effect. Current state always comes from actual member reports. Only all members
confirmed on selects the off target; mixed/off/unknown selects on. Brightness
targets the currently supported dimmable cohort. Read summaries are UI projections,
not persisted Twin state or combined History/Automation ownership.

The V3 UI uses arithmetic mean with a secondary min/max range over readable
supported observations (zero retained, unknown omitted and diagnosed). Presence
and motion remain distinct source semantics; motion inactivity never means absent.
History trends use per-source observations, displaying gaps and incomplete coverage
honestly; unavailable history leaves the current mean/range visible.

Canvas owns one versioned layout document for every Dashboard placement. Card
bodies own content, views, business references and size-only `defaultSizes`.
`cardIds`, absolute leaf positions and parent membership are read projections,
never independent stored placement authorities. Physical Device parentage does
not change this presentation model; arbitrary logical Cards can be composed.

The layout schema is `schema/canvas-layout.v1.schema.json` (`schemaVersion: 2`). Root coordinates are
Canvas-global; member coordinates are relative to their combo. Each item
has independent sm/md/lg layouts, limited to 4/8/12 columns respectively. Atomic
Cards and combo members have width 1–4 and `w = 1` must have `h = 1`; Collections
and fused combos require `w >= 2`. Members
are leaf Card references, never nested combos. IDs are unique and leaves
cannot be placed twice. Siblings cannot overlap; children must fit within their
outer rectangle. Coordinates use nonnegative signed-32-bit integers. The UTF-8
layout document is at most 256 KiB.

`/app/dashboard/canvas/content/get` returns all leaf definitions, `revision` and
`layoutDocument`. Observations remain independent and do not advance layout
revision. Opening the Dashboard or switching profiles never repacks a saved
layout. Default dimensions are used only when creating a placement.

## Commands

All three collection commands require current-Space write authorization and
`expectedRevision`. They return `{spaceId, canvasId, revision, layoutDocument}`;
creation also returns `createdItemId`. The backend owns validation and the whole
operation. A stale revision changes nothing. An optional `rootDrafts` array includes unsaved root placement changes for up to
three distinct profiles in that same commit. `rootDraft` remains supported for a
single profile; the two fields are mutually exclusive. Ordinary layout updates
may include `rootDrafts` for profiles other than their main `layoutSize`; organize
may include all edited profiles before arranging its selected profile.

- `/app/dashboard/canvas/combo/create`: `itemIds` selects two or more roots.
  Existing combos flatten to leaves; leaf identities and current dimensions
  remain. Fixed-pass first-fit packing compares original, area, height and width
  order across available widths. Choose smaller bounding area, then greater
  width, with deterministic ties. No rotations, resizing or optimality guarantee.
  Place the resulting outer rectangle near the selection without moving others.
- `/app/dashboard/canvas/combo/split`: `comboId` expands members
  at outer-position plus local-position in every profile, preserving current size.
- `/app/dashboard/canvas/combo/layout/update`: `comboId`, `layoutSize`
  and all `members` replace that profile's local layout. Alternatively `reset:true`
  repacks within current outer width and height. Omit `members` when resetting.

`/app/dashboard/canvas/layout/update` requires the originally read, nonnegative
`expectedRevision` for a manual replacement or any nonempty root draft. Omitting
it is `BAD_REQUEST`; a stale value is `PRECONDITION_FAIL` and changes nothing.
Pure `organize:true` without drafts may omit it to arrange the latest saved layout;
a supplied revision is still checked. Clients retain drafts on a failed save and
do not silently replace the original revision, merge, or retry a conflicting write.

A combo layout update applies its root drafts and member changes to a
private document, then validates the complete final geometry before saving once.
For example, a smaller outer rectangle and smaller members may be committed
together even when either intermediate geometry would be invalid. Other individual
layout operations remain strict; invalid final geometry never persists.

Ordinary drag, resize and organize also save Canvas layout and advance revision.
Organize treats a combo as one root, keeping its internal layout intact.
Group copy creates fresh container and Card IDs while retaining business refs;
move preserves member identity and internal layout. Cross-Canvas move commits
source and target Canvas documents together. Delete and resource cleanup prune
leaf references: one surviving member becomes an independent Card at its current
absolute position; zero members removes the container.

`/app/dashboard/canvas/list` and `/app/dashboard/canvas/content/get` include
`pendingDeletion: {canvas, itemIds}` when a Canvas has a staged deletion.
`canvas: true` identifies a staged whole-Canvas deletion. For card deletions,
`itemIds` contains the root or member IDs that were selected for deletion.
The read field is omitted after cleanup finishes.

Users can explicitly finish a staged deletion with `retryPending: true` on
`/app/dashboard/canvas/delete` for that `canvasId`, or on
`/app/dashboard/card/delete` with the selected pending `itemIds` as
`cardIds`. The backend processes the requested pending targets. An already
completed retry returns success with zero deletions.

Existing data is converted explicitly with old writers stopped, a verified
backup and conflict checks. Runtime startup never converts legacy placement or
silently deletes a database. Cloud Canvas records stay in the existing `canvas`
table with unchanged primary keys. Existing records require an explicit in-place
conversion and a verified backup before cutover. Aliyun must have local
transactions enabled on that table; existing tables without the feature require
provider support. No replacement Canvas table is introduced.

## Dynamic vertical scene cards (collection)

A `collection` is a root-only Canvas item, distinct from a static combo.
It saves `id: collection-<id>`, optional `title` (512 Unicode characters), all
three `layouts`, a collection `blueprintId`, a closed `scope` union (`space`,
or `room` with one `roomId`, or `rooms` with `roomIds`), and optional unique `excludeEntityIds`.
Empty exclusions are omitted; writes sort them. Root and member identities share
one uniqueness domain. Collections never nest, contain static Card IDs, create
Card rows, or create a business Group. Schema version remains 1.

The four Scene Card management operations under `/app/dashboard/canvas/collection/` are
`recommendations/get` (SpaceRead), `create`, `update`, and `delete` (SpaceWrite).
Writes require `canvasId` and `expectedRevision`, accept the existing mutually
exclusive rootDraft/rootDrafts, and serialize under the Space Dashboard lock.
Create additionally requires blueprintId and scope, validates the Collection Blueprint
catalog definition and every selected room, and returns LayoutSnapshot with createdItemId.
Initial sizes are sm 2×2, md/lg 2×3, clamped to columns and placed without moving
other roots. Update takes collectionId and optional title/scope/excludeEntityIds;
empty title clears it. Delete removes only the layout item, never Card rows.

Membership is resolved on live reads from ordinary logical devices, using their
surviving display Blueprint views in the authoritative owner catalog. A
role may opt into `includeSuppressed: true` (default `false`) to
also admit eligible display Blueprints that were suppressed by a higher-coverage
display Blueprint on the same entity, still evaluated strictly against
`visibleCapabilities` and display group rules. Only eligible role patterns enter
the panel; unrelated devices do not prevent recommendations. Exclusions are
entity IDs.
Readiness requires at least two distinct included entities globally. Each role counts
distinct included entities across its bound views for both bounds. No eligible
view may be dropped to satisfy a maximum. In particular, finite maxima do not silently discard arbitrary devices. Recommendations
are sorted by room order and Blueprint rank/ID, then whole-Space rank/ID. Optional
canvasId marks an existing blueprintId/scope pair as alreadyOnCanvas.

`content/get.resolvedCollections` is omitted when empty. Each entry carries status
ready/insufficient/unavailable, blueprintId, scope, optional roomName, roomNames or missingRoomIds, role bindings,
synthetic member Card definitions, availableDevices (including excluded devices),
and an unavailable problem when applicable. Synthetic Card IDs are
`collection-member::<collectionId>::<entityId>`; each view ID is its Blueprint ID, with ordinary
entity meta and Twin source. They are not top-level canvas.cards or persisted.
Each recommendation and available device contains `entityId`, `name` and a
nonempty `matches` array of `{role, blueprintId}` pairs, unique by Blueprint ID
and sorted by ascending rank then Blueprint ID. Optional `roomName` and
`primaryBlueprintId` identify the device room and first surviving display view
before role filtering. They confer no command authority. Available devices also include
`excluded`. Each included entity produces one Card with just those views in order.
The first determines `primaryViewId`. Every match binds its exact `{cardId, viewId}`
in the corresponding role. Dynamic commands select one bound view per entity in
the controlled role, preferring thermostat over fan for climate off, then catalog
order. Receipts identify each bound view, including skipped redundant bindings
(`redundant_binding`). No additional command is issued for those bindings.

A missing single room reports unavailable / Room no longer exists; catalog/read failures
remain local to that panel and do not mutate saved geometry. Authority failures
remain request errors. Insufficient members retain their projections and editor
candidates so scope/exclusions can recover them.

The closed scope union is `{"kind":"space"}`, `{"kind":"room","roomId":"a"}` or
`{"kind":"rooms","roomIds":["a","b"]}`. The latter requires at least two distinct
valid IDs. Creation and explicit scope changes reject unknown rooms and persist
IDs in Unicode scalar order. Recommendations only enumerate Space and single
rooms. Compare both the Blueprint ID and the exact scope for alreadyOnCanvas.

For multiple rooms, union existing room device IDs once before matching. Report
`roomNames` by room index (then ID), and sorted `missingRoomIds`, omitting empty
lists. Any unreadable device in the union makes the scene unavailable. If no
rooms remain, return unavailable with `not_found` and "Selected rooms no longer
exist", empty roles, members and available devices. If only some rooms were
deleted, preserve ready or insufficient status with `partial_scope` and "Some
rooms in this collection no longer exist". All problems produce a partial
content response with a collectionId warning. Ready scenes remain controllable
over surviving members. A plain insufficient result produces no warning.

Collection command dispatch reuses collection/command, Space write admission,
per-member authorization, bound-view command routing, capability checks and
(entityId, command) deduplication. It requires a ready live binding and never
changes Canvas revision. Grid presentation, internal combo layout and
Split reject collections. Root drag/resize/organize, copy with a fresh collection
ID and same rule, and same-Space cross-Canvas move preserve the dynamic rule.

A missing, disabled or deleted Blueprint or single room has problem code `not_found`.
A transient read or catalog error has code `unavailable`. Both use the existing
panel status `unavailable`. Ordinary active entities from any Integration may
participate. Only display views are eligible.

## Response-local definitions

Recommendations and Canvas content may include `collectionDefinitions`, keyed
by referenced Collection Blueprint ID, each value containing `inputs` and
`controls` from the same catalog snapshot. Omit an empty map. Never persist it
in a layout. Resolve static and dynamic roles from these definitions, grouping
bound views once per entity per role. An entity can participate in other roles.
Missing evidence grants no control. Reject creation with any missing referenced
Entity Blueprint. Mark existing items unavailable and preserve saved rules.

## Blueprint metadata identity

Collection Blueprint metadata uses `kind: collection` and IDs such as
`basic.device.collection.lights` or `basic.device.collection.energy`, following
`<ownerIntegration>.collection.<name>`. The two-segment owner namespace identifies
the publisher; input Blueprint IDs may come from other Integrations. This is
unrelated to Composite capability packages. Canvas item `kind: "combo"`
continues to mean a static Card Group, and item `kind: "collection"` continues to
mean a dynamic scoped Scene Card. Ready commands address either kind by `itemId`.
Old Blueprint metadata kinds and IDs are not compatibility aliases. Source
renaming does not publish the catalog or migrate saved runtime layouts/caches.

Collection inputs are disjoint sets of active entity Blueprint IDs. Each Blueprint ID
has one role. An entity may participate in several roles through different views.
Combined role capacity must allow two members. Static Combo uses primary views
only and rejects competing full assignments of two or more Cards. Collections cannot nest.
Optional `controls: [{action: setPower, role: lamps}]` binds each platform action
at most once to an existing input. An absent list grants no actions. Dynamic controls may bind roles with
`includeSuppressed: true` under the same control matrix. Static Combos always
evaluate persisted Card primary views only and never match suppressed views.
Roles below are examples from the official catalog. Both static and dynamic
dispatch consult the current definition, never the role name alone.

The [control matrix](collection-controls.v1.json) is authoritative for each
action and pattern. Payloads remain defined in the Dashboard schema. A controlled
role must allow positive capacity and at least one actionable pattern. Every
other input needs an explicit disposition. Reject any unlisted pair. Require
the selected native command in `visibleCapabilities`. For one entity, prefer an
actionable view over a skip-only view, then the action's preferred pattern, then
catalog order. Keep ordered `redundant_binding` receipts for other views.
The [conformance corpus](../fixtures/dashboard/collection-conformance.json)
specifies admission, precedence, optional-role and authoring examples.

For an active PROD ID, publish a new ID for role removal/rename, input removal,
disabling `includeSuppressed`, tighter cardinalities, a new required role,
action addition/retargeting, or adding inputs or enabling `includeSuppressed` on
a controlled or bounded role. UI changes, relaxed bounds, new read-only
alternatives, enabling `includeSuppressed` on an unbounded read-only role, and
new optional uncontrolled roles are compatible. An added or expanded read-only
role must have no upper bound so existing scenes remain eligible. Bindings omit
empty optional roles. Compare all nonempty roles exactly. Unpublished STG drafts
can evolve.

## Safe domain controls

The same revision-free command route accepts these closed action payloads in
addition to the existing controls. Each requires explicit `canvasId` and
`itemId`; no additional fields are accepted.

- `{"action":"setClimateTemperature","target":"cooling","temperature":24,"unit":"C"}`
  uses role `devices`. `target` is `cooling` or `heating`, and `unit` is exactly
  `C` or `F`. Temperature is finite and within -50..100 C or -58..212 F.
  Thermostats receive typed `Temperature` setpoints clamped to device limits;
  standalone fans are skipped. No shared HVAC mode is forced.
- `{"action":"lockAll"}` uses `entries`. Only the lock command is allowed;
  contact sensors, PIN-required locks and unsupported locks are skipped.
  An advertised but unavailable PIN policy fails closed. No batch unlock/unlatch exists.
- `{"action":"pauseMedia"}` uses `players`. Prefer pause, otherwise stop when
  advertised; skip players supporting neither. No batch play exists.
- `{"action":"setAudioMute","mute":true}` uses `players` and sends `mute`
  (or `unmute` for false) only to members supporting audio mute.

## Root selection and deletion

A single `card/delete` request may select Cards, static groups and dynamic
Scene Cards together. Duplicate, overlapping and unknown targets fail before
any change. Preview and commit expose `deletedCardIds` and `deletedCollectionIds`.
The Space lock protects the complete placement write set. Only persisted Card
bodies need pending deletion. `canvas/collection/delete` remains the
revision-fenced single-scene operation.

`canvas/list` reports `collectionCount` and `deletedCollectionIds` for the
scene roots that deleting the Canvas would remove. `canvas/delete` preview
also includes those fields and the Canvas revision. Prepared commits fence
`expectedCardIds` and `expectedCollectionIds`, plus `expectedRevision` for
scenes so edits that retain their IDs invalidate the confirmation.
`card/copy` reports scene allocations separately in `copiedCollections`.
Space inventory changes invalidate live membership via `/twin/entityUpdate`
independently of saved Canvas placements.
