# Chat selection and delivery settings

The authenticated request Space owns delivery preferences. Personal chats belong
to the linked user. Their optional `spaceId` selects where the next ordinary chat
operation runs. It may name another Space. The user's own management list must
include a linked chat even if it has no selection. A group has one required bound
Space. Other members do not get another user's private selection.

`/app/messaging/route/list` returns `routeId` for management and `clientId` for
the concrete MessagingClient binding. Only the latter is a delivery target. Use
the top-level value, never a provider field. After a rebind, discard the old
client id. A list row's `projections` are the effective preferences in the
request Space, including when a personal chat operates elsewhere.

`/app/messaging/route/update` requires provider, placement, personal audience,
routeId and a nonempty spaceId. Validate ownership and membership before changing
selection. Reject group selection, activation fields, and any settings patch.
On success return the saved route. A switch neither registers an AppClient nor
changes delivery eligibility. A committed operation is not replayed in another
Space. Read the current value after an unknown outcome, without retrying the write.

Use `basic.notification.command.deliverySetting` for edits. Identify one
`messagingClient` by id, independently of personal selection. Authorization,
provider support and the original binding must be checked by the owning service.
Only supplied fields change. Explicit false and an empty level set are meaningful.
Disabling notifications preserves the configured levels. Dialog preferences are
independent. Do not enable an unsupported channel.

The cloud owns a local Host's group binding. If the preference is committed but
the Host cannot confirm applying it, the command returns the saved values with
`applicationStatus=pending` and `MESSAGING_GROUP_SYNC_PENDING`. Facade preserves
this as a partial outcome. Display the saved values and warning, then refresh
without replay. A response from an abandoned UI session must not mutate a new
session or display its mutation result.
