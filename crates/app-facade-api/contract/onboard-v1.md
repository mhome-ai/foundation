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

## Hub attachment and result

All three App targets require direct personal Client ingress on the selected
Hub with Space Manage access. No Cloud forwarding, service, Agent or MCP ingress.
Use the canonical FacadeCall envelope. Product, Plan, operation result and
attachment types are defined by mhome-onboard-api.

`/app/onboard/attach` takes `{description,plan,transport}`. Validate the root,
Product, environment, generation, descriptor digest, current tenant, Space and
actual Hub identity. This slice supports standalone Wave with join-Hub intent.

* `{"type":"lan","address":"192.168.1.4:5555"}` prepares a pinned Hub
  connection to a LAN product through the local network.
* `{"type":"bleRelay","sessionId":"0123456789abcdef0123456789abcdef"}`
  arms takeover of a pure BLE product on the caller's active control stream
  for that exact candidate. Never attach through a public read, Wi-Fi setup
  link, arbitrary peer or another caller's session. Wait for final user
  channel release before authenticating as the Hub.

Return `{operationId,prepared:true}` only on preparation. Do not issue
credentials, claim completion or start a device operation on this request.
Identical repeat preparation can reuse a live lease. Reject conflicting routes
or Plans. Limit to eight concurrent attachments, 120 seconds each, fenced by
Hub lifecycle. Disconnect does not revoke an already armed attachment.
Recheck the actual device and saved Plan on takeover. Without device acceptance
there is no role work. Recover uncertain results against the original Plan.

`/app/onboard/result/get` accepts `{product,plan}` from an authorized observer.
Resolve only the matching operation on the current Hub. Verify against actual
authenticated device evidence and stored context. Return the OperationResult
directly as data. Use authorized control result.get or authenticated operating
binding.get. Never forward a grant, individual role credentials or a reconstructed
full Status. Absence or unavailable evidence is an error. Never start, repair,
renew or replay work on a read. A committed credential, an inventory entry or a
transport acknowledgment cannot prove completion. Business inventory remains
separate. Integration availability is not required for admission.

## Native Client operations

Private, local-only requests are submitted to the Native Client with the selected
Space context. The Client owns the ephemeral account-bound session, radio
selection and connection. UI and CLI submit user input and display outcomes.
Only the device engine advances the operation. No Client-to-Hub forwarding
of a local target. All local operations accept caller-selected responseDetail.

* `/local/onboard/discover` takes scan scope (lan, ble or all). LAN discovery
  uses local mDNS and public description. BLE discovery merges the current
  Hub scan and local Wi-Fi setup hints with independent coverage. Return only
  display candidates. Never open GATT on a scan. Do not silently enable BLE
  for a LAN-only request.
* `/local/onboard/start` takes the selected candidate and explicit PIN or
  no-PIN choice. Use the authorized current Owner and original approved Plan.
  Compare public and authenticated descriptions before effects.
* `/local/onboard/retry` explicitly continues the original authorized Plan.
  Default to saved mode. An explicit initial proof may be used only while the
  original local window permits it. No implicit downgrade or replacement Plan.
* `/local/onboard/observe` opens a read-only observer for an existing operation.
  Recheck current authority. Neither observation nor reconnection retries work.
* `/local/onboard/status` takes sessionId. Return only actual operation
  progress. For start, retry, observe, input and status return sessionId and
  status (OperationResult). Full preserves updatedAtMs, Essential renders UTC.
* `/local/onboard/input` submits requested network input only in the matching
  pending network action after authorization. Never expose this operation until
  the device network owner and protected input protocol are implemented. Never
  persist or reflect passwords in operation state, telemetry or logs.
* `/local/onboard/close` releases the local session only. It never cancels a
  device operation. User-session handoff to Hub is automatic and independent
  of this UI command.

These declarations describe the cutover contract, not installed product support.
