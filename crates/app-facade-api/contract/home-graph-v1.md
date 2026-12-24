# HomeGraph single-hop reads

These payloads cover the new describe and expand operations. Both operations use
Space-mode routing and require spaceRead. Trusted internal reads may use their
existing Space permit. Authorize the endpoints against current visibility on
every call, including empty batches. Existing single-resource graph reads and
all writes retain their contracts.

The selected catalog determines which platform relations are available.

| Relation ID | Forward | Reverse | Source |
| --- | --- | --- | --- |
| `platform/deviceRoom` | Device.room (0..1) | Room.devices | Direct room assignments |
| `platform/groupRoom` | Group.room (0..1) | Room.groups | Direct room assignments |
| `platform/groupDevices` | Group.devices | Device.groups | Saved membership |

Group is a Base entity distinct from a control target or a projected device.
Only device groups participate. A device never inherits its group's room.
A saved definition remains authoritative while applying and after a failed
apply. A deleting group stays readable for inspection and retry, but cannot
supply a verified match. If it affects a slot, return incomplete with the
remaining verified matches or unavailable when none remain. Never treat an
unverified membership as a complete empty set.

Use the [payload schema](../schema/home-graph.v1.schema.json) inside the standard
Facade call and response. The [shared vectors](../fixtures/home-graph.v1.json)
use a synthetic catalog. Its logical relation descriptors carry no credentials,
execution roles or instance facts. An omitted reverse endpoint forbids traversal.

- `/app/graph/describe` takes a type and returns only visible navigations from that
  type. The read mode is a hint. The catalog ID identifies this authorized view.
- `/app/graph/expand` selects one relation and direction and takes zero to 100
  [references](object-reference-v1.md). Decode the raw parent locators before
  converting to generic JSON. An omitted catalog ID selects the current view.
  Reject a mismatched ID, hidden or missing direction, invalid parent type or
  authority failure before any reader call, even with zero parents. A catalog
  ID cannot grant access. Validate the selected type kind and owner at runtime.
- Return one zero-based slot per input, in order. Coalesce reads only on equal
  bindings. Preserve repeated positions. Validate all target types, bindings,
  visibility and cardinality before responding. A single-valued conflict yields
  an unavailable slot. A diagnostic identifies the slot and exact parent.
- Only a complete empty set certifies absence. Incomplete requires at least one
  reliable match and a problem. Unavailable has only a problem. Unsupported
  and not_found are confirmed instance dispositions with no target set.
  Optional observedAtMs applies only to complete or incomplete sets.
- Shared failures abort the request. Any incomplete or unavailable slot yields
  partial with warnings unless every slot is unavailable, which yields error
  with all diagnostics in error.details.items. An empty batch succeeds. Full
  and Essential preserve the same conclusions and reference bindings.
