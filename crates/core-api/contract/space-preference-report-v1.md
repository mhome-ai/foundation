# Space preference reports v1

Send MWS server data (`sd`) to `/space/preference/reportUpdate` with the affected
`spaceId` in the envelope. Use the existing authenticated Space delivery path.
The JSON string in `payload` contains one property, `fields`, a sorted array of
distinct changed preference names. An empty array invalidates all preferences.
Never include preference values or user identity in this payload.

The Cloud publishes at the origin of a committed change. A Hub publishes when
a changed preference is committed to its local snapshot. A client can receive
both hints, in either order. Neither is a snapshot, an acknowledgement, or an
ordered revision. Delivery is best effort.

A client refreshes the active Space through `/app/space/preference/get`.
A report during a read requires a subsequent read. Coalescing must retain
the union of changed fields, with an empty list taking precedence. A
`language` or full invalidation also refreshes localized projections even if
the Cloud language is unchanged. The Hub may only now have caught up.
Recover missed reports on reconnect or foreground entry. Discard results
from inactive Spaces. Preference writes send only the user's edits.
