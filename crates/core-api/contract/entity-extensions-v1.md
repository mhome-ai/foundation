# Entity extension runtime protocol

Core keeps one Provider-owned entity and per-service extension associations.
Public capabilities use canonical IDs. Package identity, Plugin service identity,
Node instance and association `bindingId` are separate values.

`HubRequestControl` contains optional `extension: {entityUid, bindingId}` and
`operation`. An extension can accompany a subscription operation; public-operation
and peer-call authority cannot claim an extension. Business payload fields never
supply this control. Requests use the existing authenticated Space-bound Node
connection and `{version: "v1", payload}` / `{version: "v1", result}` envelopes.

| Direction | Target | Payload / result |
| --- | --- | --- |
| Plugin → Core | `/plugin/extension/snapshot` | `{ifRevision?, cursor?}` → a complete page with `revision`, `assignments`, optional `cursor`, or `unchanged: true` |
| Core → Plugin | `/plugin/extension/changed` | `{revision}` hint; missed hints are recovered by periodic snapshots |
| Core → Plugin | `/plugin/extension/detach` | `{entityUid, bindingId}` → exact-lifetime cleanup acknowledgement |
| Plugin → Core | `/plugin/capability/invoke` | `{subject, capability, request}` → standard capability result |
| Plugin → Core | `/plugin/capability/discover` | `{subject, capability, request, discovery, input?}` → named discovery result |
| Plugin → Core | `/plugin/capability/subscribe` | `{subject, capability, request, listenerId}` → `{subscriptionId, listenerId, leaseSeconds, initial?}` |
| Plugin → Core | `/plugin/capability/renew` | `{subscriptionId}` → `{leaseSeconds}` |
| Plugin → Core | `/plugin/capability/unsubscribe` | `{subscriptionId}` → successful acknowledgement |
| Core → Plugin | `/plugin/capability/report` | `{subscriptionId, listenerId, subject, result}` |

`subject` is the calling extension's `{entityUid, bindingId}`. Core checks its
current association, admitted Plugin offer and declared dependency chain before
resolving each requested subject's actual implementation. Requests cannot select
a Provider, Connection or target Node. Discovery permits partial action inputs;
its dependency graph validates the inputs needed by the requested query.

Snapshot consumers acknowledge only complete successful reconciliation. Pages
share one revision; failed or partial reads do not mean deletion. The SDK watches
changes and periodically reconciles, independently of listener maintenance.

Listeners lease an existing Core subscription resource for 120 seconds. The SDK
renews at 30-second intervals, registers before subscribing to retain early
reports, and closes on generation replacement, disconnection, expiry or bounded
queue overflow. Core handles, local listener IDs, association IDs and provider
handles are distinct. Only state/event contracts can be subscribed. Core routes
reports to the exact listener connection; an old report cannot reach its
replacement. Last-reference cleanup uses the original provider owner. Dropping a
listener stops delivery and renewal; explicit close requests prompt removal,
while the lease bounds cleanup after cancellation or connection loss.

WebRTC device and Camera plugin signaling capabilities use
`interface.ui.visibility: protocol`: client SDKs select the unshadowed family
from entity projections and invoke them through generic capability invocation,
while Agent/MCP discovery, general UI lists and Automation authoring exclude
`protocol` capabilities without adding a separate caller-identity invoke block.
Core retains a bounded in-memory route keyed by Space, device, opening contract and
session ID. Signaling retains the original source/Connection/Node lifetime.
Source change or association removal revokes normal use; `close` can still
release the admitted owner. Unknown close is idempotent and cannot select a new
owner. Core-to-App Cast handoff authorizes the receiving AppClient on the
existing session and passes `deviceId` plus the exact `sourceCapability` on
`basic.app.command.prepareWebrtcSession` (which remains `visibility: internal`);
no seamless recovery across Core restart or source replacement is promised. This
is a media lifetime policy, not an arbitrary caller-selected routing override.
