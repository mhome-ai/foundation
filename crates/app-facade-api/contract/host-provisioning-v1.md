# Host provisioning v1

BLE-capable embedded Linux Hosts get Wi-Fi or recover an unfinished first claim
over BLE from a native Client (desktop/CLI Clientd, Android, iOS). Desktop, Docker
and Android Hosts use LAN discovery rather than advertising BLE setup.
Provisioning connects the Host to the LAN. The Native Client retains the BLE
claim token privately and, after explicit user confirmation, establishes ownership
through the existing LAN claim protocol. CLI/UI drive this session protocol;
they never receive the token or compose the claim and Hub setup themselves.

The BLE layer is the one pods use (`pod-commissioning-v1.md` sections 2 and 3):
same service UUID, manufacturer data with device kind `2`, protocomm security 2
with username `meow` and a 6-digit code, the same standard endpoints, and the
same characteristic UUID fallback.

## 1. Advertising

- A BLE-capable Host advertises during first network provisioning, while awaiting
  its first claim (including with a working network), or inside an explicit
  re-provision window. Restart never reopens first-claim authority on an already
  claimed Host.
- Flags: bit 0 commissionable (set while advertising, except during a code
  lockout), bit 1 set when the Host has a saved network, including unclaimed
  recovery and re-provision windows.
- `shortId`: the first 4 bytes of the SHA-256 of the Host bootstrap public key,
  which is replaced after factory reset. The bootstrap key only names the Host
  (`shortId`, `fingerprint`); it signs nothing in provisioning or claim.
- Local name: the Host name, at most 20 bytes.

## 2. Pairing code

- Unclaimed standalone Linux Space Hosts require a per-unit six-digit PIN on
  the case. The QR is exactly ASCII `ML:HOST:1:` followed by those six digits,
  including leading zeros. Only the user-selected Host session receives the PIN.
  A scan fills the same field as manual entry and requires confirmation.
  The label is independent of Matter. A missing or invalid PIN refuses pairing.
- The initial PIN handshake window lasts ten minutes from setup startup.
  A reconnect cannot renew it. A privileged local open can reopen an expired
  unclaimed window without clearing backoff. An established session keeps its
  own deadline. A claimed Host cannot reuse the factory window. Factory reset
  clears ownership and issued tokens but retains the label.
- Display codes are uniformly random six-digit values, visible locally while
  connected. They rotate after successful provisioning, five failures, or ten
  minutes from first display. Never log pairing codes or publish a label PIN.
- Every five rejected proofs lock handshakes for 30 seconds, doubling per
  consecutive lockout up to ten minutes. Success resets the counter and backoff.
  Lockout never rotates a factory PIN. While
  locked the Host advertises with the commissionable flag cleared, its
  `proto-ver` app info is `"meow":{"ver":"1","cap":["host"],"lockedForMs":N}`
  with the remaining lockout, and every handshake is refused with ATT
  Insufficient Authorization, like a wrong code. The commissioner reads
  `proto-ver` after each refused handshake and fails the session with
  `code_locked` when `lockedForMs` is present. The Host's local status reports
  the lockout end as `lockedUntilMs`.
- One BLE connection at a time: a second central is disconnected, and only the
  central that owns the setup session may write. Request and response buffers
  are kept per central.
- A session ends 10 minutes after connect, or 2 minutes after connect without
  a handshake.

## 3. Endpoints

| Endpoint | Encrypted | Purpose |
| --- | --- | --- |
| `proto-ver` | no | app info `"meow":{"ver":"1","cap":["host"]}` |
| `prov-session` | handshake | security 2 |
| `prov-scan` | yes | standard Wi-Fi scan |
| `prov-config` | yes | standard Wi-Fi set/apply/status |
| `prov-ctrl` | yes | standard reset after a failed join, before a retry |
| `host-info` | yes | Host information and finish |

Fallback characteristic UUIDs: the standard endpoints as for pods, `host-info`
`0xFF54`.

`host-info` bodies are UTF-8 JSON, at most 480 bytes:

- `{"op":"info"}` →

  ```json
  {
    "protocol": 1,
    "hostId": "…",
    "name": "Kitchen Host",
    "productId": "camera",
    "firmwareVersion": "0.9.0",
    "fingerprint": "<hex SHA-256 of the bootstrap public key>",
    "wifiConfigured": false,
    "authorizationMode": "spaceSelf",
    "onboardingRequired": true,
    "networkOnline": false
  }
  ```

  `productId` is optional. `onboardingRequired` reports whether this Host still
  awaits its first claim and is required. `networkOnline` reports current LAN
  readiness. `authorizationMode` is the persisted installation role, independent
  of upgrades. A securely paired Admin Host with `networkOnline: true`
  and `onboardingRequired: true` can finish without resubmitting Wi-Fi. `finish`
  issues a fresh first-claim token after checking authoritative Host ownership.
  Already claimed Hosts never issue a new first-claim token.
- `{"op":"identity"}` → `{"hostId":"…","publicKey":["<P-256 x>","<P-256 y>"]}`.
  The separate encrypted record fits the BLE attribute budget. Native retains
  this key and pins the subsequent LAN TLS connection to it before sending any
  claim token, exchange secret or cloud grant.
- `{"op":"networkTarget"}` reports `user`, `space` (with claimed Space/Tenant),
  `ownHub`, `firstHub` or `unclaimed`, derived from Host authority and the installed Core's
  durable identity. It does not trust Pod profile caches or caller assertions.
- `{"op":"prepareWifi","mode":"user|space|bootstrap|bootstrapRecovery|ownHub","hub":[…]?}`
  prepares the network policy in the same secure session before `set_config`.
  Space uses the compact exact Hub identity tuple defined in the Pod contract.
  Only an explicit first-Hub enrollment may request bootstrap; an existing Hub
  is exempt from finding a different Hub only when its own Core identity matches
  its Host claim. Ordinary Space re-provisioning obtains current Hub identity
  online. The Host validates its own role/claim and rejects changed targets while
  joining. A new central cannot reuse the preceding central's target or password.
- `{"op":"finish"}` → `{"ok":true,"claimToken":"…"}`. After a successful
  first-provisioning join, or secure recovery with an already working network,
  the response carries a claim token: 32 random bytes as 43 unpadded base64url
  characters. A new join persists its token hash before applying Wi-Fi and
  exposes the token only after success. Recovery issues a fresh token after
  checking that the Host is still unclaimed. Repeated `finish` requests in the
  same session return the same token. A claimed Host's re-provision window
  carries no first-claim token.
- `finish` returns `{"ok":false}` when the requested network has not been
  established and the Host is not recovering an unfinished claim on a working
  network. Refusal keeps the current setup session open. The Client reports
  completion only after a positive receipt, with a valid token when the secured
  Host information indicated that first claim was pending. A receipt that
  unexpectedly carries a token for an already claimed Host also fails.
  `finish` ends the central's setup session. Without it, the Host disconnects the
  central 30 seconds after a successful join; the commissioner retries `finish`
  within that window. Network readiness and mDNS announcement do not establish
  ownership. An unclaimed Host keeps its BLE recovery surface available;
  a claimed Host closes a re-provision window
  after the join.

Every request and every encrypted response is at most 512 bytes; the response
is read with offset reads. `prov-scan` start blocks while the Host scans and
answers within 12 seconds, so commissioners give that exchange a longer timeout
(the shared core uses 30 seconds). Scan result requests return as many of the
requested entries as fit one encrypted 512-byte value, possibly fewer than
`count`; commissioners advance `start_index` by the number of entries returned
and stop at `result_count` or on an empty page. This also works with ESP-IDF
devices, which return exactly the requested entries (commissioners ask for at
most 4 at a time).

`prov-config` status reports `connected` with the IPv4 address after the Host
has saved the new profile. The Linux backend first activates a temporary
profile, then proves the exact target Hub through that trial interface within
30 seconds of obtaining an IP for ordinary Space devices. On failure or local cancellation it removes that profile and attempts
to reactivate the previous one. `connection_failed` may distinguish
`auth_error` or `network_not_found`. After a failed join the commissioner sends
`prov-ctrl` reset before the next `set_config`.

## 4. Native Client targets

Handled by the native Client, never forwarded. Payloads are domain input JSON.
Candidates come from the shared discovery (`/local/pod/discovery/*`) with
`kind` = `host`.

| Target | Request | Response |
| --- | --- | --- |
| `/local/host/provision/start` | `{"candidateId"}` | session snapshot |
| `/local/host/provision/code` | `{"sessionId","code"}` | session snapshot |
| `/local/host/provision/wifi` | `{"sessionId","ssid","password"?,"enrollment"?}` or `{"sessionId","enrollment"}` | session snapshot |
| `/local/host/provision/wifi/scan` | `{"sessionId"}` | session snapshot |
| `/local/host/provision/status` | `{}` | `{"session": snapshot or null}` |
| `/local/host/provision/authorize` | `{"sessionId"}` | session snapshot |
| `/local/host/provision/cancel` | `{"sessionId"}` | session snapshot |

Event `/local/host/provision/changed` carries a session snapshot. One session
per native Client, and none while a pod session is active; discovery scanning
pauses during either. Rejected requests use the error envelope and the stable
`details.reason` values of `pod-commissioning-v1.md` section 7. The session is
owned by the native core until success, failure or the session deadline. Host
setup is bound to the signed-in native account context, including before a Space
exists. An account change retires the session and its claim token; status and
queued events cannot transfer an old handoff to the new login.
Cancellation is explicit. It transitions through `cancelling` and reaches
`cancelled` only after the link and radio are released. Repeated cancellation
returns the same session; a different session ID is rejected. Cancellation during
`joining_wifi` is rejected as busy: applying Wi-Fi and handing off the first-claim
token form a bounded critical section. Leaving the UI does not cancel a session.
There is no renewal endpoint.

Session states: `connecting` → `awaiting_code` → `securing` → `reading_info`
→ `awaiting_wifi` → `joining_wifi`. A Host that already has an authoritative
claim completes here; this only changes its network. An unclaimed Host continues
through `awaiting_authorization` → `authorizing` → `completed`. User confirmation
calls `/local/host/provision/authorize`. Failure returns to
`awaiting_authorization` with `issue_failed`; retry is explicit, never an automatic
repeat of a write whose response may have been lost. The same paired Host key
and account remain required. Cancellation during `authorizing` is rejected as
busy, as it is during `joining_wifi`.

During local Space creation a dedicated Host may pause before Wi-Fi. Its
authenticated owner may supply the new Space ID with explicit `firstHub`
enrollment even when that ID is absent from the earlier membership snapshot.
Before sending Wi-Fi the Client obtains an online intent for that exact Space
and verified Host identity, or a recovery permit for its stored intent. A failed
or mismatched grant stops the operation. Normal network changes and ordinary
Pod enrollment retain their existing offered-Space checks.

The authenticated Host declares `canHostHub` from its installed product model. Only an explicit true permits first-Hub selection. It never implies installation or ownership.

Native includes the authenticated Host's required networkOnline boolean in
the session. A paired, online, unclaimed standalone Host can keep its network
by sending only sessionId and enrollment. This skips scanning and writing Wi-Fi
but uses the same owner, target and LAN checks. The Host verifies an existing
Hub on its current LAN or records the approved first-Hub intent. It rechecks
network readiness at finish. A wired result without a saved Wi-Fi profile
reports wifiConfigured false. Missing SSIDs remain invalid for offline setup,
network changes and Pod requests.

Space Hosts require an owner Space and explicit `firstHub` enrollment before
Wi-Fi is sent. Ordinary Space Hosts must verify the existing exact Hub. Explicit
first-Hub enrollment reuses the durable Hub setup engine after Host claim; the
result is accepted only for the same BLE-paired Host key and original Client LAN.
Admin Hosts require no Space. A combined Pod/Host uses the Pod session instead.

The Host first-claim token remains private to Native. It is sent with the existing
LAN `POST /v1/auth/claim` proof and exchange secret. The Host rejects a missing or
incorrect token with `HOST_CLAIM_TOKEN_REQUIRED`. Its validity ends at successful
claim, replacement by another secure setup, or factory reset. Repeating the same
owner's already committed claim reconciles through the ordinary claim contract.
There is no Core-proxied first-claim route. The first standalone Space Host
claim always requires the paired token, including Ethernet. An Admin Host
already online with no pending token can use the ordinary direct LAN claim.

The required `result.outcome` is `onboarded` after adding the Host or completing
first-Hub setup, and `wifiUpdated` after changing an already claimed Host's Wi-Fi.
It survives status/event reconciliation; callers must not infer the operation
from the current `host.onboardingRequired` value. `wifiUpdated` never carries a
`hubId`.

Only `completed` carries `result`: `{hostId,env,outcome,wifiConfigured,commissioned:true,
spaceId?, hubId?}`. Both IDs are present only when this operation explicitly established the first
Hub. `wifiConfigured` can be false only for an onboarded Host using its active
LAN without a saved Wi-Fi profile. `host` and optional reported IPv4 `addresses`
remain in the snapshot. No
public snapshot, event, CLI or UI result contains `claimToken`. Terminal errors
are `failed` and `timed_out`, both with `error`; cancellation uses `cancelling`
then `cancelled`. Wrong codes and failed Wi-Fi joins return to their input states.
The supported errors include `bluetooth_unavailable`, `device_busy`,
`disconnected`, `code_rejected`, `code_locked`, `wifi_auth_failed`,
`wifi_not_found`, `wifi_failed`, `lan_unavailable`, `device_mismatch`,
`issue_failed` and `session_timeout`.

The schema is `schema/host-provision.v1.schema.json`.

## 5. Host-side entry points

- First provisioning starts BLE at boot when the Host has no known network.
  BLE-capable Hosts whose authoritative local claim is still absent also restore
  setup after restart, keeping saved Wi-Fi. Network readiness is not ownership.
  An existing local claim, including one awaiting cloud confirmation, must never
  reopen first-claim authority. An unreadable ownership store refuses recovery.
- Re-provision window: opened on the target Host with `meow host provision open`.
  The CLI talks directly to the Host's local control socket, without a Client
  daemon. Mutating local provisioning commands (`open`,
  `close`, `factory-reset`) require root or membership in the `meow-admin`
  group (checked with the peer credentials of the local control socket); status
  is available with `meow host provision status`.
  Host identity, owners and services are kept. The window closes after a
  successful join, on `meow host provision close`, or after 10 minutes.
- Factory reset: from the local interface (`meowhostd factory-reset`). Stops
  services, forgets saved Wi-Fi on BLE provisioning appliances, erases owners,
  the Host security store and bootstrap key, and returns to first provisioning.
  Machine identity and installed software are retained.

## Interrupted first-Hub installation

The explicit first-Hub BLE flow records a durable installation intent before
trying Wi-Fi. Native obtains the securely paired Host identity and calls
`POST /api/v1/host/first-hub/begin` with `{spaceId, hostId, env, hostPublicKey}`
under the signed-in Owner. Cloud checks Space ownership and current Hub state,
returning `{intentId, space: {tenantId, spaceId}}`. The encrypted `prepareWifi`
bootstrap record carries this object as `firstHub`. It is not a Host claim or
permission to replace a Hub. Host persists it bound to its own installation key.

If Host was claimed to that Space but Core setup was interrupted, the next secure
`networkTarget` returns `{mode:"firstHub", intentId, spaceId, tenantId}`.
Native retains this exact Space and gets a fresh online Owner permit with
`POST /api/v1/host/first-hub/recovery/prepare {spaceId,intentId}`. It sends
`{op:"prepareWifi",mode:"bootstrapRecovery",firstHub:{intentId,space},authorizationId}`.
This is a compact private BLE record, not part of the public session snapshot.

After trial Wi-Fi obtains an IP, Host signs its current claimed status using the
permit as `probeId` and calls `/api/v1/host/first-hub/recovery/verify` over its
configured trusted HTTPS endpoint, bound to the trial Wi-Fi interface. Cloud
checks the Host signature and key, original Space, current Owner, five-minute
permit and absence of another Host's Hub/operation. The cloud permit determines
freshness; a rebooted Host clock does not extend it. Verification shares the
30-second post-IP trial deadline. Failure discards the trial and restores the
previous network; the Host's original claim is retained.

A successful recovery enters `awaiting_authorization`, then the existing Hub
setup engine continues for the same paired Host. It does not submit another Host
claim. Hub completion closes the cloud intent generation before publication;
removing that Hub later does not revive the old intent. A local Core identity
already durably installed uses `ownHub` network change instead. Neither path
changes the installation role. Reset removes this pending intent with identity
and ownership, while preserving the installation role.

## Completion and continuation

A confirmed Host claim is a completed checkpoint. A failure in first-Hub setup
must not repeat Host claiming. Native session snapshots update
`host.onboardingRequired` to false after confirmed claim success and discard the
claim handoff token. An unknown claim outcome remains unconfirmed until the
Host/cloud authority protocol resolves it; display text never decides ownership.

Cloud Hub `status: ready` confirms migration publication, not local runtime
readiness. Native `/local/hub/get` adds `hub.local.ready`, which is true only when
the exact authenticated LAN Hub reports its business request gate open through
`/app/hub/status` (`data.ready`). A connected socket alone is insufficient.
Shared Hub setup reports `WAITING_FOR_LOCAL` after cloud commit and completes
only with both `hub.local.connected` and `hub.local.ready`. Cloud publication and
local readiness retain separate meanings. A retry after cloud commit continues
the same Hub rather than reimporting or reclaiming it.

Direct LAN Space Host claims must use the same selected-Hub physical-LAN admission
as BLE commissioning. The native adapter validates the selected Space's published
Hub, pins its identity and verifies it on the same physical LAN as the Host.
A cloud Owner grant or the Host's own on-link address alone does not establish
this condition. First-Hub bootstrap has no existing target Hub to verify.
