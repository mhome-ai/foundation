# Entity extension management

These App Facades operate on the existing standalone entity. They create no
second inventory and do not transfer Provider Connection data. Requests use the
ordinary Facade call envelope and current Space authority.

- `/app/entity/extension/get`: `{ "entityUid": "device-1" }`; Space read access.
  Returns `entityUid`, `revision`, `extensionBindings`, full `capabilities`,
  `visibleCapabilities`, and compatible instance `candidates` (service ID, Node ID,
  full canonical capability IDs). Candidates are computed from verified offers and
  current dependencies; reading never attaches an instance. The revision is an optimistic concurrency token.
- `/app/entity/extension/change`: `{ "entityUid": "device-1", "serviceId": "camera",
  "expectedRevision": 4, "action": "add", "nodeId": "camera-A" }`; Space management
  access. Actions are `add`, `disable`, `enable`, and `remove`. Only `add` accepts
  `nodeId`; it requires an explicitly selected compatible instance. Existing
  owned associations must be removed before adding elsewhere. Stale revisions
  fail without changing the association.
- `/app/entity/extension/default/set`: `{ "serviceId": "camera", "nodeId": "camera-A" }`;
  Space management access. Omit `nodeId` to clear the default. The selected default
  affects only unassigned eligible entities, never existing or disabled bindings.

Association changes return the current entity extension view. Default changes return
`serviceId` and `nodeId` (null when cleared). Removal clears extension-owned
settings, recordings and cached data, while preserving the source entity and its
Provider Connection. An unavailable owner or unknown acknowledgement leaves the
association `removing`; the response fails and subsequent reads expose that state.
Retry the exact association. Reassignment is remove followed by add, never an
implicit overwrite or data migration. Disable retains data and the same binding ID.

Bindings are keyed by service ID. `enabled` and `removing` require both `nodeId`
and `bindingId`. `disabled` has either both (paused) or neither (sticky opt-out).
Group projections are not standalone extension targets. Full support remains the
invocation contract; visible support applies authored shadow solely to presentation.

The device details panel reads and changes associations. Agent and CLI adapters
expose all three Facades, retaining the current revision and backend outcomes.
The UI has no default-instance editor. Plugin synchronization uses the separate
Core Node extension protocol, not these management interfaces. Cloud Spaces have
no native Plugin instances: they return empty candidates, preserve association
metadata and expose only eligible pure composites.
