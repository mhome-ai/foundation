# Legacy client appearance report

Each UI owns its local appearance settings. Clients no longer advertise remote
appearance reads or commands, subscribe to theme changes, or send appearance
reports. The `appearance` page remains a navigation destination with an empty
payload. Opening it never reads or writes settings.

During mixed-version operation, older native clients may send
`/app/client/appearance/report` in a FacadeCall. This compatibility receipt uses
the same Space-mode routing, Space read authorization, live authenticated client
and focus checks as before. The six-field request in
`schema/client-appearance.v1.schema.json` remains strict and cannot select a
client. Success returns `{}`. The receiver discards the values without storing
them or publishing to previous subscriptions. This acknowledgement does not
indicate that the settings are available to other clients.

When an older server queries client appearance while discovering pages, the
client returns `UNSUPPORTED` for the appearance operation. Page discovery and
navigation continue independently.
