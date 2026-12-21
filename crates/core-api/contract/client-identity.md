# Authenticated Client identity

`client_identity::AuthenticatedClient` is the common identity value for an
authenticated interactive Client. Pod is a device form, not a principal kind.
Personal Pods use `ClientPrincipal::User`; Space Pods use
`ClientPrincipal::Space` and never inherit the initializing user's identity.

A native application session carries a canonical `appClientId` from the
[client ID contract](client-object-id-v1.md). A Web session carries a User
principal without `appClientId` or `credentialId`. Its connection identifier
is ephemeral and cannot be used as an endpoint or notification target.
A trusted Messaging reply likewise carries the verified actor and its own
Messaging surface without claiming an AppClient. Absence of an endpoint does
not identify the transport. Local Hub login and enrolled devices require a
concrete AppClient ID.

For a direct User connection, `credentialId` is the verified local JWT's
`jti`, including when login exchanges a cloud token. Registration, business
request admission and local token retrieval require this same live credential
for the tenant, Space, Hub, purpose, user and AppClient. A replacement credential
invalidates sessions using the previous one without renaming the AppClient.
Rejoining with the same role cannot restore those sessions. External Core
protocol 30 also carries the original authenticated session for token
retrieval, app replies, focus and heartbeat renewal. Failed presence renewal
closes the transport. Cleanup must work even after revocation.
This rule does not apply to cloud relay or headless requests.

For a Space Client, `credentialId` identifies an enrollment. Renewing a credential for the same
Space and device key preserves the endpoint. A factory reset replaces the
key. Neither identifier proves possession of a credential.

A Space Client is bound to one `(tenantId, spaceId)` and has a required enrollment
identifier. Its principal is not a Space owner, Core service, or user. User
Clients may select different Spaces subject to current membership and operation
authorization. Enrollment identity does not freeze a personal Pod to its initial
Space. The initializing user's ID belongs in enrollment audit data, never as a
fallback acting user for a Space Client.

Only trusted ingress may attach this value after verifying credentials.
Deserializing the wire value or calling `validate_for` is not authentication.
`validate_for` checks canonical identifiers and target binding; operation-specific
authorization must follow it. Never accept the identity from an ordinary request
body, source/device-type string, clientInfo supplied by the peer, or UI mode.
Keep the original identity across cloud relay, Core dispatch and queued work.

## Implementation boundary

The conversation execution contract carries a typed principal through admission,
queues, checkpoints, interaction audit, usage and Cloud/Core relay. It rejects
the previous user-only Actor shape; this is a coordinated protocol cutover, not
a backward-compatible extension. Conversation catalog ownership does not imply
business operation authority.

Lion now issues `local_space_client_access` credentials for local Spaces and
registers them through the authenticated Core Bridge before LAN delivery.
External Core protocol 21 rejects older process contracts at startup.
`AuthenticatedSession` and `ServiceCoreInput::ClientRequest` carry
`AuthenticatedClient`. Core validates the credential against its local registry
and active Hub, then carries the principal through WS presence, business context,
prepared actions, dialogs, plugin dispatch and Agent requests. Space Clients
receive no User identity or cloud refresh token. The detailed enrollment contract
is [Pod commissioning](../../app-facade-api/contract/pod-commissioning-v1.md#8-space-client-local-credential).

Ordinary cloud MWS relays remain User-only: Space Clients only connect to their
bound local Core. There is no intended legacy-user fallback for a Space principal.
Space operation admission denies personal/management/unknown targets, while
plugin extensions enforce the exact permission declared by their Node session.
Local presence includes Space Clients in Space-wide delivery and excludes them
from personal recipient selection.

Host policy remains: Space Clients cannot manage Admin Hosts; they
have read-only Host-management access to a Host bound to the same Space. User
writes to Space Hosts require current Space OWNER through Core. This does not
define general Space business permissions. The agreed business hierarchy is
[READ < WRITE < MANAGE](space-access.md), with Space Clients capped at WRITE.
Ordinary business configuration such as dashboards and automations is writable;
identity, credentials and infrastructure require management. Host user administration is independent of business tokens. The current Core
Host inventory adapter still creates User administration sessions and therefore
denies Space callers until the separate Space-mode Host inventory is implemented.
Instance/client read routes remain available without granting Host management.

Device factory reset remains the supported way to clear device enrollment. It
must stop old sessions, persist reset intent, erase device credentials and keys,
and resume cleanup before authentication after interruption. Remote reset is an
authorized command executed by the device, not a server-only revocation. It must
bind the current enrollment/reset generation and must not replay after a later
enrollment. Pod-only reset and whole-appliance reset have different data scope.
This increment adds no remote reset endpoint or server-side revocation system.

## Verification

`tests/client_identity.rs` covers exact Space binding, absence of an acting user
for Space Clients, personal Pod identity, rejection of mixed/unknown principal
fields, missing enrollment, connection-ID confusion and credential replacement.
These are structural contract tests; they do not establish signature validation,
operation authorization, lifecycle safety or end-to-end runtime behavior.

## Shared Space Client conversations

Conversation selection is derived by trusted ingress from the verified principal.
The complete catalog key is `(tenantId, spaceId, surfaceId)`. A User selects its
existing personal surface. Every Space Client enrolled in one Space selects
`cs1:cg:c3BhY2UtY2xpZW50cw` (`ClientGroup("space-clients")`). The same surface
string in a different tenant/Space is a different catalog. It is not a Messaging
route and does not merge any external group or personal user's history.

`appClientId` and `credentialId` authenticate and audit each device independently;
neither partitions the group. Factory reset clears a device's credentials and
local state, not the Space's conversation catalog. A newly authorized enrollment
in the same Space can read the retained group. Unenrolled devices cannot do so.

Agent execution carries the same `ClientPrincipal`, plus originating Client and
enrollment metadata. The Space owner may pay for model calls without becoming
the actor. Any authenticated member of a group conversation may answer a pending
interaction; there is no same-user, same-device or additional responder-role
requirement. Execution retains the original actor and its authority. Business
authorization remains mandatory.
