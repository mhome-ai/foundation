# Standalone Wave BLE discovery v1

This is the target discovery contract. It adds no registered endpoint. The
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

Use a 128-bit service list in the primary advertisement. Put matching 128-bit
Service Data (AD type 0x21) in the scan response for the two onboarding markers.
Its payload after the UUID is exactly `01` followed by eight random, non-all-zero
bytes (`discoveryId`, opaque in transmitted order). Operating has no Wave
Service Data. The [vectors](../fixtures/wave-discovery.json) show complete AD
structures with least-significant UUID octet first. Both packets fit separately
in 31 bytes. The operating marker carries no identifier.

Collect the list and response from the same peripheral, adapter and live scan.
Keep UUID-list observations and Service Data distinct at the radio boundary.
A filter may match either source, but a Service Data key must never synthesize
a list entry. Keep the two fields separate in Relay responses as well.
Allow unrelated services for shared radios. Ignore unknown purposes. Reject
conflicting Wave markers, missing or mismatched setup data, duplicate data,
unknown versions and invalid lengths. Do not open GATT to resolve ambiguity.
Discard stale observations when the scan or adapter changes. A scan may need to
wait for its response. Cached GATT service discovery is not a live advertisement.

Generate an ID on opening a local window and retain it across repeated
advertisements for that window. Rotate on a new window, change of purpose or
restart. Never derive it from identity, MAC, Space or Plan. Merge matching
purpose and ID only for display across sources within a scan. Preserve the
source-specific locators privately. Ambiguity within a source requires a fresh
observation. The ID never selects an authenticated peer or resumes a Plan.

## Device eligibility

* Wi-Fi setup requires product-owned LAN with BLE, a local initial window and
  actual firmware permission for a first trial on an unconfigured network.
  Recheck these facts before the trial. Offline, deleted grant and failed LAN
  discovery do not imply eligibility. After commit stop Wi-Fi setup advertising
  and use the authenticated same-operation LAN handoff.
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
