# mhome-host-auth

Shared Host management policy, cloud-token validation rules and Host TLS identity.
The canonical wire types live in `core_api::host::access`. The optional `authority`
feature owns server-side JWT verification, public Host identity metadata and
administrator ACLs. Platform adapters own the signing store, installation lifecycle
and transport wiring.

- `policy`: fixed `admin`, `spaceSelf` or `spaceDep` mode, current admin ACL or one Space,
  binding generation, permissions and effective service runtime policy.
- `access`: short-token issuer/audience/target/lifetime/permission validation,
  signed challenge validation and first-claim exchange-secret binding.
- `signatures`: Host DTO adapter to `mhome-crypto`, the sole P-256/JWS implementation.
  Duplicate JSON members and malformed compact encodings are rejected, including
  during unverified bootstrap inspection. The Host still owns claim validation.
- `authority` (optional): shared cloud key cache and validation, claim completion,
  administrator application/approval/removal and secure identity/ACL persistence.
  `authority::http` supplies the common bootstrap admission and HTTPS token gate.
  Adapters must not implement a second platform-specific authorization engine.
  Cloud proofs use the same shared ES256 parser/verifier and RFC 7638 IDs as Host
  proofs. The cached EC directory validates coordinates and IDs at load/refresh;
  malformed stored trust fails without deletion or automatic repair. `verifyOnly`
  preserves unexpired offline proofs during normal rotation; `disabled` rejects
  them. There is no RS256/legacy-directory reader. Cloud/mobile consumer cutover
  and publication remain required before product release.
- `local-state` (optional) provides private atomic binding and reset intent files
  for Client-owned installations. Only the colocated Client writes that binding.
- `appliance` (optional) provides a separate installation source for first-Hub
  products with an integrated display. The device engine owns the binding.
  Use `HostIdentity::appliance` with a fresh authenticated display-store reader.
  On the serialized native loop pass a stable, exclusively borrowed `HostWorker`
  and its synchronous `call` function to `meow_onboard/host.h`. No pointer or
  proof may outlive the call. Only the engine's confirmed Host role together
  with the exact private registration permits the single-Space runtime.
  Stop services on loss of that permission. Drain callers before reset or
  worker teardown. A Client file cannot reopen or authorize an appliance.
  No User credentials are shared in files.
  For first setup, supply the managed Core loopback port from the supervisor
  to `mo_host_setup_lan` after Host admission. The installed Host signs each
  private challenge and pins the local TLS peer. Only an empty Core store
  permits a create-only request. Pending work waits for explicit continuation.
  A local result permits the owner Client to confirm the exact connected Hub.
  A retry before confirmation keeps that option open. Only a positive admission
  using the same Hub's session advances the engine to display activation.
  Stop the service on frozen storage, including a failed Hub journal write.

User Clients hold their ordinary cloud login plus cached five-minute Host access
tokens. Native Clients persist Host pins and pending claim receipts; they do not
create Host-specific Client keys. Core forwards a User's token and preserves the
original caller. Space Clients have no Host management authority. There are no
Host refresh tokens, enrollment endpoints, offline management leases or delegated Core grants.

### Plugin move authorization

The trusted launcher can accept a single existing Node move using a current
User management token on each Host. Both Hosts persist the same bounded plan
without the token. Obtain installation details and the pinned Hub independently
of request data. A plan expires within 30 minutes. Closing it preserves a
withdrawal until expiry. Neither a migration record nor a proof grants access
to the management API, file storage or a Node connection.

Before pause, transfer and commit the Hub must construct a fresh single-use
`plugin_move::Challenge` from its trusted plan. Both Hosts recheck their
ACL, generation, installation and authenticated Hub before signing. Consume
both replies within 30 seconds. The Hub must still recheck current ownership,
Space epoch and binding in its decision transaction. After interruption, query
the durable decision before resuming either side. Timeout cannot elect a winner.
Host adapters must keep this authorization separate from the Plugin's business
connection. The library exposes no migration network routes.

First claim requires a direct LAN native Client, a fresh Host challenge and a
locally held random exchange secret. Cloud confirmation never substitutes for
that direct exchange. Daily management prefers native LAN and may use the current
Space Core as a proxy. Both paths end at the same Host checks. Runtime mutations
are never automatically replayed after an ambiguous failure.

See `../core-api/contract/host-management-auth.md` for wire endpoints and reset
semantics. Run `cargo test -p mhome-host-auth --features authority`.

The Rust signature API uses `p256` 0.14 types. Persisted PKCS#8 keys, public
coordinates, RFC 7638 thumbprints and 64-byte ES256 signatures remain compatible
with 0.13; no identity rotation is required. The `elliptic-curve` minimum version
also enforces the patched `crypto-bigint` dependency floor for downstream builds.
`tests/crypto_compatibility.rs` uses 0.13 only as a test oracle for old keys and
signatures; it is excluded from normal runtime dependencies.

## Host key ownership and TLS

Host Auth 2.0 requires a product-supplied `P256Signer` and explicit
`authority::StateAccess` when opening an Authority. `Initialize` creates only a
new public identity/ACL record; `Open` requires an existing record and checks its
Host ID, key ID, environment and product mode. Missing, corrupt, null or old
private-key state is an error. No key is created, exported, converted or silently
replaced by Authority. Existing development identities require an explicit reset.

The product must retain its exclusive installation lease in every supplied
signing handle, coordinate key creation with initialization, and stop/drain its
writers before explicit key reset. This library does not select an OS store or
claim that every product lifecycle adapter has already migrated. Authority
retains its handle through cancelled blocking writes/signing. Challenge, receipt
and Preview signing use the injected handle on blocking workers; Preview proof
creation is now asynchronous. Direct signing admits at most eight workers per
Authority; ACL mutations remain serialized through their durable write gate.

`certificate_with_signer` creates only a public Host certificate using an injected
`P256Signer`. Certificate creation may block and belongs on the owner's blocking
worker. `server_config_with_signing_key` accepts that public certificate and either
the direct platform TLS key adapter or a child-service broker handle. It verifies
their public keys match before configuring TLS 1.3. No private PEM is required by
these entrypoints. Listener handshakes still use the bounded `tls-server` worker.
The product prepares its public certificate and provides `tls_signer()` to the
direct TLS adapter or restricted child-service broker. Authority no longer writes
`host-key.pem` or `host-cert.pem`. Native product adoption and publication are
separate from this shared-library source milestone.

Pinned Host LAN clients and servers use TLS 1.3 only. TLS 1.2 peers are rejected
before application requests; public HTTPS keeps its independent transport policy.
Android consumers require Android 10 (API 29) or later for the system provider.

The product keeps `identity.json` and its public certificate under its isolated
Host security root. Child services receive only that certificate and a broker
handle. Core/Node business identity keys remain independent of Host management.
The low-level PEM TLS helpers still exist for consumers not yet cut over; they
are not used by Authority and do not initialize an identity. Remove their product
uses during the coordinated Native consumer migration.

`PeerPin::trusted` verifies the authenticated Host public key and TLS handshake
signature. It does not depend on a LAN DNS name, public CA or offline device clock.
Only explicit first setup/public challenge operations use a temporary bootstrap pin.
A signed challenge or authenticated cloud response must establish the key before
sending credentials. Never substitute a new key after a mismatch or fall back to HTTP.
`tls-server` adds the bounded, concurrent Axum TLS listener. Certificates are prepared
on startup; changing identity requires restarting the owning services.
ClientHello reads remain asynchronous. Each listener admits at most eight blocking
handshake workers, within its existing five-second handshake deadline. Synchronous
key-store/signing calls therefore do not block the async executor. Cancellation
keeps the worker slot and signing handle alive until any in-progress OS call
returns; queued expired jobs never begin signing. This is scheduling isolation,
not a complete key-owner shutdown/drain or OS custody implementation.

`tls-broker` adds an independently testable Host signing broker for Linux, Android,
Windows and macOS. A child receives a public certificate and `TlsServerSigningKey`.
Only the Host receives the private signing handle. The endpoint accepts one
version byte (`1`), one hash-length byte (`32` or `48`), and that transcript hash.
The Host constructs the TLS 1.3 server CertificateVerify context and returns one
64-byte ES256 signature. Invalid frames/busy/retired requests close the connection.
There is no arbitrary-message, JWS, certificate, or TLS-client signing operation.
The child verifies the response against its expected Host public key before
returning the DER signature to rustls.

Both peers require the same OS user. Unix callers supply a trusted 0700 directory.
The socket and exclusive persistent lock use 0600. Only the lease owner reclaims
a safe stale socket. Windows uses a local pipe as described below.
At most 128 connections and 8 signing calls are
admitted, with a five-second network deadline including the child's nonblocking
connect. The blocking call retains its slot, signer and endpoint lease until the OS
returns, even if the request or shutdown future is cancelled. `shutdown` drains
these calls; `stopped` permits cancellation-safe listener supervision. The actual
signer must separately retain the installation's key-owner lease. The broker does
not choose an OS store, own credentials, or authorize a reset.

This library is not yet wired into the Host/Core/Node product owners. Their current
private-file consumers above remain until that coordinated source cutover; adding
this feature alone does not establish nonexportable Host custody.

`file-gateway` provides a loopback-only, random capability URL for native WebViews.
It pins the upstream HTTPS key from the authenticated artifact/Storage response,
streams data with Range support, forbids redirects and bounds active transfers.
Each native login holds a `FileOwner`, with child owners for WebView pages.
Retire the login synchronously before publishing its replacement; retire a page
on unload. Retirement cancels that owner and its descendants, including in-flight
transfers. Delayed tasks must retain their captured owner, never clear global state.
`register(&owner, grant)` rejects retired owners. Call `release(&owner, url)`
when a download finishes or its consumer retires; it releases only that owner’s
exact ticket and is idempotent. Keep media tickets for Range rereads until playback
consumers retire, and Storage tickets until session release or expiry.
Storage sessions explicitly grant a same-origin `/storage/v1` prefix; ordinary file
grants allow GET/HEAD of their exact URL. Explicit `method: "PUT"` grants allow only
PUT to that exact resource, including its original query. Connections are pooled by
origin and pinned key; authorization stays attached to each request. Cloud file
URLs keep normal CA trust.

`storage-local` provides a private Unix-socket server and bounded request frames for
one-object Storage capabilities. It supports memory streams, Range reads and
read-only file-descriptor imports without exposing source paths or repository
directories. Core/Storage supply the repository implementation and scoped grants;
the shared transport owns neither quota policy nor filesystem persistence.

`storage_grants::ReadGrants` (enabled by `storage-local`) signs reusable read
capabilities with a per-Space random HMAC key. At most one key per Space is
retained; issuing a capability prunes expired keys. Repeated HTTPS/Unix reads and unused
transport alternatives do not occupy the single-use mutation grant tables.
Revocation removes the Space key, so rebinding cannot revive previous tokens.
Capabilities retain exact object/owner permissions and expiry; they require no
Core connection during use. Tokens and keys remain process-local.

Run `cargo test -p mhome-host-auth --features storage-local,file-gateway` for transport tests.


## Managed service control (`local-state`)

`service_control` stores Host-owned per-service intent in private, atomically
replaced JSON. A separate, stable OS lock file coordinates every process:
shared permits cover Space activation, binding writes and restoration; the Host
uses a nonblocking exclusive permit to inspect usage and publish intent.
Only Host initializes records and writes `enabled`. Readers reject missing or
corrupt state. Platform defaults are supplied explicitly on first installation.

Managed launchers supply both `MEOW_HOST_SERVICE_CONTROL_DIR` (an absolute
shared directory) and `MEOW_HOST_SERVICE_ID`. Both absent denotes an explicitly
standalone runtime; a partial context is an error. Embedded Android services use
the Host security root, not their separate business workdirs.

A usage query returns all durable Space bindings, including offline/incomplete
ones, and unfinished local cleanup. Queries and teardown must not acquire the
admission lock. Unknown usage refuses disable. After committing `enabled=false`,
Host releases admission and stops the process under its per-service operation
lock. Stop failure retains intent, allowing retry even if the process is already
gone. Process death releases OS locks without erasing intent. Restart and upgrade
use ordinary stop/start, preserve intent, and never bypass a disabled setting.

## Shared native installation owner

The optional `installation` feature supplies `installation::HostIdentity`
on Linux, macOS, Windows and Android. iOS does not provide a native Host runtime.
Products select an explicit OS store. The library owns the installation lease, initialization journal, public Authority
record and restricted TLS broker lifetime. The factory runs after acquiring the
lease. Every signing handle retains that lease, including cancelled OS work.

A missing committed key or damaged journal is an error. An interrupted initial
creation resumes with the original key. Reset is startup-only, after all writers
have drained, and must be surrounded by the product's explicit durable reset
intent and Authority-data cleanup. The library does not authorize reset, delete
other components' credentials, or erase that intent.

Child services call `tls::require_host_identity` against the public Host snapshot
and certificate. It validates the Host ID and signing-key ID without loading a
private-key file or accepting the retired private-key-bearing identity record.
A real TLS handshake through the broker establishes key possession.

### Windows Host

With the `installation` feature, call `HostIdentity::acquire_windows` on a blocking
worker in the Host user's session. The Microsoft Software Key Storage Provider
holds one non-exportable P-256 key per canonical credentials directory and user.
This is OS protection, with no hardware guarantee. Keep the installation path
stable. The product decides which user may own a given machine and environment.
The installation lease only covers this directory. Moving only the files does not transfer the key. Use the normal explicit
Host reset while the owning account and original directory are still available.

The TLS broker uses a local named pipe derived from the canonical endpoint path.
Both endpoints check the peer account and session. The child verifies the reply
against its pinned Host public key. The Host retains its exclusive lease through
in-flight signing. Processes running as the same user are part of the same trust
boundary. This does not isolate arbitrary untrusted code in that account.

## Pure-P2P direct transport (`p2p-transport`, optional)

The default-off `p2p-transport` feature provides the shared pure-P2P data-plane
transport adapter (`p2p_transport`) for native Clients and Hubs:

- Sans-IO Full ICE (`is` with `pii` redaction and `ring`-backed HMAC-SHA1) driven
  by an owned Tokio UDP/STUN driver (`host`, `srflx`, `prflx` only; IPv4 and IPv6).
  `turn:`/`turns:`/`stuns:` URLs, URL userinfo/query/path, relay candidates and TCP
  candidates are rejected fail-closed so media bytes never traverse a relay.
- Strict RFC 7983 STUN-vs-QUIC demultiplexing (requiring the QUIC fixed bit `0x40`
  on both ingress and egress), provisional-to-committed path lifecycle with unused
  candidate invalidation and socket retirement, and bounded `quinn::AsyncUdpSocket`
  bridging (`IceAbstractUdpSocket`) with honest `may_fragment() == true` and
  disabled PMTUD (fixed 1,200-byte MTU).
- Pinned TLS 1.3 QUIC (`grease_quic_bit(false)` on both endpoints, 0-RTT disabled,
  ALPN `h3`, client `PeerPin` verification) with dedicated bounded server session
  OS threads gated by separate `handshake_slots` and `active_sessions` limits.
- First-party thin `h3::quic` adapter directly over `quinn` (`h3` without `h3-quinn`)
  delivering synchronous `STOP_SENDING(H3_REQUEST_CANCELLED / 0x10c)` across pending
  headers/reads, server-side `SendStream::stopped()` and receive-side `RESET_STREAM`
  cancellation observation while awaiting stalled upstream I/O, concurrent cloned
  client request senders, independent HTTP/3 deadlines, and six structured
  `P2pDiagnosticCode` outcomes with typed `P2pErrorKind` causes.
- `p2p_transport` enforces runtime tracing suppression around all third-party ICE
  calls (`tracing::Dispatch::none()`, zero global lock overhead) and redacts `IceCredentials` /
  `IceCandidateSignal` `Debug` output so credentials never leak even under host
  `TRACE` subscribers; `ICE_DEPENDENCY_TRACING_FILTER` (`is=off,str0m_proto=off`)
  remains exported as defense-in-depth for host log configs. All wire-transmitted
  credentials, tie-breakers, and STUN transaction IDs (both gathering and ICE
  connectivity checks) use `ring::rand::SystemRandom`. Default-feature consumers
  incur zero P2P dependencies; product routing adoption remains gated behind later
  phases.

## Direct content reads (`direct-content`, optional)

This feature joins the native file gateway and the pure-P2P transport. Enabling
it builds the adapters. The native Client uses LAN HTTPS only with an absolute
grant and a connected Hub for the same Space. A signed read path without an
origin always uses `register_remote_many`, even with a LAN connection. These
paths cannot be registered for local HTTP. The first remote batch uses
`/app/hub/content/get` with empty input to read the current Space, Hub,
generation and public key. Then `/app/hub/content/connect` exchanges the
offer and answer as direct/full App calls. Both are Hub targets requiring
a verified App installation and Space read access. The cloud can forward
control calls. No file URL, grant or bytes are part of that exchange.
Later reads reuse the live channel. A failed open returns an error and a
future explicit open may start a new connection. There is no automatic
cloud download or replay. Discovery uses the App's WebRTC STUN endpoints. Artifact identities and retention stay
unchanged. The handshake describes a connection between peers, independent of
the lifetime or number of files.

1. Keep a `FileOwner` for the authenticated Client, account and active Space.
   Obtain `FileOwner::content_channel` with the trusted
   Host public key and the current Space ID, Hub ID and Hub generation.
   The connection manager owns network changes and the choice of STUN servers.
   A default ICE configuration has no external STUN servers.
2. Call `ContentChannel::select_read_route` with the live authenticated LAN
   binding if available, and a callback exchanging one serialized
   `ContentSignal` for one answer. A matching LAN binding skips signaling.
   Otherwise both sides gather candidates before sending.
   Bound the authenticated request and response sizes and deadline, redact the
   entire payload from logs, and verify membership, caller identity and current
   Hub ownership independently of the supplied target. No file credentials or
   file data travel in signaling. Do not route these messages through an
   Artifact playback session mailbox.
3. On the Host, call `direct_content::answer` with the independently verified
   tenant, registered App client, target and shared process limits. Send the answer while running
   `PendingHost::serve` with the Host certificate and signer. Retire the
   handler when the authenticated binding is revoked. Pass a restricted
   handler for the existing content routes. Each stream receives the same
   verified App client. Match it against the owner of each grant or lease,
   and check membership, Space and generation before dispatching to the
   regular content gateway. Never derive identity from the request or offer.
4. Register up to 32 exact reads per call to
   `FileGateway::register_direct_many`. A stored read carries the signed
   content path. Short proxy reads and playback use a proxy path and lease.
   Never submit a LAN address as a remote authority. Keep the one-use or
   renewable semantics at the resource owner. Renew the same playback ticket
   with `renew_direct` and release individual tickets with `release`.
   The WebView only uses local file tickets. The Host adapter accepts GET
   and HEAD on the two read routes, excluding uploads, Storage operations,
   arbitrary URLs and application control paths.
5. A channel shares the outcome of its connection attempt. Reset a failed
   or obsolete network epoch explicitly with `reset_content_channel`.
   Retire the owner on logout or Space change. Do not replay a read after a
   failure. A consumed short ticket may no longer be valid. A confirmed
   `ReadRoute::NoDirectPath` before reading lets the caller check for an independently
   authorized alternative. It never converts an authorization, signaling or
   Host identity error into a cloud request.

Run `cargo test --locked -p mhome-host-auth --features direct-content` for
the gateway, direct transport and combined read tests. These exercise real
ICE, pinned QUIC and HTTP/3 with a local signaling callback and test content
handler. Real NAT traversal, cloud forwarding and product access control
require separate runtime verification.
