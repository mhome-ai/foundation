# Room batch writes

`/app/room/create` accepts only `{roomNames: string[]}`. Tenant and Space come
from authenticated context. Supply one or more nonblank names. The backend trims names and compares them
case-insensitively against the complete input and existing Rooms before any write.
An invalid name, duplicate or index overflow rejects the request without writes.
There is no 99-name business maximum; transports retain their ordinary request-size limits.

The Room owner holds its Space write lease and commits sequential batches of at
most 20 Rooms. Each batch and its revision are atomic. The next batch starts only
after the previous commit is confirmed. Definite revision conflicts replan from
the latest snapshot using the same pre-generated identities; unknown commit results
are never automatically replayed. New Rooms follow the highest current index.

The result retains `rooms: RoomInfo[]` for confirmed created Rooms in input order.
RoomInfo contains `roomId`, `roomName`, `index`, `deviceCount` and `deviceIds`.
Nonempty `failed`, `uncertain` and `notAttempted` arrays identify the other names
and their pre-generated `roomId`; attempted entries carry a structured `problem`.
A confirmed rejection is `failed`; a timeout, lost response or lease loss during
an attempted transaction is `uncertain`, not proof of failure. Once any batch
stops, later batches are `notAttempted`. Confirmed earlier batches remain visible.
The Facade returns `partial` for an incomplete creation, even if no creation is
yet confirmed. Complete creation retains the previous `{rooms}` success shape.
Full and Essential preserve the same business fields and diagnostics.

Continue a known partial operation with only the confirmed uncreated names. Read
current Rooms to reconcile uncertainty; an absent read alone does not prove an
in-flight write failed. Unique-name validation and revision fencing remain
mandatory on every new write. Never silently retry the whole request with fresh
identities, and never perform compensating deletes to pretend cross-batch rollback.
Clients display the backend receipt and do not split or reconstruct operations.

`/app/room/devices/move` accepts `{entries: [{deviceId, toRoomId}]}`. IDs are
nonempty and unique after trimming. Each entry must explicitly contain
`toRoomId`: a nonblank string assigns the Device or Device group to that Room;
`null` removes its Room assignment. Missing, blank and nonstring destinations
are invalid. Assignment and unassignment can be mixed in one request. Assigning
a Group does not assign its members. Removing an assignment may clean stale
references without requiring that Device still exist.

Membership writes use the Room owner's existing lock, revision check and database transaction.
Validate the complete request before persisting any change. Retry only definite
revision conflicts with the same created identities and the latest snapshot;
never turn an uncertain commit into an automatic business retry. A validation
error or definite transaction failure leaves all previous Room rows unchanged.
Cloud membership transactions retain the maximum of 99 changed Room records plus
the revision record. Membership operations are never silently split. Sorting is
a complete atomic order change: AWS stores the canonical order in its revision
item, preserving that projection across ordinary Room mutations, so sorting more
than 99 Rooms does not require rewriting every Room. Bulk synchronization replaces
its authoritative row indices and clears a previous local order projection.

Move returns `moved`, `unchanged` and `notMoved` arrays. They preserve input order
within each partition. Null destinations omit `toRoomId` and `toRoomName` in
results; `moved` includes changed unassignments, and `unchanged` includes IDs
already unassigned. Current atomic execution has no per-item rejected writes:
`notMoved` is empty on success, and rejection returns an ordinary error.
Full retains the business DTO. Essential serializes the same write-result fields
to YAML. CLI, Agent, MCP and UI do not rebuild business outcomes.

The old singular `roomName` creation input and `/app/room/devices/remove` route
are removed. There is no compatibility dispatch, schema or client alias.
