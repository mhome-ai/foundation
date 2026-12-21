# Messaging client discovery v1

This contract defines internal discovery and relationship checks. It does not register
a transport target. An authenticated envelope supplies the tenant, source Space and
service boundary. Do not accept tenant, Space, credentials or a destination Host
from a discovery body. Only ask the service hosting the account. No Host relays
to another Host.

## Identity and eligibility

Use [client-object-id-v1](client-object-id-v1.md) with the original personal link ID
or shared binding ID and the canonical base conversation. A thread has the same
object ID as its base. A re-created relationship has a new ID, even at the same
address. Keep a trusted full recipient for delivery and replies. Never infer a
thread from the most recent message.

- Account ownership governs onboarding. For any bot, a personal client needs a
  live link, its verified private address and current membership in the source
  Space. Group grants grant no personal rights. A first successful private Space
  selection registers the address. A link alone, including one redeemed in a
  group, cannot establish it. Later selections do not write a recipient list.
- The personal active Space may be absent. It gates ordinary chat and Agent
  approvals only. Clearing it on Space removal preserves delivery elsewhere.
  Unlinking invalidates that generation everywhere.
- A shared client needs the current binding to the source Space and a current
  account grant. Revoking a group grant does not revoke personal links.
- A missing or out-of-service relationship is ineligible. Propagate failed reads.
  Check the actual actor for inbound actions, and recheck the object ID, address,
  membership or grant, channel support and per-Space settings before dispatch.
  A business control also needs its original live request, source Space, object
  generation and full recipient. It cannot select an active Space or approve an
  Agent operation.

## Batch discovery

All three fields of `MessagingClientQuery` are required. `clientIds` contains unique
canonical `mc:` IDs, `userIds` unique verified members, and `includeSpace` explicitly
selects a Space broadcast. Reject an empty selection. Union selectors, validate
every explicit selector even alongside a broadcast and return each client once.
A user match selects only personal clients. Do not expose other Spaces, active
selections, tokens or provider secrets. The owning backend verifies membership,
ownership and identity. Wire checks alone do not prove these facts.

Each result has a `clientId` and a `status`. No additional fields are allowed
except those specified below.

| Status | Additional fields | Meaning |
| --- | --- | --- |
| `personal` | `userId`, `recipient` | Verified member and base private address |
| `shared` | `recipient` | Verified shared base address |
| `not_hosted` | none | Explicit ID absent from the queried service's complete local index. Only this outcome permits a local-to-cloud lookup |
| `not_found` | none | Explicit selection has no current eligible relationship in this Space. Never fall through to another service |
| `unavailable` | none | An authorized individual item could not be verified. Never treat it as absent |

Return an outcome for every explicit ID. A duplicate base address under different
IDs is an error. Authentication, mandatory enumeration and shared read failures
fail the request. A missing, unreadable or mismatched explicit target cannot
establish a history audience. A confirmed member or Space audience can be stored
independently of optional broadcast discovery. No empty target list implies a
broadcast. Deduplicate concrete deliveries by full recipient, preserving separate
threads even alongside a Space broadcast.

The [shared cases](../fixtures/messaging-client.conformance.json) describe these
rules independently of provider storage or transport. The default tenant is T,
the original relationship is ref-1, and a rebound uses ref-2. A revoked or
unserved relationship is absent from the authorized selection.

## Host and cloud discovery (external protocol 29)

The local `messagingClientsRequested` event requires a response. The Core sends
`HostMessagingClientQuery` with `tenantId`, `spaceId`, its verified `memberIds`
and the nested `query`. A local Host reads its own accounts only. A missing
selection is eligible for delivery. A missing link, revoked ingress or absent
grant does not authorize a local client and cannot redirect that ID to the cloud.
The Core validates both the selection and returned owners against its own members.

The authenticated cloud request at `/bridge/messaging/clients/resolve` takes
only the inner `MessagingClientQuery`. Lion obtains the membership from the
authenticated Space. Neither request contains message content. Responses are
arrays of `MessagingClientResult`. A successful empty response is distinct
from a failed lookup. Neither response registers a new AppClient.

## Host membership removal

External protocol 27 adds a one-way membership removal notice on the existing
`messagingRelationshipsRequested` channel. See the
[canonical event](../fixtures/messaging-membership-removal.json).

- An acknowledged account snapshot still carries `MessagingRelationshipApply`
  and requires a response. Its registration and acknowledgement rules are unchanged.
- A removal notice has `expectsResponse: false` and exactly one payload field,
  `removedMemberships`. Its value is a nonempty array of `SpaceMembership` entries
  from one tenant and one Space. The authenticated Core emits at most one batch
  for a committed change of the Space member list. No notice is produced by a
  role change, a replay, a failed transaction or a failed read.
- The Host validates the batch before use and checks the current membership.
  Only a confirmed denial clears the matching user's selection and expires that
  user's outstanding private controls there. An unavailable check leaves state
  intact. Never remove the account link, group binding or receive preferences.
- The notice is advisory. Core does not wait for Host completion before
  acknowledging the member list. Missing a departure during a failure can
  preserve the original selection and controls after a rejoin. Delivery and
  operations continue to require current authorization.

## Local group settings (external protocol 28)

A binding update carries the original group `clientId` (`mc:…`) and the base
conversation ID. Lion must match both under the route lock before saving. A
replacement binding at the same address is a different client. Every committed change
of the dialog enabled flag advances `dialogGeneration` on that binding. Re-enabling
or restoring defaults must not reset it. Notification edits leave it unchanged.
A Host applying a different generation expires old group dialogs transactionally
even when its first new snapshot already shows enabled. Replaying the same
enabled snapshot preserves new dialogs.

After a successful cloud write Core attempts a foreground relationship refresh
and returns `{projections, refreshed}` to the Host. The Host confirms its active
ingress, client identity and installed settings before reporting success. A
failed cloud write keeps its original error. A committed write without local
confirmation returns a saved receipt with a pending application problem. Read
again to reconcile. Do not replay the mutation. Normal message delivery and
membership removal do not wait for this refresh.
