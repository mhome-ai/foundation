# Protected onboarding control v1

Status: M0 implementation contract; real Cloud, C, Core and Client adapters are
required before exposing a listener. Structural types and corpus tests are not
proof of an authenticated product. No compatibility negotiation is defined.

## Authority and identities

Anyone may implement a Client or a device. There is no approved Client binary,
manufacturer CA, model certificate or pre-registered physical-device gate.
The platform authenticates the logged-in User and actual current Space Owner;
the device authenticates platform authority. The product proves its installed
P-256 root key. Each protected peer proves its own private key. None of these
checks can be replaced by knowing an operation ID or copying a signed token.

Every authenticating `keyId`/JWS `kid` is the RFC 7638 SHA-256 thumbprint of the
validated P-256 JWK, encoded as 43 canonical unpadded base64url characters.
Durable product/role IDs are separate and do not change with this encoding.
The binary hello root fingerprint remains raw SHA-256 of the 65-byte uncompressed
point: it is a fixed-width transcript field, not another `keyId`. Platform update
anchors, product roots and operational credentials retain their separate purposes.
A signature/key ID without the actual public point does not transport that key.

## Paired carrier

An unauthenticated public-description read bootstraps discovery, including a new
authorized Client with no cached identity. On a fresh byte-stream connection send
exactly `MOP` + byte 1 (4 bytes). The device replies `MOD` + byte 1, a big-endian
u32 JSON length (1..2048), and exactly `{product,rootPublicPoint}`. The point is
130 lowercase hex characters encoding the actual uncompressed P-256 root. Close
the connection after this one reply. Duplicate/unknown members and trailing input
are invalid. No saved Space, Plan, status, physical window, credentials or proof
is public. Reading neither changes storage nor opens a window or bootstraps time.
Reject reads while frozen/reset-pending. Use a two-second absolute read/reply
budget and only an idle operation workspace; do not evict an active control
exchange. The initial four-byte prefix also has a two-second budget.

The descriptor is an **untrusted hint**, even after structural, on-curve and
RFC 7638 key-ID checks. Use it to request the original approved
Plan from Cloud and pin the subsequent normal control connection. Compare the
authenticated description to the hint; Cloud still requires the current Owner,
fresh connection binding and actual root possession before authorizing access.
No saved-mode zero-root fallback is permitted. Discovery advertises
`_meow-onboard._tcp.local.` on the control stream port; operating Wave discovery
retains `_meow-wave._tcp.local.`. BLE byte carriers use the same bounded read;
[Wave discovery](wave-discovery-v1.md) selects a permitted radio before that read.
Radio service/reassembly implementation remains a separate acceptance gate.

Reuse Wave's selected SRP-6a/3072/SHA-512 and pinned mutual TLS 1.3 primitives,
including CertificateVerify, Finished and bidirectional encrypted context
confirmation. Keep the existing algorithm/certificate-role/pin checks; paired
local identity-container dates are not Cloud authorization expiry. No downgrade,
early data, resumption or TLS tickets. General Cloud HTTPS verification is unchanged.

Control has a distinct grammar and encrypted purpose **3**, never legacy grant
bootstrap purpose 1 or operational purpose 2. A control peer key is not thereby
installed as the Core's Wave operational credential.

All integers below are unsigned big-endian; public points are 65 bytes. Both
randoms are fresh independent 128-bit CSPRNG outputs per connection. Invalid
curves/points, encodings, modes or proof combinations fail before TLS dispatch.

| Structure | Exact encoding |
| --- | --- |
| Client hello (135 bytes) | `MOC` + byte 1; mode u8; proof u8; client random[16]; caller point[65]; expected root SHA-256[32]; expected generation[16] |
| Server hello (284 bytes) | `MOS` + byte 1; exact client hello[135]; server random[16]; root point[65]; descriptor digest[32]; generation[16]; physical window ID[16] |
| Mode | 1 initial physical pairing, 2 saved-operation control, 3 admitted Hub control |
| Proof | 1 selected PIN SRP, 2 explicitly configured local no-PIN; 0 only for modes 2/3 |
| SRP frames | direction u8 (`0=client,1=server`), round u8 (`1=A/B,2=M1/M2`), length u16; A[384], minimal B[1..384], M1[64], M2[64] |
| Pairing salt | SHA-256 of ASCII `meow.onboard.control.hello.v1` followed by NUL and the complete client/server hellos |
| Channel digest | SHA-256 of ASCII `meow.onboard.control.channel.v1` followed by NUL, both complete hellos and role-ordered complete SRP frames (none for proof 0/2) |
| Encrypted confirmation | purpose byte 3 + channel digest[32], checked in both directions before ready |
| Protected message | u32 length (1..16384), then one strict UTF-8 JSON object; duplicate members, unknown members and trailing input rejected |

Generation fields are the 16 decoded bytes of the canonical lowercase hex token.
Mode 1 returns a nonzero actual physical window ID; modes 2/3 return sixteen zero
bytes and never carry an expired window ID. Initial mode requires no saved Plan,
the actual unbound local window and its immutable selected
proof. Only initial mode may use all-zero expected root/generation; a discovery
hint is not prior authenticated identity. The selected PIN binds both keys and
the transcript; failed PIN cannot fall back. No-PIN retains the user-approved
active-intermediary risk during a physically opened initial window.

Modes 2/3 require exact expected root/generation and an existing saved operation.
They do not open/extend a physical window. A new caller uses a fresh control key
for each connection; no private caller key or authorization survives connection
closure. The server's fresh random and encrypted confirmation also bind a reused
public key to this connection's transcript. Refuse new operation/target changes.

Recheck the initial window before first durable Plan acceptance; TLS establishment
does not reserve an unlimited claim. Consume the window after `mo_start` durably
accepts that Plan. If its save is uncertain, close access and reopen actual state.
Further same-operation input/handoff/retry uses the authorized saved-operation
path, including a fresh LAN connection after BLE network commit.

Before caller authorization, only the public descriptor, bounded trust exchange,
fresh authorization nonce and exact signed authority-challenge/root-possession
exchange are available. A possession challenge must match that connection's fresh
device nonce and either its initial window target or saved exact Plan. Do not
expose saved Space/Plan/status, role writes, Wi-Fi input or arbitrary root signing.
Cloud gives an authorized replacement Client the saved approved Plan; it is not
read from an anonymous device-status endpoint.

Partial reads/writes retain bounded offsets and one absolute 20-second handshake
deadline; incomplete/invalid frames abort the connection. Protected transfer has
a 10-second no-progress limit and 120-second absolute exchange budget. BLE may
fragment the byte stream; it does not change framing/authority or require a frame
to fit the ATT MTU. A duplicate/out-of-order offset cannot advance a reassembler.
One control receive workspace is exclusive to the product operation; verification
scratch is disjoint. Business messages keep their separate 1024-byte limit.

## User control authorization

Cloud authenticates the logged-in User and current Owner, serializes approval and
one-use challenge redemption against the exact Product/Plan, and records the
actual requesting User and `ControlBinding` with the challenge. The existing
root possession proof covers its exact compact signed challenge. A challenge
created for another caller/session cannot be redeemed for this binding. Failed or
lost redemption never changes the Plan or a saved component candidate.

Use separate fresh one-shot nonce scopes. T1's `deviceNonce` payload field carries
the **trust nonce**, generated immediately before its measured snapshot request.
After verification, retain its fresh verdict on this actual control-session
instance until consumed by Start/retry. It is not an AuthorityChallenge nonce.
`authorization.begin` separately generates the **control nonce** and retains the
actual peer/channel binding. It is invalidated by a new begin or disconnect.

`ControlBinding` contains `deviceNonce` (the control nonce, 128-bit lowercase hex),
`callerKeyId` (the RFC 7638 ID of the actual TLS caller point), and `channelDigest`
(the digest above, 64 lowercase hex). The device retains these actual connection
facts; it must not compare two request-supplied copies.

In mode 1, `authorization.begin` accepts a structurally valid proposed Plan for
the local Product without making it durable or authorizing effects. Independently
verify the signed AuthorityChallenge against that exact proposal and fresh control
nonce before root signing; lock its exact Plan as this connection's volatile
`challengedPlan`. ControlGrant and Start must match it. Mode 2 instead requires
the saved Plan at every step. Standalone Wave rejects first-Hub intent. An expired
or replaced challenge cannot silently retarget the volatile Plan.

Cloud uses **two separate ES256 purposes** after possession/current-policy
checks. `OperationGrant` authorizes device-owned work and can be presented by that
device to role issuers. `ControlGrant`, type `meow-onboard-control+jws`, contains
`{operation:OperationGrant,binding:ControlBinding,access:observe|continue}` and
authorizes this actual controller connection only. Both repeat the exact target;
`ControlGrant.operation` is a signed payload, not another embedded token. The
existing issuer/audience, safe UTC-millisecond, maximum five-minute lifetime and
expiry checks apply. `observe` permits status only; `continue` also permits the
defined prepare/start/input/retry protocol. Neither permits arbitrary role writes.

Cloud redemption for `continue` returns both `authorizationProof` (the compact
OperationGrant) and `controlProof` (the compact ControlGrant). Redemption for
`observe` returns **only `controlProof`**: it must not issue an executable
OperationGrant. The nested `ControlGrant.operation` contains operation claims,
not a separately redeemable OperationGrant token. Native consumers reject an
operation proof in an observation response and require it for Start/retry.

Observation requires an existing approval matching the exact Product, Plan and
root identity. Cloud checks it when creating the challenge, at redemption and
again after signing, together with current Owner/Hub policy. Observation never
creates, renews or restores an approval, including when it was revoked while a
challenge or signing request was in flight. An explicitly authorized `continue`
request owns approval creation or renewal.

Send control authorization and operation Start as separate bounded messages;
each compact proof is at most 8192 bytes. Check `typ` as well as signature, key,
environment, root, generation, exact Plan, nonce, peer point and channel digest.
A copied operation/control token, challenge or operation ID alone grants no
access. On disconnect/reboot invalidate all volatile caller authorization.
Observe never calls `mo_start`, renews engine authority or resumes role work.
Each explicit addition/retry obtains the fresh verdict required by
[platform trust](trust-refresh-v1.md), even for a known cached business key.

## Admitted Hub control and device-owned admission

Mode 3 proves the exact selected Hub point with mTLS and a **Hub-signed**
`meow-onboard-hub-control+jws` ES256 proof. Its strict payload is
`{protocolVersion,environment,product,plan,binding}`, with the same exact
connection binding. `binding.callerKeyId` must equal the admitted Hub key ID.
The full point comes from the actual peer, not an unauthenticated key directory.
The signer is the matching Hub P-256 identity private key, not the product root.
Its protected header is exactly `{alg:"ES256",typ:"meow-onboard-hub-control+jws",
kid:<RFC 7638 Hub-point thumbprint>}`; signature is 64-byte raw R||S. Match both
header kid and the approved RFC 7638 key ID to the actual peer point before
accepting the proof.
This is a new purpose; the existing Hub discovery proof is unchanged and cannot
be replayed as onboarding control. For `hub:intent:first`, a Host adapter must
first supply the separately authenticated durable first-Hub result; a caller
boolean or self-discovery does not resolve that intent. Standalone Wave rejects it.

Core transport attachment makes a carrier available but creates no credential
candidate. The product's pending Wave action requests admission, carrying its
operation grant and fresh root proof. Core rechecks exact approval/Hub/role and
durably saves its independent per-device operational candidate before device
commit. Device verifies the candidate's private-key possession; Core confirms its
own durable result. `MO_CONFIRMED` requires both that result and authenticated
operational access. A transport acknowledgement alone proves neither.

Core's check includes an online read/redemption against the actual Cloud approval
record with current Owner/Hub policy before creating/committing a candidate.
It cannot trust a device's claim that it verified Cloud, or accept a signature
under an indefinitely cached disabled business key as proof of current approval.
Cloud approves the exact operation; it maintains no second authoritative global
physical-product Space binding table. The device's protected record owns that.

## Minimal protected message envelope

The strict envelope is `{id,kind,body}`. `id` is a positive uint32; transport
initiator (Client/Hub) allocates odd IDs and device allocates even IDs, increasing
by two without wrap/reuse for new requests. Replies echo the request ID. Exactly
one request per direction may be outstanding; reply kind/body must match it.
Unknown kinds/members and unexpected-direction messages abort. `ok` acknowledges
that protocol request only; only a canonical complete Status reports completion.
No public HTTP/IPC route is registered by this table.

| Request kind / body | Response kind / body | Actual producer -> consumer |
| --- | --- | --- |
| `describe` / `{}` | `product` / `{product,rootVersion,signerVersion,keySetVersion}` (zero only for a not-yet-provisioned signer/set) | Device owner -> Client/Core |
| `trust.begin` / `{}` | `trust.challenge` / `{deviceNonce}` (trust nonce) | Device entropy/clock -> opaque Client/Core carrier |
| `trust.root` / `{oldProof,newProof}` | `ok` / `{}` after durable progress | Platform management -> C trust verifier/store |
| `trust.signer` / `{proof}` | `ok` / `{}` after verified metadata install | Platform management -> C trust verifier/store |
| `trust.current` / `{proof}` | `ok` / `{}` only after full live verdict | Live platform refresh signer -> C verifier/clock/store |
| `authorization.begin` / `{plan}` | `authorization.context` / `{binding}` (control nonce) | Actual TLS peer context/device entropy -> Client or selected Hub |
| `authority.challenge` / `{proof}` | `authority.possession` / `{proof}` | Cloud challenge -> product root signer; product proof -> Cloud redemption |
| `control.authorize` / `{proof}` | `control.authorized` / `{access}` | Cloud ControlGrant -> actual Client-session authorization |
| `start` / `{plan,authorizationProof}` | `status` / `{status}` after durable acceptance | Authorized Client -> common engine; never directly to roles |
| `wifi.input` / `{operationId,hubPublicPoint,hostPublicPoint,ssid,password}` | `status` / `{status}` | Current Client over protected Wi-Fi setup BLE to the firmware network owner |
| `status.get` / `{operationId}` | `status` / `{status}`, or `empty` / `{}` | Authorized Client -> saved operation reader |
| `result.get` / `{}` | `result` / `{onboarding:OperationResult}` | Only the authenticated selected Hub for its exact saved Plan, read-only |
| `hub.authorize` / `{proof}` | `ok` / `{}` | Actual selected Hub key -> device control gate |
| `wave.begin` / `{product,operationProof,deviceNonce,profile}` | `wave.challenge` / `{nonce}` | Pending device Wave action without a saved native grant -> Core; Core creates fresh root-possession challenge |
| `wave.possession` / `{proof}` | `wave.candidate` / `{proof}` after durable candidate save | Product root -> Core approval verifier; Core candidate key -> device |
| `wave.commit` / `{operationProof,grantId,attemptId,deviceNonce,profile}` | `wave.receipt` / `{proof}` after Core durable readback | Device with durably saved native grant -> actual Core credential owner; the same idempotent command is used on first confirmation and explicit retry |

Every error reply is `error` / `{code}`, a bounded 1..64 ASCII reason identifier;
no secret, raw token or password is reflected. Proof fields are nonempty compact
JWS with their purpose-specific cap (8192 operation/control/role, 2048 management,
4096 live snapshot). Product, Plan, binding and Status use canonical definitions.
Describe reports public trust version progress only, never the saved Space/Plan.
`trust.begin` is requested only after root/signer metadata is prepared; applying
metadata cancels any pending live nonce. It is independent of control-nonce begin.
There is no `wave.reconcile` or `wave.absent` message. A missing Core candidate
returns `error` with code `candidate_missing`; it never authorizes replacement or
clearing the device's saved grant. Timeout or a failed/unknown database result is
not an authenticated statement that a record is absent.

Before authorization only describe/trust/authorization.begin/authority.challenge
and the appropriate authorize request are available. Mode 1/2 Clients cannot call
Wave role messages. Mode 3 Hub cannot call user Start or choose a Plan. All grants
and actual state/time/window/phase checks still apply after envelope validation.
## Initial Wi-Fi input

Only the physical Wi-Fi setup BLE carrier (local or Relay) for a product-owned,
LAN + BLE product may request this input. Public reads, ordinary LAN, pure BLE,
Hub control and observation can never submit it. The device must have an
eligible unconfigured network owner. A Host creating its first Hub needs its
own separately authorized network permit and cannot use this join-Hub input.

On successful continue-authorized Start, first persist the original pending
network action with `needsInput` and reason `wifi_input_required`. Consume
the physical window. Start consumes continue access, leaving observation
and **one** input on this same authenticated session, fenced to this
dispatch, unchanged Plan and the earlier of both expiries. Starting a new
authorization, closing the session or restarting discards the input permission.
An explicit retry uses fresh continue authority and the original Plan. Do
not reopen initial pairing, replay a password or change carrier on ambiguity.

The strict `wifi.input` body uses the exact saved operationId. Both public
points are 65-byte uncompressed P-256 in lowercase hexadecimal. The Client
obtains them from the selected authenticated Hub identity. Check the Hub
thumbprint against the approved Plan. The Host point pins the TLS endpoint
but never substitutes for the signed Hub proof. SSID is 1..32 UTF-8 bytes,
password is 0..63 UTF-8 bytes, both NUL-free, without normalization or trimming.
The firmware enforces supported network security and credential rules. Never
log, echo, persist in the journal, or forward these credentials outside the
protected channel and the actual firmware network owner. Clear temporary copies.

Consume the permission before dispatch. Return the actual current Status,
including running while the independent worker is active. Recheck eligibility,
clock and deadline before effects. If dispatch fails or the trial fails, require
explicit retry. An unknown commit requires reconciliation. After commit, retire
the setup carrier and use the existing LAN attachment for this exact operation.
A lost input reply never authorizes another trial. A successful transport ACK
does not settle the operation. This wire body is not an additional App Facade.

## Wave admission possession and durable receipt

`wave.begin.deviceNonce` is a new device admission nonce, not the trust/control
nonce. Core's challenge nonce is also fresh and one-use. The product signs type
`meow-onboard-wave-possession+jws` with its installed root: payload is exactly
`{protocolVersion,environment,product,plan,component,hub,nonce,channelDigest}`.
`component` is the declared Wave identity, `hub` is the authenticated admitted
Hub identity, `nonce` reflects Core's challenge. Core verifies ES256 with the
actual product point and exact expected fields, then checks actual Cloud approval.

`AdmissionFact` is exactly `{protocolVersion,environment,product,plan,component,
hub,grantId,attemptId,candidateKeyId,deviceNonce,channelDigest}`. IDs/nonces are
128-bit lowercase hex; `candidateKeyId` is the operational P-256 RFC 7638 key ID.
`WaveCandidateProof` is `{fact:AdmissionFact,publicPoint}` signed with the saved
candidate private key, type `meow-onboard-wave-candidate+jws`. `publicPoint` is
the validated uncompressed point encoded as exactly 130 lowercase hex characters
starting `04`. Check its RFC 7638 key ID/header kid, exact fact, actual
pinned Hub carrier and candidate ES256 proof before native device commitment.
All ES256 signatures use raw R||S and exactly alg/typ/kid protected members.

`profile` is the device's current 32-byte operating-protocol profile encoded as
64 lowercase hexadecimal characters. It is learned on the authenticated control
carrier, not from unauthenticated discovery. It is not product identity, an
Integration prerequisite or part of `AdmissionFact`. Its use for operating
authentication does not publish business routes or bypass inventory validation.

Before an initial candidate response, Core verifies the root's Wave possession
proof and current online Cloud approval. If the exact installation/operation
already has a candidate, Core reuses its saved grant, attempt and private key and
signs a new candidate proof for the current nonce/channel. It never rotates that
candidate on retry. A mismatched operation, committed record without a matching
device grant, or removing record is an error.

The device first durably saves and reads back its same grant/candidate, then sends
`wave.commit` with a fresh receipt nonce and its currently accepted operation
proof. Core checks actual root possession on the pinned mode-3 TLS carrier, the
exact Product/Plan and current online Cloud approval on EVERY confirmation,
including retries. A Hub control proof or a previous successful approval is not
authority for this write. The fresh grant's JTI and receipt nonce/channel may
change; installation generation, Plan, grant, attempt and candidate key may not.

In a FULL-synchronous transaction under the local Hub/lifecycle fence, Core
compares the complete saved candidate tuple. A matching `candidate` transitions
atomically to `committed`; a matching `committed` is read without another binding
write. Missing, mismatched, revoked or `removing` records are rejected without
allocation, replacement or resurrection. A lost transaction result requires an
actual readback before deciding what happened; timeout never means rollback.
After commitment Core reads the actual committed credential record and signs
`AdmissionFact` with its Hub identity key,
type `meow-onboard-wave-committed+jws`, reflecting that receipt nonce and current
channel. A signature over a lookup supplied by an adapter is insufficient: this
issuer reads the actual committed credential record before signing. Compare the
complete stable fact tuple against both owners' saved candidate; only nonce and
channel change on authenticated retry. Do not allocate a replacement candidate.

After the receipt, Core closes control and opens per-device operational mTLS.
Device accepts completion only when that exact key authenticates and both durable
outcomes are known. On reboot/lost volatile receipt before operating access, the
same action pauses. Explicit same-Plan retry accepts fresh operation authority
and authenticates mode 3 again. The device reads its actual native store: if it
has the matching grant it directly repeats `wave.commit`, without `wave.begin`,
candidate allocation or a native credential rewrite. The command completes a
still-pending Core candidate or returns a fresh nonce/channel-bound receipt from
the same committed record, then repeats operating authentication. If no native
grant was saved, the device runs `wave.begin`/`wave.possession` and accepts only
the original same-operation candidate. No recovery path replays business commands
or silently manufactures replacement credentials.

Only after verifying this receipt may a pending role admit the narrow operating
mTLS probe (`session.open` and exact `binding.get`). Business commands, inventory,
subscriptions and removal remain blocked until the common engine confirms the
Wave role. A reboot loses the volatile receipt/probe permission and requires a
fresh explicitly authorized confirmation. Healthy previously confirmed roles
keep their ordinary offline operating behavior.

The two-session limit is retained. Core closes the control session after its
durable receipt before opening the separately keyed operational session. Client
closure after required input/handoff does not stop device execution. Pure BLE
uses the selected Hub's Relay throughout. The Client's protected user session
runs through that carrier. End the user session before the selected Hub takes
over with a separately authenticated session. A logical session transition can
require physical release and reacquisition by the Relay. Never use Client BLE.
Attachment creates no candidates or role writes. This does not grant mode 3
user Start or full status access. Completion still requires actual device evidence.

## Current operation result

After `hub.authorize`, mode 3 may use `result.get` in an idle control exchange.
It has no selector. Check the authorized connection and the entire saved Plan
again on each read. Do not interleave it with outstanding device role messages.
It cannot start, renew, retry or advance work. Client modes retain `status.get`
under current user authority. The Hub may forward only the scoped projection
to a currently authorized Client. Recheck account, Space, selected Hub,
Product, generation and Plan. An operation ID alone grants nothing.

The common engine projects `OperationResult` from one validated durable Status:
`operationId`, `generation`, `phase`, `state`, required, nullable, bounded `reason` and
`updatedAtMs` (positive UTC epoch milliseconds). Use Status phase, state, error
and time rules. A complete result requires confirmation of every installed role.
It carries no Plan, secrets, role records or grant. Missing, frozen, uncertain
or reset-pending storage cannot yield a successful result. A stored observation
is scoped to the same installation and operation. Invalidate it on removal,
replacement or reset. Unavailable reads never invent a device state.

On the authenticated Wave operating session, use the parameterless
`binding.get` request. Its sole successful result is `WaveBinding` with
`grant:{grantId,attemptId,keyHash}` and `onboarding:OperationResult`. The first
two IDs encode the respective 16-byte values in lowercase hex. The last field
is lowercase SHA-256 hex of the 65-byte uncompressed operating public point.
Match all three against the current stored candidate, scoped to the actual
authenticated device, Hub, Space, generation and Plan. Require the exact
operation result independently. The Hub must never expose the grant in its
App result. No alternate grant-only wire format is accepted.

The operating proof follows the existing verified Core receipt. The device
must finish the pending role and persist the actual engine result before
reporting completion. Lost replies permit another read through an authenticated
operating connection. A read cannot repair an absent receipt, create a grant
or replay Start. Once proof succeeds, a user connection need not be reopened
to report completion. Business inventory/Integration readiness is independent.
See the [cross-language vectors](../fixtures/operation-results.json).

## Network preparation is part of Start

Accept the exact Cloud-authorized Plan with the common engine before any Wi-Fi
trial/write. Its pending `network` action owns preparation and commit. Keep that
action `needsInput:lan_handoff_required` after successful network commit until a
fresh authenticated LAN connection confirms the same root/generation/operation.
Do not complete network, shared binding or any role on Wi-Fi-setup BLE. Already
networked products verify the existing LAN path; pure BLE verifies its defined
carrier handoff instead. No second engine, operation ID or per-role App sequence.

The initial network owner rechecks eligibility, validates the exact Hub through
the trial interface within 30 seconds after IP, and commits/discards its own
configuration. An already configured/offline network is ineligible. A lost reply
or reboot after commit reconciles the saved network/Plan; it never overwrites Wi-Fi
or asks for a new initial window merely because the same operation was interrupted.
