# General Entity list and selected detail

See the [general read policies](entity-v1.md). Do not add a mode, fallback, second
endpoint or an additional provider call per item.

- `/app/entity/list` accepts `{entityType, includeGroups?, integrationId?, connectId?}`
  and returns `{entities: [...]}`. The source and membership filters remain
  unchanged. A readable row carries `{metadata, entity, problem?}`. A known
  unreadable row carries `{requestedId, reason: "unavailable", problem}`.
- `/app/entity/detail/get` accepts `{entityType, ids}` and returns `{items: [...]}`.
  Normalize and deduplicate IDs in input order. Return a ResourceReadItem per ID.
  Its successful `resource` is the same `{metadata, entity}` as a list row under
  the same selection, audience and snapshot. Keep its optional diagnostic on
  the item. Confirm absence with `not_found`. Use `unavailable` with a problem
  for failed reads. Preserve [independent outcomes](resource-read-failures-v1.md).
- Only list rows and selected items carry per-resource diagnostics. A business
  field named `problem` or `widgets` cannot change the read outcome.
  Failure of optional group support leaves the definition readable and
  derived values absent. Essential may omit Blueprint tags and must preserve
  typed business fields, identity, ordering and errors.

The [wire schema](../schema/entity-read.v1.schema.json) checks the envelope.
The nominal type selected by the authorized source owns the remaining field
shape. See [shared examples](../fixtures/entity-read.conformance.json).

## Field ownership

The backend selects declared interface properties only, also in named nested
objects. An unknown field origin gives no permission to disclose a value.
Never copy a provider inventory object wholesale. Preserve typed values,
including false, zero and empty arrays. Never reconstruct values by parsing a
display string. An unreadable required field makes the object unavailable.

- `entity` contains one complete public object with its effective name. A
  Twin retains provider-local `id` and platform `uid`. Query Twins by `uid`.
  Query Entities by `id`. A saved Location uses `l:<locationId>` in object
  references, general reads, state and history. Space management retains
  its separate storage key.
- `metadata.kind` and `metadata.entityType` describe the actual type.
  A Group matched via its member type has kind `entity`, type `Group` and a
  Group definition in `entity`. Metadata supplies its member IDs. Continue
  to address group state and commands via the member type and Group target.
- `metadata` owns source Integration and Connection, active and issue flags,
  availability status and Blueprint tags. These fields cannot override
  the explicit source and context of an EntityRef. Never infer a Provider
  filter from an association on a built-in client.
- Return declared instance `capabilities` once on the entity, filtered for
  the caller. For a Group, the independently derived capability set belongs
  to metadata. Metadata holds the default `visibleCapabilities` subset.
  For AppClient and MessagingClient the default visible set is the entire
  caller-filtered capability list, including an explicitly empty list.
  Omission means unknown or inapplicable. Keep known empty lists authoritative.
  Enforce execution permissions independently.

External reference resolution keeps its own ordered reference receipts and
uses the same public field and name selection for the same object. Preserve
full internal execution inputs. Neither state nor history requires reading
the full public object.

## Panel

Use entityType `basic.panel.Panel` in the current Space. The general list and
selected detail read only the shared identity and name. No Groups or Connections
own Panels. The only matching integrationId is `basic.panel`. A list row looks
like this example.

```json
{"metadata":{"kind":"entity","entityType":"basic.panel.Panel","integration":"basic.panel"},"entity":{"id":"34b1abc052ee4b94b6798f73fe855dc9","name":"Front door"}}
```

Resolve the following closed reference through `/app/reference/resolve` for
the same public entity. Only the nominal type, its fixed Integration source,
the exact ID and an empty context are valid. Do not include the name, a user,
a connection or a Space ID in the binding.

```json
{"_type":"EntityRef","type":"basic.panel.Panel","id":"34b1abc052ee4b94b6798f73fe855dc9","source":{"integrationId":"basic.panel"},"context":{}}
```

The four `basic.panel` operations use `/app/capability/invoke` in direct mode.
Create returns `{panel,revision,href}`. Get takes `{panel}` and also returns
`name`, `html` and `reads`. The host supplies optional CSS classes without a
request or response switch. The 1.5 MiB UTF-8 source ceiling and the encoded
message budget both apply. Update and delete take the exact reference
and expectedRevision. Every change needs a requestId. Update replaces the
document and returns the same reference and link with a new revision. Delete
returns no business result. The shared catalog has no document fields.
External messaging surfaces cannot access this catalog or its documents.
