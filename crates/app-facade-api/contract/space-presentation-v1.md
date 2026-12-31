# Space presentation and focused business readers

All calls use the standard App Facade envelope. These presentation targets are
UI reads, not Agent tools. List/get execute in the cloud and require user identity;
the Location reader follows Space mode.

- `/app/presentation/space/list` accepts `{}` and returns `{spaces}`. Each item
  has `spaceId`, `name`, `mode`, `betaMode`,
  `lifecycleState`, `connectionMode`, and `currentUserRole`. Nullable metadata
  remains nullable. It reads enrolled memberships and Space metadata, then live
  connection state. It never expands members, Locations, preferences or profiles.
  Focus belongs to the caller. Initial selection uses the first usable Space in
  ascending ID order when no valid session or client selection is available.
  Operations targeting an explicit Space never fall back to another Space.
- `/app/presentation/space/get` accepts `{includeMembers?: boolean}` (default
  false) and returns `{space, members?}`. `space` has the same summary shape.
  Only `includeMembers:true` reads the Space membership list and member profiles.
  Each member retains `userId`, `pending` and `role`; optional profile fields
  `email` and `name` are omitted when unavailable. Active members
  may read this presentation; management mutations still require their own grants.
- `/app/presentation/space/location/list` accepts `{}` and returns `{locations}`. Each Location
  has `spaceId`, `locationId`, `name`, `address`, `timezone`, `countryCode`,
  `latitude`, `longitude`, and `altitude`. It executes according to Space mode,
  reading only the authoritative backend's Locations; it does not read Space
  details, members or preferences and has no cloud fallback in local mode.

## Shared Space management

- `/app/space/invitation/list` accepts `{}` and reads the authenticated user's
  pending memberships from authoritative storage. Each usable invitation carries
  an opaque `invitationVersion`. Read `/app/space/invitation/person-options` with
  `{targetSpaceId, invitationVersion, cursor?}` for this recipient only. It returns
  `{items: [{id, name, revision}], nextCursor?}` in ID order, up to 100 unbound
  physical (`known`) profiles per page. Virtual profiles are ineligible.
  Unavailable is a request failure. A candidate does not reserve the profile.
  Do not infer identity from a name or a single result.
  `/app/space/invitation/accept` requires `{targetSpaceId, invitationVersion, person}`
  with an explicit `{"mode":"create"}` or
  `{"mode":"existing","id":"h:<uuid>","expectedRevision":"<revision>"}`.
  Existing requires a fresh check on the current executor. A stale choice fails
  without creating another profile. Create needs no Hub read. Acceptance confirms
  membership, not completion of Hub replication. During local recovery, a confirmed missing
  or non-physical selection leaves the member unbound. No identity may be inferred.
  `/app/space/invitation/reject` requires just `{targetSpaceId, invitationVersion}`
  from the same listed invitation. A replacement requires a fresh decision. Neither
  operation selects a Space. The list returns `invitations`,
  `count` (the number of usable invitations), and `items`. Each lookup retains
  `requestedId` (Space ID), `found`, optional `reason` (`not_found` or
  `unavailable`), `invitation`, and an ID-scoped structured `problem`.
  `invitations` is the backend's usable projection for existing consumers. A
  failed Space read never means no invitation. A known Space remains usable when
  its inviter profile cannot be read; `inviterEmail` is omitted and the lookup
  carries `INVITER_UNAVAILABLE`. Mixed results return `partial`; all unavailable
  lookups return `error` with `error.details.items`. Confirmed absence and an
  empty authoritative enumeration complete successfully. Authentication and
  mandatory membership-enumeration failures remain request errors. Full and
  Essential retain the same identities, outcome and diagnostics. App callers
  show usable invitations alongside scoped failures and suppress the empty-inbox
  message while the inbox is unavailable.

- `/app/space/delete/status` accepts `{operationId}` and returns `accepted`,
  `operationId`, `spaceId`, `state`, `message`, and `deleted`. It queries the
  existing durable operation and never starts or restarts deletion. Authorization
  uses the operation initiator and authenticated user, so polling survives removal
  of membership and Space data. The request retains the operation's Space ID.
- `/app/space/beta/update` accepts `{betaMode: boolean}` and returns
  `{betaMode, poll}`. It saves through the existing Space Beta service. A true
  `poll` means the Hub has not yet been verified to apply the selected mode.
  This owner-only business mutation is shared by UI, native Agent/Skill, MCP
  and CLI. A local Space may restart and interrupt running operations. The
  receipt confirms the saved selection; it never proves Hub restart completion.

Invitation accept/reject remain membership operations and never select a Client's
Space. The UI explicitly uses the connection focus protocol after joining when
its flow intends to enter the joined Space. Current-Space switches must not be
discarded by the previous Space's request guard.

The retired `/app/space/location/list` has no compatibility alias. The UI uses
`/app/presentation/space/location/list`; no independent Agent/MCP/CLI reader is exposed.

Client handling of presentation replies unwraps successful Full Facade responses
before updating cloud-authoritative membership/connection caches. Presentation
wire DTOs (`spaceId`) are explicitly projected into native state;
login and Hub authorization retain their independently owned wire DTOs.

Legacy `/scope/list`, `/scope/get`, `/scope/preference/get`, `/scope/agent/get`,
and `/scope/location/list` readers are retired, without fallback aliases. Native
UI membership refresh uses `/app/presentation/space/list`. CLI `space list` forwards
`/app/space/list` and its canonical `{spaces}` DTO with `spaceId`, `name`, `mode`,
and `lifecycleState`. It never expands per-Space context or adds local
active-Space state and Hub routes. Read selected details, members and preferences
through their own Facades. CLI selection uses `/app/client/space/focus`; it returns
`{focusedSpaceId}` and leaves membership validation/persistence to the receiving
Client and authoritative executor. `/focus` has no compatibility alias.

Space commands pass the caller's Full/Essential choice to the Facade. Prepare
previews remain fixed control objects. Whole-Space deletion drives the existing
asynchronous protocol using structured Full control reads, then returns the
unchanged `/app/space/delete/status` DTO in the requested detail. It does not
rewrite `action` or hide operation fields. A successful status read may describe
`DELETE_FAILED`; waiting for that failed operation still exits unsuccessfully.

## Space mutation outcomes

The backend settles member invite/remove outcomes before presentation. A request
with no failed items succeeds, including already-pending/already-member invitations
and removal of absent memberships. Fulfilled and failed items together return
`partial`; failure of every requested item returns `error` with the complete
per-item result in diagnostics. Full and Essential retain the same outcome.
Location writes with `NotCreated`, `NotUpdated` or `NotDeleted` return `error`,
with the original write result in diagnostics. Prepared previews describe planned
work and never prove effects. Reading a failed deletion operation remains a
successful read; accepting deletion never means erasure has completed.

`/app/space/member/update` accepts `{removeEmails?: string[], inviteEmails?: string[]}`
with at least one requested change. UI member editing and the human-operated CLI
share this business composite. The backend normalizes/resolves all inputs and
rejects an OWNER removal before any write. It then removes memberships and sends
invitations under one Space mutation lock; it does not promise rollback. The same
email cannot be removed and invited together. Its complete result is
`{action, spaceId, removal, invitation, problems}`; removal/invitation preserve
those individual operations' DTOs. If invitation execution becomes unconfirmed,
`invitation` is null and `problems` explains that membership must be inspected
before retrying. The backend settles the overall outcome. It supports direct and
prepared modes; previews perform no writes. This operation does not extend the
native Agent, MCP or external Skill boundary for member removal.

## Local Space creation

Before a Space exists, a signed-in native Client can call
`/local/hub/candidates` without a selected Space. This reads directly
reachable multi-Space candidates. A single-Space candidate requires its
matching tenant and Space. Setup and pairing still require an explicit
Space. Discovery cannot be relayed through an unrelated active Hub.

Creation is account-level. All five targets execute in the cloud. No selected
Space, relay, or synthetic "new" Space is necessary. Each target accepts
only the fields listed. A local Client orchestrates the interaction.

| Target under `/app/space/create/` | Input | Meaning |
| --- | --- | --- |
| prepare | requestId, name, addressId, hostId | Pin the selected Host and initialize CREATING. Retry unchanged only. |
| status | requestId | Read just this creator's request without any side effects. |
| pending | empty object | Read unfinished work for this creator, including incomplete initialization. |
| confirm | requestId, spaceId, hostId, hubId | Activate this exact local Hub after authoritative readiness verification. |
| cancel | requestId | Abandon unfinished setup. Never delete an active Space. |

The first write returns `{action:"SetupRequired", spaceId, name, hostId}`.
Pending returns `{action:"Pending", pending:[{requestId,spaceId,name,addressId,hostId}]}`.
Use status before resuming. Pending work for the same creator and Host excludes
a different request until completion or cancellation. Other creators may use
the same shared Host. Creating Spaces do not appear in ordinary lists or focus.

| Returned action | Meaning |
| --- | --- |
| `NotStarted` | No allocation observed. A write may be in flight. Retry only with the original request and inputs. |
| `Preparing` | Allocation exists but the owner record is missing. Retry the original request to finish initialization. |
| `SetupRequired` | Continue setup on the returned Space and Host. |
| `Created` | Creation committed. The receipt names the original Hub, independent of its current availability. |
| `Cancelling` | Cleanup is pending. Check again without resubmitting cancellation. |
| `CleanupFailed` | The creator may explicitly retry cancellation for the same request. |
| `Cancelled` | The creation was removed. Discard the local receipt. |

An error is an unknown outcome. An empty pending list alone cannot prove that
creation failed or that an active Space can be opened. Opening and checking
an already active Space do not require repeating the local pairing.

Only this creator can prepare the first Hub on this Host. After local setup,
check that the same Hub is published, connected and ready on the native Client.
Send confirm with the immutable target IDs. Only the server can activate the Space
after checking live Hub readiness. Only `{action:"Created", spaceId, name,
hostId, hubId}` indicates success. Opening a Space is a separate Client action.
Cancel an unfinished request with `/app/space/create/cancel` and `{requestId}`.
An active Space requires ordinary deletion. Never infer deletion from a timeout.

For creation cancellation, status can include
`cleanup: {operationId, reason?, canAbandon, abandoned}`. Only offer abandonment
when action is `CleanupFailed`, `canAbandon` is true and a cancellation ID exists.
A missing job or an attempt timeout permits ordinary retry only.

After separate confirmation, send exactly `{action:"abandon", requestId, operationId}`
to the same account cancellation target. The native creation command uses the same
shape. Only the original creator can authorize the change for an unactivated local
Space after the original Hub's cloud access was revoked and local clear could
not be confirmed. Repeat the same command to read its result after a lost reply.
Ordinary retries preserve an accepted decision. `abandoned` records that decision.
Neither acceptance nor deletion confirms local erasure or performs a factory reset.
