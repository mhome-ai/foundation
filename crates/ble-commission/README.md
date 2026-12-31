# mhome-ble-commission

Platform-neutral BLE and LAN discovery, pod commissioning and Host provisioning for
MeowLink native Clients. It implements the `/local/pod/*` and
`/local/host/provision/*` targets of `mhome-app-facade-api` once, so desktop and
mobile Clients only supply a radio, a GATT central, a native LAN browser, the signed-in cloud account
and an event sink.

A first Pod session checks its selected Space and native LAN after secure device
identification, before transmitting Wi-Fi credentials, and before issuing and
delivering authorization. The platform's `commissioning_lan` callback returns an
opaque identifier for the verified local network and, when assigned, the exact
Hub connection. A network, account, or active Space change invalidates the
attempt. A device-reported Wi-Fi replacement session keeps its stored identity
and follows its separate recovery rules.

## Local Space creation

Desktop, CLI and mobile share `hub::Commissioning::create_space` over the
account-level `/local/hub/creation` target. The active Space is never the
destination. The cloud owns reservations, membership, cancellation and
activation. The native Client verifies local access and drives the first Hub.

- `selectAppliance` takes hostId, hostKeyId and generation from a discovered
  unbound Host+Pod. Native rechecks the installed product capability and the
  signed joint identity. `ApplianceSelected` identifies both components and
  never reserves a Space, changes ownership, or grants authority to start.
- `pending` and `status` retrieve original requests without starting work.
  `start` takes immutable `input` (requestId, hostId, addressId, name), a
  route (core or dedicated) and an optional live Bluetooth session.
  Set `requireCreated` when the caller cannot authorize new setup.
- Install or enable MeowCore before starting an ordinary Host request.
  The native client checks current Host access and requires a unique running
  Core for this Host before allocation.
- The caller presents `BindingRequired` or `PairingRequired`.
  Use `continue` with the same requestId and the selected pairingSession or
  the productHub returned by the Host. Poll `Waiting` with `poll: true`.
  `declinePairing` releases just the pending pairing. `cancel` requests
  cancellation of the Space through the account service.
- A private, account-specific record is written before allocation. It contains
  the original input, route and known resource IDs. Pairing codes, Bluetooth
  sessions, credentials and Wi-Fi data stay out of the record. Reopening checks
  server status first. Only a verified `Created` receipt may be delivered.
  Send `acknowledge` after delivery or successful focus to release the record.

## Entry points

```rust
let core = Commissioning::new(platform, tokio::runtime::Handle::current());
// or, without a runtime of your own:
let core = Commissioning::with_own_runtime(platform)?;

core.on_adapter_state(status);          // whenever the adapter changes
core.on_advertisement(advertisement);   // every advertisement while scanning
core.on_lan_advertisement(advertisement); // resolved _meow-pod-init service
core.on_lan_removed(service_id);
core.on_lan_error(message);             // asynchronous browser/permission failure
let json = core.handle(target, payload).await?;     // facade request
let json = core.handle_blocking(target, payload)?;  // from a foreign thread
```

`is_target(target)` tells whether a facade target belongs here. Errors come back
as the `core-api` `ErrorResponse` envelope: `BAD_REQUEST` for unreadable bodies,
`UNSUPPORTED` for unknown targets, `PRECONDITION_FAIL` with a stable
`details.reason` (`RequestErrorReason`) when the request is refused.

Scanning only starts once the platform has reported a `ready` adapter, a
discovery lease is live and no session holds the radio. Dropping
`Commissioning` stops its tasks. LAN browsing follows discovery leases and active
Pod sessions, independently of Bluetooth availability. `LanDiscovery::set_browsing`
controls the native DNS-SD browser; HTTP/SRP is implemented once in this crate.

## Platform traits

All are `Send + Sync`. Async implementations use `#[async_trait]`;
implementations whose calls block (UniFFI foreign traits, for example) implement
the `Blocking*` variant and pass through `Platform::blocking`, which runs every
call on the blocking pool.

```rust
trait Radio {
    async fn set_scanning(&self, scanning: bool) -> Result<(), AdapterStatus>;
    async fn open_bluetooth_settings(&self) -> bool { false }
}

trait Central {
    async fn connect(&self, peripheral_id: &str, kind: DeviceKind)
        -> Result<Arc<dyn Link>, LinkError>;
}

trait Link {
    async fn exchange(&self, endpoint: &str, request: &[u8]) -> Result<Vec<u8>, LinkError>;
    async fn is_connected(&self) -> bool;
    async fn disconnect(&self);
}

trait Cloud {
    async fn account(&self) -> Option<Account>;
    async fn post_json(&self, account_context: &str, path: &str,
        space_id: Option<&str>, body: &str) -> Result<CloudResponse, CloudError>;
    async fn client_id(&self) -> Option<String>;
    async fn cloud_endpoints(&self) -> CloudEndpoints;
}

trait EventSink {
    fn publish(&self, target: &str, payload: &str);
}
```

- `Central::connect` maps endpoint names to characteristics by their `0x2901`
  user descriptions; `fallback_endpoint_uuids(kind)` lists the UUIDs to use
  when a device has none. `Link::exchange` writes then reads one
  endpoint.
- `Link::exchange` must use long (offset) reads: a Host answer can fill the
  512-byte attribute.
- `LinkError::Rejected` means the device answered the write with an error (an
  ATT error, including the Insufficient Authorization a locked Host returns);
  any other variant means the link is unusable.
- `Cloud::post_json` posts to a path under the cloud API base with the account
  identified by `account_context`, scoped to the Space `space_id` when given. It
  returns `CloudError::AccountChanged` when that account is no longer signed in,
  so credential issuance is never sent with another account.
- `cloud_endpoints` are the API and WebSocket bases the pod will use; loopback
  addresses are refused with `cloud_unreachable_for_device`.
- `EventSink::publish` is called in order from the blocking pool with the
  `/local/pod/discovery/changed`, `/local/pod/commission/changed` and
  `/local/host/provision/changed` payloads. Discovery events are coalesced to
  at most one per second.

## Sessions

At most one pod session and one Host session are kept, and only one of them
may hold the radio: starting either while the other is still running (or still
disconnecting) is refused with `session_active` or `busy`. The native core owns a
session until success, failure, explicit Host cancellation or its finite deadline;
leaving a page does not cancel it and callers do not renew it.

Host provisioning supports `/local/host/provision/cancel`. Cancellation remains
`cancelling` until the native link is closed, including a connection that completes
after cancellation was requested; late work cannot reopen the setup state.
Accepting a Host Wi-Fi submission reserves the uncancellable join/token handoff
before any device write; a rejected apply returns to retryable Wi-Fi input.
Pod and Host sessions belong to the signed-in
account context. Account replacement retires the old session, interrupts its link,
hides its status and strips account data from queued terminal notifications. A completed Host
session hands network information and an optional first-claim token to the App;
explicit LAN claim and cloud confirmation still establish ownership. An unclaimed
Host with a working saved network can finish secure recovery without new Wi-Fi.

A claimed standalone Host needs a fresh Owner permit for a network change.
An original Hub uses its installation receipt. A later Host uses its registered
key and the current published Hub. A Plugin Host also proves that Hub over
the trial interface. Changing Wi-Fi never creates an installation or a claim.

Pod sessions have no user cancellation endpoint. Only the pod's `commissioned`
response confirms success. Lost delivery/activation confirmation fails and releases
the link. There is no cloud revocation call; unused pending credentials expire.
Select the LAN candidate again to retry activation; the device retains a saved
network. The pod's secure channel verifies the full device ID, environment and
(after BLE handoff) identity key. A fresh handshake uses new cipher state, while the
entered code is held temporarily to avoid prompting twice. Completed or in-flight
activation is read before any new credential issuance. Completed enrollment
snapshots contain `podId` and `clientMode` (`user` or `space`), including after
reconnecting to a completed attempt. Reconnection checks both against the
credential being confirmed; a missing or changed mode fails rather than guessing.


A pod whose `pod-info` reports `"mode":"reprovision"` is in a Wi-Fi change
window: the session only joins the new network, waits for the pod to save it,
then completes with `"mode":"reprovision"` and no `podId`. No credential is
issued and the cloud is not called.

## Hub initialization

`hub::Commissioning` implements the native `/local/hub/*` setup facade for desktop,
Android and iOS. `hub::Platform` supplies account-scoped discovery, cloud state,
cloud authorization, direct LAN HTTPS and business-connection scheduling.
A new setup or explicit retry requires a fresh cloud probe signed by the selected
Host, including when Core is already installed. Resolve /v1/auth/challenge on
the Host control port with the same authenticated key as the paired Core.
The cloud verifies current Host administration or the exact dedicated Space
binding, as well as Space ownership. Committed continuation issues no grant.

The engine verifies the Core's signed challenge against the actual TLS peer and
runtime Space policy before sending secrets. Platform adapters reject route/login
replacement, redirects and proxy use. Confirm starts one fixed ten-minute attempt;
fresh retry retires the previous local job. Cloud/Core attempt IDs fence late work.
Status reconciles the exact committed Hub even if the setup response was lost.
When the cloud declines setup, the Client reports the cloud message before
reading success fields. For example, an unfinished Circadian save can postpone
migration. The owner can retry once the save finishes.

`/local/hub/setup/start` returns a tagged result: `PAIRING_REQUIRED` carries the
pairing session/code, while `RUNNING` and `COMPLETED` carry the exact `hubId`.
`/local/hub/get` also exposes this account's unconfirmed `preparation` on the
selected Space: `STARTING` contains `hostId` and `expiresAt`, while
`PAIRING_REQUIRED` contains the existing `sessionId`, `candidate`, `pairingCode`
and unchanged `expiresAt` (Unix milliseconds). Reads never restart pairing or
extend expiry. Confirm atomically replaces preparation with a Host-bound pairing
operation; cancellation and expiry remove preparation. UI operations recover a
lost start/confirm response through this read before permitting another mutation.
A retry reads cloud state first. Before the commit checkpoint it starts a fresh
paired attempt; at `FINALIZING` it uses the same cloud initiate entrypoint to
finish the recorded Hub without LAN discovery or new credentials. Completed
retries require the same Host and Hub. The cloud always rechecks Space ownership.
The command has the shared Core-request deadline (60 seconds); adapters receive
the cloud call's budget explicitly. A running migration is observed separately
within the existing ten-minute setup deadline. Failure preserves the recorded
phase for an explicit retry, rather than starting automatic recovery.

LAN adapters provide a native-selected `LanNetwork` for each numeric Pod endpoint.
The shared Security 2 HTTP transport binds every TCP socket to that interface
(Android also supplies its OS `Network` handle). It never uses proxy settings,
DNS, redirects or a default-route fallback. Missing/disappeared interfaces fail
the exchange. IPv6 DNS-SD scope IDs must agree with the selected interface.
This transport binding complements, rather than replaces, the selected-Space
Hub identity and same-LAN admission checks.

Personal Pod setup binds the assisting account and the Client's physical LAN,
independently of the initial UI Space's Hub. Space Pod setup additionally requires
the selected Hub's same-LAN admission. Both BLE Wi-Fi and already-networked LAN
activation use this distinction. The initial Space never grants User authority.
