# Standalone Wave BLE discovery v1

This contract defines radio and scan-result semantics. App Facade owns routing. The
[operation](onboarding-v1.md) and [control](control-v1.md) contracts still own
binding, session authorization and results. Other product profiles, including
first-Hub installation, retain their own discovery policy.

## Pre-connection markers

During Wave discovery advertise exactly one purpose. In the following UUIDs the suffix is
`-1c4e-4a9a-9d19-7fc69305c87e`. The markers select the radio before any
connection, including a public description read. The GATT byte service
`5aa10000` and its characteristics stay separate from the markers. That service
alone never selects a route.

| UUID prefix | Purpose | Permitted physical central |
| --- | --- | --- |
| `5aa10010` | Wi-Fi setup | Client preferred, selected Hub Relay alternate |
| `5aa10020` | Pure BLE onboarding | Selected Hub Relay only |
| `5aa10030` | Pure BLE operating | Selected Hub Relay only, outside Add |

A single live 128-bit Service Data field (AD type 0x21) determines purpose.
The UUID selects the row above. The payload starts with version 0x01.
Both setup purposes append exactly eight random, non-all-zero bytes
(`discoveryId`, opaque in transmitted order). Operating carries the version
byte alone, with no identifier. The primary packet includes flags and the
complete Service Data field (30 bytes for setup, 22 for operating). The
reference scan response contains the matching 128-bit UUID list (18 bytes).
The [vectors](../fixtures/wave-discovery.json) use least-significant UUID
octet first. Neither packet exceeds 31 bytes.

Service lists are optional scan filters only. A missing, conflicting, cached
or synthesized service list cannot select, veto or change a purpose. Do not
wait for a second packet or infer purpose from GATT, signal strength, a
discovery callback, the requested filter or stored peripheral properties.

Use only Service Data observed in this scan on this adapter for this peer.
Drop cached fields on a new scan. Ignore unrelated services. Reject multiple
Wave fields, unknown versions, incorrect lengths and zero discovery IDs.
Repeated identical packets are normal. Conflicting observations for one peer
during one scan make that peer ambiguous until a fresh scan. Do not open GATT
to resolve ambiguity. A Relay must apply these freshness rules for a
Service Data filter before returning the observation.

Generate an ID on opening a local window and retain it across repeated
advertisements for that window. Rotate on a new window, change of purpose or
restart. Never derive it from identity, MAC, Space or Plan. Merge matching
purpose and ID only for display across sources within a scan. Preserve the
source-specific locators privately. Ambiguity within a source requires a fresh
observation. The ID never selects an authenticated peer or resumes a Plan.

The Hub projects an ordered set of Add hints as `RelayDiscovery` with a
`candidates` array. Each entry contains only `purpose` (`wifiSetup` or
`bleOnboard`) and `discoveryId` (16 lowercase hex characters in transmitted
byte order, including leading zeros). The pair is the display key. Operating
observations and transport locators are not serializable as Add hints.

## Device eligibility

* Wi-Fi setup requires product-owned LAN with BLE, a local initial window and
  actual firmware permission for a first trial on an unconfigured network.
  Recheck these facts before the trial. Offline, deleted grant and failed LAN
  discovery do not imply eligibility. After commit stop Wi-Fi setup advertising
  and use the authenticated same-operation LAN handoff. After authorized Start
  consumes the physical window, an interrupted, still unconfigured network
  action can advertise this same purpose for saved-operation control only.
  Require the original Plan and fresh continue authority for another trial.
  Never reopen initial pairing or accept a new Plan through that advertisement.
* Pure BLE uses owner `none`, BLE and no LAN. Advertise onboarding for a
  trusted local window, then only as needed to finish or resume that operation.
  Enable operating discovery for the authorized operating proof and normal
  bound reconnect. Keep other operating discovery out of the candidate list.
* An unfinished operation may need the same setup carrier for authenticated
  continuation. Eligibility comes from the saved operation and current phase,
  not a new initial window. Never advertise saved state, grant, PIN or account.
  Do not admit a fresh initial Start for pending work. Reset, unavailable
  resources or invalid storage cannot silently create an initial window.

## Connection selection and ownership

Scan without connecting. The Native Client requests only Wi-Fi setup locally.
For Wave addition the selected Hub scans both setup purposes through authorized
Relay Nodes for its Space. Require the direct authenticated local Hub route.
Return independent availability and busy diagnostics. No usable Relay means
pure BLE cannot proceed. A phone alone never substitutes for it.

Reserve one physical route per selected attempt, including across nearby
Relays. Concurrent observations grant no right to open another link. Confirm
release before changing radios. Before any possible Start or write, an alternate
eligible route may retry with fresh pairing and channel authorization. After a
possible effect, reconcile the original device, generation and Plan before any
explicit retry. No automatic write replay or seamless mid-session transfer.

The selected Relay carries a bounded onboarding byte stream for that attempt.
Never give the Client a generic GATT proxy. Never give the Relay a refresh
token, plaintext Wi-Fi input or device grant. After connection verify the
authenticated Product against the selected purpose. The user remains the Cloud-authorized caller. A selected
Hub proves its own identity in a separate session. Network input over BLE never
admits a Wi-Fi role. Transport readiness never implies operation completion.
