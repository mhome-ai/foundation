# Entity extension management

These App Facades operate on the Provider-owned standalone entity. They create no
second inventory and do not transfer Provider Connection data. Requests use the
ordinary Facade call envelope and authenticated current Space authority. Core
owns local associations; Cloud forwards local Space requests and does not create
native Plugin owners in Cloud Spaces.

## Reads

| Target | Input | Result |
| --- | --- | --- |
| `/app/entity/extension/get` | `entityUid` | One extension view |
| `/app/entity/extension/candidates` | `entityUids?`, `nodeIds?`, `cursor?`, `limit?` | `items`, `instances`, `nextCursor?` |
| `/app/entity/extension/list` | `nodeId`, `cursor?`, `limit?` | Existing association `items`, `nextCursor?` |

All reads require Space read access. Candidates require at least one selector;
providing both selects their intersection. Lists contain 1–100 distinct, nonempty
IDs. Selected entity reads return each requested identity and do not accept a
cursor. Instance scans use opaque cursors bound to tenant, Space, operation and
selection, with a default page size of 50 and a maximum of 100. A scan page can be
empty after eligibility filtering and still have `nextCursor`; callers may
continue it. Reading never changes an association or chooses a default instance.

An extension view contains `entityUid`, optimistic concurrency `revision`,
`extensionBindings`, externally visible `capabilities`, `visibleCapabilities`, and `candidates`
(service ID, Node ID and canonical `full` capability IDs; candidates whose
visible capability set is empty after `full` filtering are omitted). Internal association
eligibility evaluates full execution support `S`, while externally returned
entity capability lists exclude `interface.ui.visibility: internal` (and Agent/MCP
discovery excludes `protocol` as well) and human-facing candidate summaries keep
only `full` capabilities. Candidates come from verified instance offers and current dependencies. A retained association is not
reassigned when a different candidate appears.

An entity item contains `requestedId`, `found`, optional `name`, `entityType`,
`sourceStatus`, `view`, `reason` and structured `problem`. Confirmed absence uses
`not_found`; an unreadable item uses `unavailable`. If only candidate computation
fails, retain the authoritative view and omit unknown `candidates`. Independent
read settlement follows [the resource read contract](resource-read-failures-v1.md):
use partial results with ID-scoped problems, fail all-unavailable selected reads,
and never turn authority or mandatory shared-enumeration failures into empty data.

Instance entries contain `nodeId`, `found`, and, when known, `name`, `hostName`,
`serviceId`, `readiness`, `connected`. Readiness is `ready`, `pending`,
`unavailable`, `not_extension`, or `retiring`; connectivity is independent of a
retained verified offer. Pending and unavailable must not be displayed as an empty
candidate directory. Reverse association lists retain disabled, removing and
deleted-source references even when the entity is no longer a candidate.

## Explicit mutations

All mutations require Space management access. Unknown input fields are rejected.

`/app/entity/extension/associate` is an add-only batch:

```json
{
  "items": [
    {
      "entityUid": "device-1",
      "expectedRevision": 4,
      "bindings": [
        { "serviceId": "camera", "nodeId": "camera-A" },
        { "serviceId": "analysis", "nodeId": "analysis-B" }
      ]
    }
  ]
}
```

Validate the entire input before side effects: 1–100 distinct entities, each with
its nonnegative revision and 1–16 distinct services with explicit nonempty Node
IDs. All selections for one entity commit atomically; entities settle
independently. Existing service owners cannot be overwritten. At commit, Core
checks the entity revision, source generation, runtime projection generation,
verified offer revision and contribution of every selected service.

The result contains `items`: each has `entityUid`, `outcome` (`committed`,
`rejected`, or `unknown`), a committed `view` or a structured `problem`. The Facade
status is success only when all items committed, otherwise partial, including
when all are rejected/unknown. Unknown means the backend cannot confirm the
write outcome; it does not authorize replay. Refresh before another explicit
selection. Instance notifications are coalesced after the batch.

`/app/entity/extension/change` takes `entityUid`, `serviceId`,
`expectedRevision`, and `action`:

| Action | Additional input | Effect |
| --- | --- | --- |
| `add` | `nodeId` | Associate an explicitly selected eligible instance |
| `disable` | None | Pause, preserving owner, lifetime and data |
| `enable` | None | Resume the same eligible owner and lifetime |
| `remove` | None | Fence execution, clean extension data, then release association |
| `unlink` | `bindingId` | Release the exact removing lifetime without confirmed cleanup |

Only add accepts `nodeId`; only unlink accepts `bindingId`. Every retained
binding (`enabled`, `disabled`, `removing`) requires both `nodeId` and `bindingId`.
No ownerless opt-out or default-instance policy exists. Remove and unlink delete
the service key; later add allocates a fresh lifetime. Stale revisions and old
acknowledgements cannot mutate a newer lifetime. Group projections are not
standalone extension targets.

Change returns the extension view and, for remove/unlink, `cleanup`:
`confirmed`, `pending`, optional `problem`. Successful detach acknowledgement
means confirmed cleanup. Failed/unreachable cleanup persists `removing` and
returns partial with pending cleanup. Explicit unlink returns success with
`confirmed: false`, `pending: false`: old data deletion is unconfirmed. It is
permitted only after the user chooses that consequence for the exact removing
binding. Reassignment is remove/unlink followed by a separate add.

## Instance retirement and onboarding

Plugin removal first persists local profile `lifecycle: retiring`, fencing new
admission. It drains all references, including disabled and deleted-source ones,
while retaining authentication so the owner can reconnect to acknowledge cleanup.
The partial removal result returns `disabled: false`, `lifecycle: retiring`, and
`remainingAssociations` while references remain. Retrying removal resumes the
same operation. Only after no references remain may identity revocation,
disconnection and profile deletion finish. No network call runs inside a database
transaction. Restart does not reset retirement.

Device onboarding uses selected-entity candidates after synchronization and room
assignment. Plugin onboarding uses only confirmed successful Node IDs to discover
compatible existing entities. Both flows begin with no selections, support skip,
and preserve completed onboarding if this optional step fails. Permanent entity
and instance management use the same Facades. Agent/CLI/UI adapters present and
forward choices; they do not reproduce backend matching or mutation orchestration.

Non-`internal` support (`full` and `protocol`) remains externally callable
through generic capability invocation (`protocol` is hidden from Agent/MCP
discovery, general UI controls and Automation without a separate caller-identity
invocation block); internal execution support (`S`) stays private to Core,
Native Plugins and declared Composite dependencies. Visible support applies
authored shadow solely to presentation. Pure Plan composites can still be
derived without an instance. Installation, inventory refresh and reconnect never
implicitly add an instance-backed association.
