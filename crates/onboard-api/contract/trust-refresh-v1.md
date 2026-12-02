# Platform trust refresh v1

Status: ES256 contract 0.7.x. Coordinated producer/device consumer cutover and
full-operation acceptance remain mandatory; this contract does not claim those
consumers are already migrated. This is platform trust-data
maintenance, not firmware OTA, a manufacturer-certification system or a second
product onboarding state machine. No live endpoint/store is claimed here.

## Required result and threat boundary

The same supported firmware can refresh ordinary Cloud business-verification keys
during explicit addition/retry, including first use without RTC after all original
business keys are retired. Client/Core are opaque carriers. They cannot nominate
trusted keys/time or mark data verified. A known cached `kid` still needs a fresh
authenticated current verdict. Ordinary already-paired local operation needs none.

Use ES256 (P-256/SHA-256). Provision a purpose/environment-specific platform
management EC public anchor with the SDK; it is not an HTTPS leaf certificate.
The management key is nonexportable under separately approved KMS administration.
The online refresh role has Sign permission on its refresh key only: **no Sign,
Grant or policy-administration permission on management or business keys**.
Management signs public transitions/manifests through a separate controlled path.
Independent device authors maintain no signing service or private platform key.

This profile assumes protected device state, qualified nonce entropy, authenticated
platform deployment/configuration, and nonexportable management/refresh keys with
effective disable/revocation. Retirement disables old refresh signing keys before
the new head becomes authoritative; no old refresh endpoint may keep signing an
old directory. Stale replicas fail rather than sign a stale head. Historical
public signatures remain available; routine rotation never needs retired private
keys online. Do not automatically destroy keys as part of this workflow.

An extracted retired **business** key cannot sign any refresh object. Extraction
of a historical delegated **refresh authority** can forge new nonces/time for a
virgin no-RTC device which has no later floor; this is a compromised update
authority and is outside ordinary business-key retirement. Likewise a compromised
trusted management key can create fraudulent successors. Do not claim resistance
only fails when every root is compromised, or hide this assumption behind an
expiry checked against time supplied by the same compromised signer. Such an
incident needs separately reviewed security recovery. Ordinary expiry/rotation
must never require firmware replacement.

## Authenticated objects

All signed JSON rejects duplicate/unknown members, noncanonical encodings,
unsupported algorithms and unsafe integers. JWS uses compact unpadded base64url,
ES256 and exact protected `alg`, `typ`, RFC 7638 `kid`; no key URLs, supplied `jwk`,
`x5c`, `crit` or detached payload. Verify signatures before using any new authority.
Public JWK is exactly `{kty:"EC",crv:"P-256",kid,x,y}`. Coordinates are fixed
32-byte unsigned big-endian values in canonical unpadded base64url (43 characters,
including any leading zero bytes). `kid` is the SHA-256 RFC 7638 thumbprint of
`{"crv":"P-256","kty":"EC","x":"...","y":"..."}`, also 43 characters.
Reject private members and non-curve points. JWS signatures are exactly 64-byte
raw `R || S`; KMS DER conversion belongs at the signer adapter, never on the wire.
Actual public-key parsing/checking is mandatory beyond string/schema validation.
Versions are positive JavaScript-safe integers, incremented by the platform, never
timestamps or client parameters.

| Object / protected `typ` | Strict payload and authorization |
| --- | --- |
| Root transition / `meow-trust-root+jws` | `{protocolVersion:1,environment,fromVersion,toVersion,key}`; `toVersion=fromVersion+1`, different successor key; identical payload bytes signed by old AND new management keys |
| Signer manifest / `meow-trust-signer+jws` | `{protocolVersion:1,environment,rootVersion,signerVersion,key}`; signed by the currently trusted management root; authorizes that key solely as refresh signer |
| Live snapshot / `meow-trust-current+jws` | `{protocolVersion:1,environment,rootVersion,signerVersion,keySetVersion,deviceNonce,keys,keySetDigest,issuedAtMs,expiresAtMs}`; signed by that manifest's refresh key, not a business key |

Each transition transports `{oldProof,newProof}`. Both are complete JWS over the
same payload bytes; enforce equality, old/new signatures and consecutive versions.
Require `oldProof.header.kid == currentRoot.kid` and
`newProof.header.kid == transition.key.kid`, deriving those IDs from actual keys.
Process one transition at a time and atomically persist the new root/floor before
using it. Retain all historical public transitions needed by supported anchors.
The head declaration from an untrusted carrier is a hint, never proof of freshness.

The signer manifest carries one key, not a validity-time delegation. With no RTC,
expiry alone cannot retire an old refresh authority. Rotation therefore uses a
monotonic signer version, actual KMS disable and a live nonce response. Any manifest
content change, including its root version, advances signerVersion. Same version
with changed content is rejected. A manifest never grants business authority.

`keys` is the complete current **enabled onboarding-business** projection, 1..8
unique keys sorted by `kid`; no Host directory's unbounded retirement history.
Omitted keys are unauthorized after installation. Disabling/replacing/reordering
the canonical set advances keySetVersion; never reintroduce a retired key under
another ID. Sort before hashing: representation order is not a new version.

`keySetDigest` hashes length-prefixed ASCII strings (u32 byte length, big-endian):
`meow.onboard.business-keys.es256.v1`, environment, decimal keySetVersion, then for each
sorted key its `kid`, `x`, `y`. `kty=EC` and `crv=P-256` are fixed by this profile. Sign the
complete payload; do not authenticate only a version or caller-provided digest.

## Explicit refresh and no-RTC time

1. Collect user inputs first. In the product's serialized owner, authenticate
   bounded management transitions/manifest from protected trust. Per-step input
   is bounded; the exchange has a 120-second absolute/no-progress budget as in
   control v1. Exhaustion pauses, retaining accepted progress for explicit retry;
   there is no unbounded allocation, background renewal or implicit erase.
2. Generate a fresh 128-bit device nonce and record qualified monotonic time
   immediately before requesting the live snapshot. Never persist/reuse a nonce
   across boot or an explicit retry. Cloud's refresh service reads the authoritative
   environment/head and enabled set atomically; only its exact active signer may
   sign the matching response. Recheck the authoritative head after signing and
   before returning; discard a response if its captured head changed. Publish
   management transitions only with the ready authoritative rollout, never as
   public preactivation hints. No cached/historical live response is acceptable.
3. Verify the nonce, exact environment/root/signer versions, keySetVersion floor,
   complete set/digest and actual signature. Measure through completed verification:
   no timer regression. Require positive UTC epoch
   milliseconds, lifetime <=60000 ms and safe arithmetic. Authenticated issue time
   plus the whole RTT is a conservative UTC upper estimate. Clamp it to the prior
   trusted UTC floor **before** checking it is strictly before expiry; no backward
   anchor or overflow is permitted. Native OS-clock products additionally check
   `issuedAtMs <= nowMs + 5000` and `nowMs < expiresAtMs`. No App/NTP/HTTP Date trust.
   The current device implementation defaults to a conservative 5000-ms measured
   exchange ceiling. That is not a wire timeout: M3/M4 may calibrate a bounded
   implementation ceiling from real carrier/crypto evidence while preserving
   `max(issuedAtMs + wholeRttMs, priorUtcFloor) < expiresAtMs` and the signed
   maximum 60000-ms lifetime. An exchange can never extend authorization.
4. Atomically install the complete verified state before exposing its business
   keys. An unchanged root/signer/key-set version and content causes **no flash
   write**, but still requires this new live verification. Discard replaced keys.
   No expired proof or partial write can be used to start work.
5. Hold the fresh verdict only for this explicit connection/authorization attempt
   instance, distinct from the control-authorization nonce; consume it when
   accepting Start/retry. On loss,
   expiry, disconnect or reboot require a new live exchange. A saved public Plan
   or cached enabled key cannot satisfy this gate. A failed refresh changes no
   Space/role credential and does not disable already healthy local roles.

The trusted clock holds over for at most six minutes using qualified monotonic
elapsed time, as the current bounded-clock contract does. A clock does not extend
any grant or turn a failed/restarted operation into automatic continuation.
General HTTPS/TLS validation remains enabled. Pure BLE uses the same signed
material and verifier; an MCU IP stack/HTTPS client is unnecessary.

## Protected state and bounds

The trust owner has one atomic private record containing current management key
and rootVersion, accepted signer metadata/version, complete business keys
and keySetVersion/digest. This is not another Space binding journal. Normal
role removal, reset and upgrade retain trust floors. Explicit trusted installation
creates initial state from provisioned anchors; normal missing/corrupt state fails
closed and never recreates defaults or deletes an NVS partition. Native atomic
storage qualification and the accepted exceptional-loss recovery boundary apply.

Check every floor before mutation. Lower versions and same-version different
content are rejected. A root transition can commit independently before the live
snapshot; subsequent failure retains that authenticated root progress and old
complete business cache but **no fresh verdict**. A changed manifest or snapshot
is installed atomically, never a partially visible set. Any uncertain save freezes
new effects; reopen actual protected state before continuing. Never roll back a
root floor merely to retry an older cached business token.
After independent root progress, an old-root signer manifest remains only a
version floor: it cannot authenticate a live snapshot. The replacement must match
the current root and advance signerVersion beyond that retained old-root version.
Reject management/refresh authority keys in the business projection, as well as
all signer or key-set rollback and same-version content equivocation.

| Resource | Limit |
| --- | --- |
| P-256 public point | Two canonical 32-byte coordinates; 43 characters each; on-curve validation |
| Business keys | 1..8 unique current enabled keys |
| Root transition compact proof | <=2048 bytes each; two proofs per transition, streamed one transition at a time |
| Signer manifest compact proof | <=2048 bytes |
| Live snapshot compact proof | <=4096 bytes |
| Protected JSON control message | <=16384 bytes, distinct from the 8192-byte operation-proof field and 1024-byte business frame |
| Signature/decoder workspaces | Exclusive to one trust exchange; input and scratch disjoint; no per-business-session snapshot reservation |
| Decoded JWS bytes | <=3056 = protected header 192 + live payload 2800 + raw ES256 signature 64; separate from compact input |
| Trust exchange | 10-second no-progress and 120-second absolute budget; signed live lifetime <=60000 ms; conservative measured-time expiry invariant above |

Producer serialization must be compact ASCII, with protected header <=192 bytes
and live payload <=2800 bytes. Base64url bounds are header 256 + two separators
+ payload 3734 + signature 86 = **4078**, within 4096. The eight JWKs and maximal
safe-integer fields fit that payload. Each root/signer payload is <=1024 bytes
(same bound gives 1710), within 2048; two root
proofs and their JSON wrapper fit 16384. Consumers reject oversized inputs before
allocation/reassembly. They need not accept whitespace/escaping that inflates a
valid object past these bounds. Do not silently truncate keys, metadata or chains.

No TLS/application frame is authenticated from a partial fragment. Test exact
maximums, overflows, duplicates, reordered/missing fragments, deadline/abort and
scratch overlap. The real complete SDK supplies verifier, anchors and supported
protected stores; a future callback alone does not update an old shipped binary.

The development RSA-to-EC cutover requires matched new binaries/anchors and an
explicitly authorized re-provisioning of incompatible development state. There is
no RSA reader or algorithm fallback in this profile. Future EC key rotations use
the signed transition flow above without a firmware update; this does not teach
old RSA-only firmware a new algorithm. Never silently erase old protected state.

## Verification gates

M0 independently reviews this precise profile and canonical negative corpus.
T1 must exercise actual Cloud signers, C verification and protected stores:
cold/no-RTC; all original business keys retired; disabled known cached key;
fresh nonce even with unchanged version; stale signer under the stated custody
assumptions; forged/reordered/truncated root transitions; wrong environment,
algorithm, digest or time; same-version equivocation; rollback; interrupted/
uncertain writes; no-write unchanged refresh; and preserved local operation.
M3/M4 exercise maximum material through actual BLE/LAN carriers. Unit/schema
tests are not KMS policy, MCU timing/storage/radio or installed-product acceptance.

Reference machinery: [JWS](https://www.rfc-editor.org/rfc/rfc7515),
[JWK thumbprints](https://www.rfc-editor.org/rfc/rfc7638), and
[TUF root rotation](https://theupdateframework.github.io/specification/latest/#update-the-root-role).
This constrained live-nonce protocol is not a claim of TUF conformance; TUF's
ordinary trusted-time assumptions are not silently applied to no-RTC first use.
