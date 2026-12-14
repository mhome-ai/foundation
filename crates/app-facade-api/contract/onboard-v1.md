# Product onboarding transport

## Selected Hub Relay discovery

`/app/onboard/ble/discover` is a scan-only request to the selected Hub from a
directly authenticated User Client with Space Manage access. Cloud forwarding,
service, Agent and MCP ingress are disallowed. The operation accepts an empty
object after common envelope processing. Callers cannot choose a Node, adapter,
filter, attribute or GATT operation. A scan never connects, reserves a link,
starts an operation or consumes an authorization.

The Hub requests the two setup Service Data UUIDs from its authorized BLE
Relays. Follow the Wave discovery contract in mhome-onboard-api. Full data is
`wave_discovery::RelayDiscovery`. This scan found one pure BLE product.

```json
{"candidates":[{"purpose":"bleOnboard","discoveryId":"0203040506070809"}]}
```

Only `wifiSetup` and `bleOnboard` can appear. Merge identical hints across
Relays for display within this scan. Omit ambiguous observations within one
source. Never expose Node references, native locators, device addresses or
connection tickets. The hint cannot authorize a connection, resume a Plan or
identify a device across scans. Essential preserves the same candidates and
diagnostics. Native Client may combine these hints with its local Wi-Fi setup
observations. Pure BLE always requires the selected Hub Relay.

A successful empty array requires a completed scan with no eligible observations.
Missing, offline, busy or failed Relays must be distinguishable from that result.
Return partial coverage with structured warnings for failed sibling Relays when
a usable scan exists. Authority and required shared enumeration failures remain
request errors. Local Client BLE availability is independent of Relay coverage.

## LAN attachment

`/app/onboard/lan/attach` executes on the selected Hub for a directly authenticated
User Client with Space Manage access. Service, Agent, MCP and Cloud-bridge ingress
are rejected. Payloads use `mhome-onboard-api::carrier::LanAttachment` and
`AttachmentReady`: exact public Product/root, immutable Plan and a local socket
address. The address is a location hint, never identity or authority.

The current adapter accepts only standalone already-networked Wave and join-Hub
intent. Core checks its actual tenant/Space/Hub, runtime environment and persistent
Hub key, then opens the pinned purpose-3 carrier. Its bounded volatile attachment
lease survives Client disconnect but not Hub restart; it is not an operation
journal. Duplicate identical preparation reuses the live lease; a changed target
cannot replace it. At most eight attachments run, with a 120-second deadline and
Hub lifecycle cancellation.

`prepared:true` acknowledges transport preparation, not successful authentication,
grant installation, business readiness or product completion. The common device
engine owns Start and every role transition. Only the actual device's requests,
fresh Cloud current-Owner approval and exact durable readback can create/confirm
the role candidate. Client retry prepares the same approved Plan; it never creates
a replacement credential. Device Status remains the whole-operation result.

Native Client owns the local public read, paired carrier, logged-in Cloud exchange
and defined Start/status/explicit-retry protocol. CLI/UI are thin local callers.
Integration resolution and Entity materialization occur after communication
admission and are outside this transport operation.

The current native-local control surfaces are `/local/onboard/lan/start`,
`/local/onboard/lan/retry`, `/local/onboard/lan/observe`, `/local/onboard/status`
and `/local/onboard/close`. Open accepts a local `address`, optional six-digit
`pin`, explicit `noPin`, and caller-selected `responseDetail`. Status/close take
`sessionId` and `responseDetail`; open/status return `{sessionId,status}` with the
canonical device Status. Native Client renders Full/Essential; the local control
diagnostic timestamp is rendered in UTC in Essential, retaining milliseconds in
Full. A local session is an ephemeral account-bound connection, not device state.
Observe never starts or retries work. Close only closes that local connection.

Cloud approval is recorded before device Start. If that response or Start is
lost, reuse its original Plan. Saved-mode retry is the default; a caller may
explicitly provide the original configured PIN/no-PIN mode for a device that has
not saved Start and still has its physical window open. Do not infer durable
device state from Cloud approval, automatically downgrade a saved connection, or
allocate a new Plan/candidate. A normal initial Start also reuses an already
approved identical Plan rather than replacing it.

`/local/onboard/lan/discover` is a Native Client operation, not Core discovery.
Its Full result is `{devices:[{address,description,productId?}],incomplete}`.
`description` is the canonical common PublicDescription. `productId`, when
present, is a 32-lowercase-hex Wave model hint for display only; it is outside
`description`, Start, and Plan and never proves brand/device trust. The current
adapter accepts only standalone Wave, compares the public Wave physical ID to
its component ID, and omits an unavailable/mismatched model hint without discarding
the common candidate. App metadata lookup is an independent anonymous exact-ID
catalog read, never an addition prerequisite or business install request.

After observing device completion, UI may independently read `/app/wave/list`
for prepared business projections. Missing definitions or unavailable catalog
metadata do not reverse completion; an explicit `/app/wave/refresh` retries
business inventory only. No additional onboarding state machine is introduced.
