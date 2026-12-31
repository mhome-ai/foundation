# mhome-app-facade-api

Canonical public protocol shared by MeowLink clients, MeowCore, the CLI,
Agents, and cloud adapters.

The package also carries the explicitly private `/local/*` native-daemon
extension. `/app/*` is portable and may be routed according to the public
routing manifest. `/local/*` is an exact allowlist for the current MeowLink
native client process and must never be forwarded to cloud, Hub, or Host
connections. Hub `/app/*` calls use `FacadeCall`, whether delivered directly
or forwarded by authenticated Cloud ingress. The separate Hub `/local/*`
protocol carries domain input and never uses the public envelope.

Every `/app/*` request uses the strict `FacadeCall` envelope. Invocation
metadata lives in `control`; the domain request lives in `input`. Optional
`source` hints identify the originating surface without selecting actor or authority.
See [household behavior recording](contract/household-recording-v1.md) for the
shared projection contract and runtime ownership. The crate
owns public targets, request/response/event schemas, and stable operation
identity. Core-to-Node routes and provider runtime models belong to
`mhome-core-api` instead.

See [resource definition, observation, history and relationship reads](contract/resource-read-v1.md)
for shared business reads and the separate UI rendering boundary.
Device-only rendering, online rows and chart series use the
[Device UI presentation contract](contract/device-presentation-v1.md).

See [Space model settings](contract/model-v1.md) for active-mode reads,
independent saved configuration and Provider Operation boundaries.

See the [Suggestion contract](contract/suggestion-v1.md) for generic multi-type
results, complete Automation drafts, run/handling semantics and payment rules.
These declarations precede runtime route and product integration.

See [Group operation state](contract/groups-v1.md) for incomplete application,
manual reapplication, deletion and name-update outcomes.

See [Messaging route update outcomes](contract/messaging-route-updates.md) for
committed-route receipts and best-effort cleanup without a persisted pending state.

## Business DTO ownership

A Facade owns the public business DTO for an operation. Native Agent tools, MCP,
CLI and UI SDK adapters forward that DTO; they do not rename its fields, regroup
its rows or add a client-selected Space ID. Full/essential selection is a Facade
presentation concern. The same operation and caller context have the same DTO
across these surfaces. Internal bridge/storage DTOs may use different names;
conversion belongs at the Facade implementation boundary.

Agent Profile get/save use `content` for the complete document. Every use case has its own explicit model selection.
`control.responseDetail` selects response detail. Each LLM use case has one current model. The existing
`/app/model/summary` operation owns the combined LLM read used by UI and CLI.
See the Agent cases in the shared [presentation fixtures](fixtures/presentation/cases.json).

Business aggregation, multi-write orchestration and overall outcome settlement belong
behind a Facade. Clients may make independent reads needed by the caller and adapt
arguments, local files and terminal/UI input. They may drive defined prepare/commit,
interactive-session and asynchronous-operation protocols; the backend owns business
steps, transitions and final DTOs. Do not implement product business composites or
alternative DTOs in CLI, SDK or surface adapters. A UI view model may derive display
state after the SDK boundary. Backend composition does not imply a distributed
transaction or automatic rollback.

## Full values and Essential presentation

Full preserves canonical typed values, numeric instants and source units. Business execution,
caching, aggregation, media validation and UI consumers use Full. Only Essential replaces
explicitly tagged runtime primitives with display text. Numeric timestamp fields use the
shared `manifest/presentation-times.v1.json` paths and declared units; arbitrary numbers,
field names and provider payloads are never guessed. Declared decimal-string Storage times
are rendered at their explicit paths; Full keeps the Storage wire types.

Timestamp text includes Home's IANA timezone, offset and millisecond precision when present.
Missing or invalid Home timezone uses UTC. User/connection operations have no Space presentation context and use UTC/source units; an incidental Space ID never grants Home/preference reads. Scope temperature/length/weight preferences apply
only to Essential unit display. Native Agent workflows extract typed facts and media from Full
before rendering final model history with the same rules, using structured context facts tied
to the user-scope generation. Prepared control objects are not business display data.

Core and cloud direct calls resolve presentation context before executing an Essential write.
MCP workflow projection preserves already settled outcomes if its optional context lookup fails:
it adds a presentation warning, uses UTC and retains source units, without replaying the operation.

## App result contract

`control.responseDetail` selects information depth: `full` (default) returns
`data`, while `essential` returns YAML in `data`. It is independent of action
`mode` and is never copied into business input, prepared snapshots or execution
fingerprints. `responseFormat` and business `outputFormat` are rejected.

Final responses use exactly one of these shapes:

```json
{"status":"success","data":{"items":[]}}
{"status":"success","data":"items: []\n"}
{"status":"partial","data":{"moved":["a"],"notMoved":[{"deviceId":"b","reason":"offline"}]}}
{"status":"error","error":{"code":"PRECONDITION_FAIL","message":"The object changed"}}
{"status":"cancelled"}
```

Success may omit `data` for an acknowledgement; partial always carries `data`.
The request selects the representation: Full is the business value (which may itself
be a string); Essential is a YAML string. Do not infer response detail from its type.
Pure acknowledgements are identical in both modes: `{"status":"success"}`. Error carries a
`code`, `message`, and optional Full `details`. Essential errors keep code/message
and place their projected diagnostics in YAML `data`; success, partial and cancellation may
carry structured `warnings`. Resource state belongs inside data: successfully
reading a failed job is still a successful invocation. Partial is not complete
success and must remain visible to the caller. Transport admission failures keep
their transport status and retry metadata.

Prepare returns its fixed structured control DTO (`preparedActionId`,
`approvalToken`, `target`, `status`, `preview`, `expiresAt`). Commit executes the
stored snapshot and caches the full business result; presentation happens after
execution or replay. Reject returns cancellation. Response detail never changes
approval meaning or permission checks. Operation and HITL continuation protocols
are separate from this result envelope.

App UI requests full and preserves the complete envelope through transport and SDK
parsing. UI consumers explicitly read data and handle warnings and non-success outcomes.
Essential YAML preserves all values selected by the domain projection, including
explicit business nulls in resource values, histories and diagnostic details.
Domains explicitly omit optional configuration fields when appropriate; the serializer
never guesses whether null means absence. False, zero, strings, empty collections and
array positions are preserved. This is output-only; it
never changes request semantics, stored data or prepared actions.

Agent and MCP public results use essential; internal workflow reads use full. The CLI
uses `--response-detail full|essential`, and the bundled external Skill requests
essential. Dashboard essential projection keeps card identity, title, type,
view choices, excluding renderer configuration and resource payloads. Card list
returns only ID/type/title; card detail essential omits layouts. Canvas layout get
requires one sm/md/lg size and retains every card ID/title/layout in full and essential;
uninitialized layouts or coordinates are null.
Device brief-list essential retains identity, room, capability IDs, Integration and
availability, omitting `connectId`, `manufacturerId` and `manufacturerName`.
Selected Device detail, history, recent activity and mutation outcomes keep their
public business fields. Device bulk list remains a CLI-only surface.
Space preference updates retain only the submitted preference keys in essential,
with `updatedFields` unchanged. Location updates omit the previous name/address;
the current Location remains complete. Hub, Pod, Messaging identity/account reads
and compact mutation DTOs retain their business fields, including unknown states,
source errors, failed invitations, one-use commands and expiry.

Host list essential retains every row, observation error, component state, permission
and operation outcome. It omits the runtime root and duplicate per-file component
checks. Completed service installation results omit Catalog receipts and downloadable
assets/manifests from the plan, retaining selected components, versions, compatibility,
actions and warnings. Queued/running/failed remain resource states, never inferred success.

Card skin selection and release-list essential omit delivery URLs, entry files,
asset manifests and renderer configuration schemas. Selected release detail keeps
`configSchema` (including defaults) so callers can construct valid overrides.
Revisions, installation IDs, existing override config and supported patterns remain.
Empty mutation acknowledgements remain empty; they do not invent a new revision.

Room uses one `/app/room/list` read. Every Room has `roomId`, `roomName`,
`index`, `deviceCount`, and `deviceIds`; full and essential keep all five fields.
Membership IDs include Device groups without expanding their members or state.

Room writes use `/app/room/create`, `/rename`, `/delete`, `/reorder`,
`/devices/move` under the same `/app/room` prefix.
Reorder accepts every current Room ID exactly once in the desired order.
Moves require an explicit destination for each unique member ID; null unassigns
members. Repeating an assignment or unassignment is a successful no-op. Deleting a Room
unassigns its members without deleting Devices or Device groups. Only deletion
supports the prepared confirmation flow; other writes execute directly.
Room write inputs use their declared fields and JSON string IDs/names; legacy fields
and numeric or boolean IDs/names are rejected rather than silently converted.

Targets without a dedicated projection retain their business fields in YAML;
essential does not promise a smaller field set for every domain. Targets own that selection.

The [response schema](schema/facade-response.v1.schema.json) and shared
[presentation fixtures](fixtures/presentation/cases.json) define the wire
invariants and cross-runtime projection checks. Domain schemas describe the
inner `data` DTO. `/pod/deck/*`, `/pod/talk/*` and legacy Controllers retain their
separate wire contracts.

The npm protocol descriptor exports this response schema as `schemas.response`.
Protocol verification compiles it and the Conversation execution envelope with
strict AJV settings, checks their shared response definition, and validates the
same positive/negative response fixtures used by Rust. Package staging tests
verify that the schema is available through the published descriptor.

`interaction_flow` exposes only the materialized current-step view and session
commands. Handler operations, the complete step graph, and Node routing
identity remain internal to MeowCore.

Plugin flows and Integration Custom Connect share `InteractionFlowView`.
Render the structured presentation, form fields and optional submit label
directly. The body is plain Markdown. Treat ephemeral media as session data.
`notice` carries a safe step message. Show the materialized `confirmSummary`
when ready and offer Back only when Core supplies `backStepId`.

Core owns defaults, resolver results and read-only values. Clients may write
only editable inputs. Sensitive fields, including passwords, use `hasValue`
without returning plaintext. Match `optionSourceId` to a resolution's `var`.
A ready source with `options: []` is a successful empty scan. Unresolved
sources await hydration. Failed sources may supply a safe structured problem.
Only refreshable sources permit explicit renewal. Text suggestions allow manual
entry even if discovery fails. Selects require a valid option when populated.
Clients track requests in flight locally.

Final completion can return `completed: false` with `submission.status: accepted`:
the business owner has saved the input but installation has not finished. Clients
use the original declared Plugin operation invocation for status and explicit
retry, including after the interactive session has closed. The operation
directory, binding revision, and Space access are checked again. Clients
cannot provide a raw Flow source or handler.
Retry is explicit, and closing the interaction does not cancel accepted business data.

`topology` exposes the Hub-owned Space network projection. Stable Host, Hub,
Node, AppClient, and Cloud identities are separate from current transport
sessions. Durable relations remain present while disconnected and carry an
explicit observation state so clients can distinguish expected topology from
the currently observed path.

`artifact` exposes the MeowLink-facing `/app/artifact/resolve` operation. Its
domain input and output reuse `mhome-artifact-api`; Node runtimes use the
separate transport-neutral `/artifact/*` targets and never enter the App
Facade.

`pod` (1.34.0) defines native-Client pod discovery and commissioning
(`/local/pod/*`), the shared BLE advertising format and the pod credential
protocol with Lion. Sessions are owned through a renewed lease, and rejected
requests carry a stable `details.reason`. See
[the contract](contract/pod-commissioning-v1.md). Targets, BLE constants, session
timings and request reasons are in `manifest/pod-targets.v1.json`; snapshots use
`schema/pod-discovery.v1.schema.json` and `schema/pod-commission.v1.schema.json`;
User Pod enrollment uses a one-time login approval; activation is confirmed on the paired device.

`/app/pod/list` combines the current User's personal registrations with the current
Space's Space-owned Pods, including offline entries. `/app/pod/rename` updates a
personal registration name. See [Pod directory](contract/pod-directory-v1.md). `/app/host/list` combines Host registrations with current observations and details.
`/app/host/directory/list` is the historical registration input used by native
list composition; it does not grant management access. See the
[Host directory contract](contract/host-directory-v1.md). Native commissioning
uses the existing device protocols; the Agent resumes only after verifying the
resulting registration. Host completion identifies both `hostId` and `env`.

`host_provision` (1.34.0) defines BLE Wi-Fi provisioning of embedded Hosts
(`/local/host/provision/*`) on the same BLE layer; discovery candidates carry
`kind`. A completed session carries the one-time `claimToken` that the first
claim of that Host requires. See [the contract](contract/host-provisioning-v1.md), the targets in
`manifest/host-provision-targets.v1.json` and
`schema/host-provision.v1.schema.json`.

## Routing contract

`manifest/routing.v1.json` is the shared business execution policy for the
new `/app/*` facade. Ordinary operations follow the active Space mode. Only
exceptional domains declare a fixed Cloud, Hub, or request-placement executor.
Cloud-capable User Clients may enter through Cloud for registered public control
operations. Lion resolves the same execution rules before converting domain input,
and forwards complete Core-owned calls through the authenticated Bridge. Runtime
connection state, ingress restrictions, authorization, and surface exposure remain
separate concerns. A transport change never changes business ownership or replays
a request whose outcome is unknown.

The checked-in Rust table is generated from that manifest, and Lion and non-Rust clients
consume the same manifest from the npm protocol package. Local Spaces execute
Host inventory and management on the selected Hub through `/app/system/hosts/*`.
A native Client remains the path when no local Hub is selected. Lion's legacy
controller annotations and non-`/app/*` protocols are outside this contract.

### Plugin catalog

`/app/plugin/catalog/list` reads publisher-signed platform indexes under
`https://install.mhome.ai/plugins/stable/<platform>/catalog.bundle.json`.
Cloud serves this browsing view without a connected Hub. Authentication and
Space membership still apply. Core exposes the same response for local callers.
The response schema is `schema/plugin-catalog.v1.schema.json`; `platformErrors`
reports unavailable indexes while preserving results from other platforms.

Foundation defines contracts, not the list of Plugins. Plugin source owns its
definition; releases publish it with each immutable per-version manifest.
`componentId` joins Host inventory, and `nodeType` joins candidates and bindings.
Catalog availability is a browsing hint. Binding uses `/node/metadata` from the
actual running Node, verifies publisher evidence, and persists that definition
with the binding. A cached latest catalog never overrides installed facts.

## Shared messaging codes (1.10)

Code creation may omit bot/account and group/surface identifiers. The receiving authenticated provider determines the bot; shared candidates are confirmed in the App. The existing actor link claim status/confirm/event endpoints carry both kinds, distinguished by `kind` (`link` by default, or `bind`). Bind code responses include `challengeId`; completed bind claims omit `linkId`. Private link completes on receipt. A code is single-use within its provider and service deployment, never a cross-provider or cross-Hub credential.

## Space runtime observations

`/app/host/instances/list` reads Space instances; `/app/client/sessions/list` reads
Client sessions. Host inventory and operations use `/app/system/hosts/get` and
`/app/system/hosts/runtime`, forwarding cloud-issued User tokens through the
current Core. First claim is direct LAN only. See [SYSTEM.md](SYSTEM.md).

Business operation permissions are declared once in [the authorization manifest](manifest/authorization.v1.json), consumed by Core and Lion. See [business authorization](contract/authorization-v1.md).

## Matter management reads

Matter management uses the generic `/app/plugin/matter/*` transport with an exact
Space-bound `nodeId`, `version`, and Plugin-owned `payload`. The former
`/app/matter/*` Facade is retired. The business contract is owned by the Integration repository at
`plugins/matter/contract.json`. Consumers pin plain JSON snapshots; Foundation
contains only the generic transport contract. Binding/offline observations come from
`/app/plugin/enabled/list`, independently of the runtime's status.

UI Integration metadata uses `/app/presentation/integration/get`; see
[the presentation contract](contract/integration-presentation-v1.md).

## Artifact delivery

`/app/artifact/resolve` accepts `ResolveArtifactRequest` with a URI and optional
delivery requirements. It follows the Space execution route. Omit `delivery` for the
default or request local HTTPS explicitly. An explicit HTTPS `cloud` route fails with
`BAD_REQUEST` here. For public HTTPS use `/app/artifact/external/resolve` with only
the stored URI. The response to ordinary resolve gives
metadata and one delivery variant. Stored files can receive a signed URL with
Host identity on the Hub or an object-store signed URL in the cloud. Inline
proxies can return inline data. Direct playback uses a renewable session.
Explicit native delivery is reserved and currently returns `UNSUPPORTED`.
For private reads a registered native App uses
the live LAN route when a local HTTPS endpoint is present. A Hub without
a LAN endpoint can issue a signed content path, a prepared read path, or a
session without `localUrl`. These are private-channel grants only. For P2P, `/app/hub/content/get` returns the Hub
binding and `/app/hub/content/connect` exchanges one connection offer and
answer. Both operations require Space read access and an authenticated App
installation. The Hub owns execution, including when the control call arrives
through the cloud. The same routing applies to read preparation, cancellation,
playback renewal and close. No file grant belongs in the signaling payload.
A failed direct read is never replayed through another route.

`/app/artifact/external/resolve` takes `ExternalResolveArtifactRequest`.
Its Facade input is exactly `{"uri":"<canonical stored Artifact URI>"}`.
Proxy references and additional fields, including `delivery` even for HTTPS
cloud delivery, fail with `BAD_REQUEST`. The target already selects public
delivery. It returns `ResolveArtifactResponse` with a short-lived HTTPS
`SIGNED_URL` through an externally reachable cloud origin. Its deadline is capped by
the artifact's expiry at issuance. Issuing a URL
does not renew retention; reading local temporary content retains the owner's
normal idle-renewal behavior without extending an already issued URL's deadline.
Cloud-owned content uses an object-store signed URL; local content is read from its
owning Hub on demand. External resolution creates no cloud replica and cannot
make an offline local owner readable. The current inline Hub bridge size limit
still applies. Local file download remains a client workflow over ordinary resolve.

Agent Profile Markdown image ownership and canonical read-back are specified in
[Agent Profile media](contract/agent-profile-media-v1.md).

NFC management: [contract](contract/nfc-v1.md), [schema](schema/nfc.v1.schema.json).

### Space creation identity and cancellation

[Local setup](contract/local-onboarding.md) and [local creation](contract/space-presentation-v1.md#local-space-creation) pin the
Host, Home address and name to the creation request. The initial Owner and default
data are prepared in `CREATING`. After pairing, confirm the same Hub through
`/app/space/create/confirm`. Only its verified readiness permits `ACTIVE`.
After lost replies read `/app/space/create/status` with only `{requestId}`.
An active receipt verifies current Owner authority without requiring the
original Hub to remain online or restoring a removed membership.
The authenticated, unspaced `/app/space/create/cancel` accepts either a normal
`{requestId}` cancellation or the separately confirmed `{action:"abandon", requestId, operationId}`.
The server derives the Space identity from the account and original request.
An active Space returns `accepted: false` and `state: "ACTIVE"` to ordinary cancellation
and can only be removed by normal Space deletion. Abandonment is restricted to the
original owner of an unactivated local Space with revoked Hub access and missing
local clearance. Check `/app/space/create/status` for `cleanup.operationId`,
`cleanup.reason`, `cleanup.canAbandon` and `cleanup.abandoned`.
Replaying a confirmed choice resumes the same job. The response includes `accepted`,
nullable `operationId`, `spaceId`, `state`, `message` and `deleted`.
A deleted Space does not certify device erasure. Cancellation never renews the
creation request or its retry deadline and remains available after expiry.

Testing accounts are identified by the server's enabled testing-account registry. Any account
may use ordinary opaque request IDs, including App and Agent creation by testing accounts;
their terminal identity/operation records have no automatic expiry. E2E producers use bounded
creation request IDs of the form `e2e-v1:<Unix deadline seconds>:<canonical UUID>` with a
maximum 24-hour creation window (one minute of clock skew). The whole string is immutable;
changing its deadline changes the creation identity. All authentication methods enforce expiry.
Ordinary opaque creation request IDs keep their existing identity derivation. A bounded ID
alone does not grant retention eligibility to an ordinary account.

Ordinary deletion retains only a terminal identity marker after business cleanup. For registered
testing creations with a bounded request ID, only confirmed terminal identity/operation records
receive AWS per-item `expireAt` TTL, after the creation cutoff and delayed final-sweep/in-flight
budgets. Live, failed and uncertain work has no automatic TTL. Database TTL is asynchronous;
Aliyun's table-wide TTL is not used for mixed ordinary/testing identities.

All Lion instances sharing this Space store must enforce the expiring-request contract
before terminal TTL records are produced. Upgrade both the public AWS service and local
cloud instances together. An old writer that accepts expired IDs would invalidate the
retention guarantee after collection; rolling back to that creation behavior is unsupported.
Enabling database TTL alone does not expire rows that have no `expireAt` attribute.

## Plugin operation continuation

On `/app/plugin/operation/submit`, only an error with the reserved business
code `PLUGIN_SUBMIT_REJECTED` and `error.details.pluginSubmission` containing
the matching `invocationId` and `outcome: "rejected"` permits input correction.
The handler must establish that no input was accepted and no external write
could have occurred. A transport error or `notFound` lookup is insufficient.
An unconfirmed operation may be left open for later inspection without sending
cancellation or success. Keep the business identity stable across corrections.
Never retain private form input to resume a query.

`/app/plugin/operation/status` returns `status` (`notFound`, `accepted`, or
`completed`), the completed `result` when present, and a `receipt` containing only
`invocationId`, `nodeId`, `nodeType`, `sourceManifestSha256`, `bindingRevision`,
`contractId`, and `operationId`. This App Facade receipt is separate from the
strict Node `FlowSubmissionResponse`; Node messages retain their existing shape.
The caller keeps the original business arguments separately for a status request.
Neither arguments nor form values/credentials are copied into the receipt.
A successful status query does not imply business completion. Accepted input must
be inspected with the original invocation; never replay a write to obtain a result.

Room creation accepts `{roomNames: ["Kitchen", "Bedroom"]}` (1–99 names) and
returns `{rooms: [...]}` in input order, including IDs, names, order and membership.
A single Room uses a one-element array. `/app/room/devices/move` accepts one entry
per Device or Device group: `{deviceId, toRoomId}`. `toRoomId` is required: a
nonempty Room ID assigns it, explicit `null` unassigns it. Assignment and
unassignment may share one request. Both operations validate the entire batch
and commit atomically at the Room owner; a rejected batch has no partial writes.
There is no separate single-create or remove-membership Facade.
See [Room batch writes](contract/room-writes-v1.md).

Automation start/stop receipts follow [the control contract](contract/automation-control-v1.md).

Playground management uses the selected Hub and a prepared simulator environment.
The [Playground contract](contract/playground-v1.md) separates reads, simulated
commands and observation injection, without exposing Provider transport credentials.

### Live Flow recovery

Start with a caller-generated command ID and retain it across lost replies. Query
`/app/interaction-flow/status` with only the owned session ID. An active reply
contains the current form or confirmation. A busy response allows waiting or
leaving. An uncertain response authorizes no new submission. Reload a
`reload_required` destination with its session and expected revision at
`/app/interaction-flow/reload`. Both reload and cancellation check the revision.
A read never drives navigation. A saved installation can be continued explicitly
through the original Flow operation at `/app/plugin/operation/retry`. Private
handler submissions cannot be retried through this route.
