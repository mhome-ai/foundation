# Room batch writes

`/app/room/create` accepts only `{roomNames: string[]}`. Tenant and Space come
from authenticated context. Supply 1–99 nonblank names; names are trimmed and
compared case-insensitively against the batch and current Rooms. Duplicate or
existing names reject the entire batch. The response is `{rooms: RoomInfo[]}`
in input order. Each RoomInfo contains `roomId`, `roomName`, `index`,
`deviceCount` and `deviceIds`. New Rooms follow the highest current index.
One Room uses the same one-element array and result shape.

`/app/room/devices/move` accepts `{entries: [{deviceId, toRoomId}]}`. IDs are
nonempty and unique after trimming. Each entry must explicitly contain
`toRoomId`: a nonblank string assigns the Device or Device group to that Room;
`null` removes its Room assignment. Missing, blank and nonstring destinations
are invalid. Assignment and unassignment can be mixed in one request. Assigning
a Group does not assign its members. Removing an assignment may clean stale
references without requiring that Device still exist.

Both use the Room owner's existing lock, revision check and database transaction.
Validate the complete request before persisting any change. Retry only definite
revision conflicts with the same created identities and the latest snapshot;
never turn an uncertain commit into an automatic business retry. A validation
error or definite transaction failure leaves all previous Room rows unchanged.
Cloud transactions retain the existing maximum of 99 changed Room records plus
the revision record. No client-side splitting or fallback to individual writes.

Move returns `moved`, `unchanged` and `notMoved` arrays. They preserve input order
within each partition. Null destinations omit `toRoomId` and `toRoomName` in
results; `moved` includes changed unassignments, and `unchanged` includes IDs
already unassigned. Current atomic execution has no per-item rejected writes:
`notMoved` is empty on success, and rejection returns an ordinary error.
Full retains the business DTO. Essential serializes the same write-result fields
to YAML. CLI, Agent, MCP and UI do not rebuild business outcomes.

The old singular `roomName` creation input and `/app/room/devices/remove` route
are removed. There is no compatibility dispatch, schema or client alias.
