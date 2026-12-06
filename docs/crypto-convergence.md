# Cryptography convergence ledger

Implementation baseline: independently reviewed plan, 2026-12-01. Development
cutover has no compatibility reader, dual writes or algorithm fallback. Existing
real credentials/backups are not deleted by a source change. Publication,
infrastructure mutation and hardware acceptance are distinct gates.

## Current status, 2026-12-06

Current status below supersedes the historical dated implementation records.
Source delivery, publication, exact-snapshot software checks and physical/live
acceptance are separate; an older pending statement is not a current gate.

- The shared P-256/ES256 profile and purpose-separated custody ports are
  implemented. Current source consumers select Onboard 0.7.5, Crypto 0.6.0 and
  Host Auth 2.1.3. The unchanged descriptor conformance corpus retains its own
  immutable publication receipt; it is not a consumer version equality gate.
- The common device operation engine has seven-role state/recovery fixtures.
  Actual Native Client/Core/Wave adoption remains an already-networked standalone
  LAN Wave. Pure-BLE first addition, BLE Wi-Fi trial/handoff, Host/Pod role
  adapters and same-machine combinations remain source work. Existing standalone
  Host/Pod functionality is not proof of common-engine adoption.
- Native Host and Core signing consumers are integrated. Desktop Core credential
  generation isolation is the current local source delivery described below;
  its changed Core/Baycat sources are not published by this document update.
  The human explicitly excluded Native Client account/developer OAuth storage
  migration; do not keep that item as a blocker. Core Integration OAuth remains
  within Core credential ownership and reset isolation.
- Android process ownership, Direct Boot storage separation and reset were
  software-validated on the fixed 2026-12-04 source set: 418 JVM tests, 20 emulator
  instrumentation tests and 21 retained-state checkpoints. Core AAR 1.147.2/JNI8
  was published. These results do not qualify later complete source sets or
  physical Android PIN-protected cold boot, Keystore, Doze/OEM endurance or reset.
- Normal cloud EC/KMS credential cutover and both AWS/alimao deployments have
  completed evidence for 13 Spaces. The isolated T1 trust-refresh service is a
  separate source/deployment boundary; its actual live acceptance remains
  unverified in the reviewed records. No live infrastructure audit is implied.
- Production signed macOS Keychain acceptance, physical Android/ESP acceptance,
  complete addition at actual MTU 23/247, cross-platform PAKE/coexistence resource
  qualification and mobile backup budgets remain open. SRP is the currently
  selected Wave backend; remaining qualification does not authorize another
  algorithm change or a dual-backend fallback.

Evidence: workspace task records
`../.repo/tasks/space-es256-migration-1203/progress.json`,
`../.repo/tasks/android-aar-release-20261204/software-acceptance.json`, and
`../.repo/tasks/onboard-followup-review-20261206/synthesis.json` (paths relative
from the Foundation repository root). Their dated source sets remain distinct.

## Owners and active paths

Paths are relative to the named workspace repository. This is a source inventory,
not an inventory of secret values or a claim about deployed infrastructure.

| Owner / source | Current responsibility | Work / retained boundary |
| --- | --- | --- |
| Foundation `crates/host-auth/src/signatures.rs` | Host P-256 signatures and RFC 7638 IDs | Delegates encoding to `mhome-crypto`; keeps Host DTO adapter |
| Foundation `crates/host-auth/src/authority`, `core-api/src/host/auth.rs` | Host Cloud ES256 grant verification and EC directory | Verifier and Cloud/mobile EC sources implemented; Native custody and formal published-pin alignment remain open |
| Foundation `crates/onboard-api` | EC trust/control/authority contract 0.7.4 | Core/Wave client consume the published contract; complete BLE product attachment remains open |
| Foundation `crates/protocomm/src/{srp,server,sec2}.rs` | Host/Pod SRP provisioning | Fixed-width arithmetic, constant-time proof comparison, fallible RNG and owned-secret cleanup implemented; PAKE selection and target qualification remain open |
| Foundation `crates/ble-commission/src/hub/proof.rs` | First-Hub proof verification | P-256/SHA-256 first-Hub nonce/TLS proof verification; canonical SEC1/raw signature encodings and fingerprint binding tested |
| Foundation `crates/host-auth/src/storage_grants.rs` | Local capabilities | Retain HMAC and generation/expiry semantics |
| `meow-onboard/sdk/src/{trust,authority,control}.c` | One device operation engine and trust verification | ES256 implementation, published conformance corpus and LAN consumer exist; remaining product adapters and physical acceptance are separate |
| `meow-wave/sdk/crypto`, `docs/gatt-carrier.md` | Embedded TLS/PAKE and carrier resource limits | EC trust exchange measured at MTU 23/247; full addition and PAKE qualification remain open; retain independent SDK |
| Core `crates/wave-client` | Native Wave client handshake | Same selected profile and vectors; no second state machine |
| Core `src/server/commission_identity.rs`, `commission_handler.rs` | First-Hub identity/proof | ES256; verify received proof rather than re-sign-and-compare |
| Core `src/manager/hub/hub_identity_key_manager.rs` | Hub P-256 key and authenticating ID | RFC 7638 ID, coordinated with Onboard Plan and all verifiers |
| Core `src/manager/hub/hub_scope_token_key_manager.rs` | Space credential verification | New EC directory and key status, preserving offline semantics |
| Core `src/manager/hub/hub_node_auth_manager.rs` | Node proof and issuance retry | Exact first-proof evidence retained; Native Node now caches the first signed challenge, matching the ESP retry rule |
| Core `src/application/artifact/{upload,delivery}.rs` | Local artifact capabilities | Retain independent HMAC, expiry and authorization generation |
| Core `src/person/backup.rs` | Argon2id/AES-GCM backup | New authenticated format, bounded work and no old reader implemented; mobile resource qualification pending |
| Core `src/script/host/services/crypto.rs` | Script/vendor crypto helpers | Audit MD5 default; preserve required vendor protocols |
| Tiger `crates/onboard-trust/src/{crypto,aws,aws_admin,state}.rs` | Actual trust producer and KMS adapter | P-256/ES256 key parsing, signer status, admin bounds and vectors |
| Tiger `deploy/onboard/{key,authority}.yml` | KMS resources/policy | Separate EC resources and purpose-isolated rights; no live mutation implied |
| Lion runtime AWS/Aliyun KMS adapters | Platform sign/hash and envelope encryption | ECDSA DER/raw, RAW/DIGEST tests; reuse envelope protection |
| Lion service `ScopeSigningKeyManager` | Space signer, century-lived credentials, artifact grants | One coordinated EC + custody + artifact-purpose split + VERIFY_ONLY cutover |
| Lion shared `Es256`, Host/Onboard/OAuth services | Grant issuance and key directory/discovery | EC JWK, ES256 and metadata; legacy runtime RSA helper removed in the local Cloud delivery |
| Lion `AliyunAuthTokenService` | Already-ES256 account signer | Custody and rotation, not an RSA algorithm migration |
| Baycat Host provisioning identity / Client store | Device identifier and local credentials | Distinguish display fingerprint from authenticating key; custody and read errors |
| Native mobile Host/Hub crypto adapters | P-256 signatures, RNG and secure storage | RFC 7638, platform RNG, distinguish session recovery from durable identity failure |
| `meow-pod` identity/JWS/TLS adapters | ESP Client identity and transport | EC profile and real TLS 1.3 build/resource gate |
| Integration `sdk/node-core/src/commission_identity.rs` | Node local identity | ES256 source migration; never replace identity on arbitrary read failure |
| `meow-matter-esp/main/onboarding/challenge_identity.cpp`, `node/hub_trust.cpp` | MeowLink Node/Hub authentication | In scope; Matter's own protocol crypto remains unchanged |
| Integration/Runtime Catalog signatures | Minisign publisher/update artifacts | Retain standard Ed25519 toolchain; do not conflate with Node runtime identity |
| Cognito, Matter, APNs, WebRTC/DTLS, vendor integrations | External interoperability | Explicit exceptions, not legacy runtime fallbacks |

## Milestones and acceptance

| Milestone | Exit evidence | Current state |
| --- | --- | --- |
| M0 | Caller/key-purpose ledger, exact source set and platform budgets | Source ledger recorded; deployment/credential metadata and hardware qualification remain separate |
| M1 | Shared profile, language vectors, qualified PAKE | ES256 leaf/consumers implemented; selected SRP retained, cross-platform qualification remains open |
| M2 | Parser/encoding, RNG and durable-state regressions | Shared parser/encoding and EC consumers implemented; Node exact-proof retry, first-Hub proof, iOS RNG and Protocomm fixed-width SRP/fallible RNG regression-tested; remaining lifecycle/platform qualification is recorded below |
| M3A | Complete Onboard/Wave operation, including trust refresh, MTU 23/247 | LAN consumer path integrated; pure-BLE/BLE Wi-Fi adapters and full physical addition at both MTUs remain open |
| M3B/C | Host/Pod/Node/mobile identities, custody, rotation and offline availability | Native Host/Core consumers and Android software milestone delivered; desktop credential generation isolation is recorded below. OS/physical qualification and remaining platform adoption stay open; Native Client OAuth storage is excluded by the human |
| M4 | Full scheduling/coexistence/resource budgets | Pending; TLS 1.3 PSA is not made cooperative just by enabling restartable ECC |
| M5 | Argon2id resource and archive tamper tests | Core source locally delivered: 51 Person tests passed, 1 benchmark ignored in routine run; explicit M4 Max Argon2id benchmark 71–73 ms (64 MiB, t=3, p=4). Mobile resource gate pending |
| M6 | Full source/hardware/KMS/product acceptance and residual-path cleanup | Pending |

## Consumer work evidence, 2026-12-02

This dated progress record supplements the milestone gates above; a component
test or local delivery is not a deployed-product acceptance result.

### Native custody adapter milestone

`mhome-crypto` 0.4.0 adds opt-in `service-account` and `apple-keychain`
adapters behind the existing custody ports. Neither adapter is selected implicitly
by a consumer, and an OS error never falls back to file storage.

- Service-account custody passed 22 crypto/TLS/adapter checks on actual Linux
  in a disposable container and on macOS. It uses an already-existing private
  directory, fd-relative bounded records, atomic create/replace, zeroizing read
  buffers and explicit namespace reset. Tests cover concurrent independent
  writers/readers, restrictive umasks, corrupt records, unsafe links/permissions,
  interrupted cleanup and a reset spanning 1,200 entries. It reports software
  service-account protection, not encryption or hardware protection.
- Apple custody uses Data Protection Keychain generic-password uniqueness,
  explicit installation/access-group isolation, nonsynchronizing records and
  `AfterFirstUnlockThisDeviceOnly`. Its software signing handle exports no
  private key through the custody API. The caller-owned CF input buffer is
  zeroized after the final retain is released; OS-owned returned/internal
  buffers remain outside that guarantee. It reports OS protection, not Secure
  Enclave hardware protection.
- The final macOS all-feature suite passed 25 checks and Clippy; the iOS
  simulator target compiled. The default Foundation workspace passed 776 tests
  and the default crypto library passed its WebAssembly check. The expanded
  signed-profile probe covers overwrite, empty secrets, single-record deletion,
  multiple-record reset, kind/namespace isolation and restart/upgrade identity
  continuity. Only the expected unentitled rejection has run locally: positive
  signed-profile Keychain execution, all CRUD operations, lock/restart/upgrade
  and real iOS acceptance remain OPEN. In particular, qualification must confirm
  the no-interaction query option on each supported OS operation.
- Independent Gemini change reviews found and prompted the buffer/perms/reset
  fixes. These are leaf-library evidence only. Native Host/Client/Core consumer
  adoption, production entitlements/profiles, Windows signing adapters,
  complete BLE product attachment and the M4/M6 gates remain open.

### Core signing ownership milestone

The current Core source replaces Hub and Wave private keys in SQLite with public
metadata and references into an explicitly supplied signing store. A private
Core key-custody journal coordinates candidate/committed/deleting keys with
business transactions. Exclusive installation ownership precedes database
initialization; restart cleanup, failed commits, cancelled startup, in-flight OS
signing and shutdown retain that ownership until their work actually finishes.
No startup legacy-data conversion, silent key replacement or storage fallback
is added. Existing incompatible development databases require an explicit rebuild.

Native Linux uses the declared service-account store. macOS production selects
Data Protection Keychain; Dev/E2E select service-account storage explicitly.
Android injects the Java VM Keystore adapter. The iOS probe remains a disposable
fixture, not the production iOS storage owner. Wave TLS uses signer handles and
retains the actual TLS 1.3 certificate/key binding.

The macOS package carries the sole key owner in `bin/MeowCore.app`. The embedded
entrypoint is an exec-only launcher; the external service shell starts the same
bundled key owner. The production signer requires a matching Apple provisioning
profile, fixed Core identity and Keychain access group. Both package integrity
and installation/signature checks include the bundle. Local source tests do not
establish positive real-profile Keychain acceptance or unattended boot support.

Source delivery: Core `492cbf6b88578671c0878a13f849e60f1a23a8e7` and
Baycat `536bcd0fcdba27dde825a59f4e8c3167007b4289`. Core regression coverage passed
2,703 library tests (7 existing skips), both ownership lifecycle integration
tests, 28 journal tests (the separate umask child is invoked by its parent),
31 Wave unit/TLS tests and 30 Android host tests. Android arm64 and iOS probe
compilation passed. After the final upstream fixture rebase, all Core targets
compiled and 33 preflight plus 5 Hub/automation migration tests passed.

Native wrapper coverage passed 69 embedded and 88 external Core service tests,
137 runtime-manager tests plus the targeted 4 signature checks, and 4 archive
verifier tests. Node packaging/integrity/profile checks passed, including actual
macOS certificate/entitlement extraction, resource-signature tampering and a
PATH-invoked launcher. The production verifier rejects missing profiles, wrong
signer certificates, extra/wildcard entitlements and a key-owning sidecar shell.
Gemini independently reviewed the runtime and packaging changes; its concrete
findings were fixed and regression-tested. No eligible production provisioning
profile was available on this Mac, so positive production Keychain acceptance
remains unqualified. These checks neither create a profile nor use a live key.

Remaining M3C source work includes Host-owned TLS signing for dependent services,
Host and Client/device credentials, protected refresh-token storage and
unsupported platform adapters. These are separate from the completed leaf-library
publication. The full Onboard MTU 23/247, PAKE comparison, physical OS/ESP and live
KMS/IAM gates remain open. No runtime database, live key, Apple account or firmware
is reset by this milestone.

### Restricted Host TLS signing broker preparation

Host Auth 1.21.0 adds `tls-broker` for Linux, Android and macOS. The sole Host
key owner can supply a signing handle; child listeners receive a public
certificate and a TLS-server-only remote key. The private same-user Unix
transport accepts only a TLS 1.3 transcript hash and constructs the server
CertificateVerify context itself. It has no arbitrary-message, application-JWS,
certificate-issuance or TLS-client signing command. Child listeners verify the
returned signature against the expected Host public key.

Socket ownership, peer identity, 128 pending peers, eight signing workers and
five-second network deadlines are enforced. Blocking OS calls retain their
signer, admission slot and socket lease until they return; shutdown drains the
tracked closures including capture destruction. Cancellation does not release
ownership early. Saturated Unix connect queues fail without replay, transient
accept failures recover with bounded backoff, and an exclusive owner can recover
a crashed listener in its private directory.

The macOS all-feature Host suite passes 81 checks; its separate ignored SIGPIPE
child is actually executed by its parent. Coverage includes real TLS 1.3, both
transcript sizes, wrong keys/purposes, malformed frames, unsafe files, stale
socket recovery, backlog saturation, expired queued work, cancellation and slow
signer destruction. Clippy and Android API 29 arm64 compilation pass. The BLE
consumer regression passes 133 checks. Linux/Android runtime and actual OS-key
product acceptance remain open. Independent Gemini review prompted corrections
to admission, listener errors and shutdown lifetime.

This is a shared-library milestone only. Host Authority still persists its
current private identity and child product services still load the existing
private PEM. The coordinated Authority/store/child-service cutover must supply
and retain the installation key-owner lease separately; this socket lease is
not a substitute. No current product boundary is claimed migrated by enabling
this feature, and no live key or runtime database is changed.

### Host discovery identifier cleanup

Baycat source `4a3aace2c900edf4b91505bba82065f9f8b5f688` removes the redundant
bootstrap private key, which had only supplied a public discovery fingerprint.
The fingerprint and short discovery ID now derive from the existing Host P-256
public key. These hints remain distinct from the RFC 7638 key ID, authenticating
proof and stable product/Host ID. Restart and Wi-Fi changes retain the same hints;
an explicit Host identity reset changes them. No legacy-key reader or automatic
data deletion is introduced.

Verification passed 53 provisioning tests, 4 product-reset tests and 20 rebuild
inventory fixture tests. Gemini independently reviewed the identity and claim
consumers with no remaining blockers. Host 1.8.2 records the change. This is local
software verification, not physical BLE acceptance or completion of Host key
custody and the child-service signing broker.

### Host handshake scheduling preparation

`mhome-host-auth` 1.19.7 isolates synchronous TLS signing from the async executor.
Each listener bounds blocking handshake workers independently, reads ClientHello
asynchronously, and retains the worker permit/signing handle until an in-progress
OS call returns. Cancellation and expired queued jobs cannot admit a connection.
The existing five-second network deadline and TLS protocol policy are preserved.

Software verification passed 66 Host authentication tests, the minimal
`tls-server` feature build, and 133 dependent BLE commissioning tests. Real TLS
tests cover current-thread runtime progress, blocked signing, cancellation,
silent peers, expired blocking-pool jobs and the existing TLS 1.2 path.
Gemini independently reviewed the patch and found no new blocking defect; explicit
Tokio macro features and TLS 1.2 regression coverage address its small observations.

This is preparation for Host custody, not its completion. Whole-owner drain/reset,
the restricted child-service signing broker, OS key ownership and removal of
private-key exports remain pending. The user subsequently approved Android 10
(API 29) as the minimum supported Android OS. The Client migration below uses
the system TLS provider; this scheduling preparation itself does not restrict
the server protocol.

### Android and Matter Node TLS 1.3 consumers

`mhome-host-auth` 1.20.0 now restricts both `PeerPin::config` and the Host server
configuration to TLS 1.3. The required TLS 1.2 verifier trait entry rejects the
protocol instead of providing a fallback. Real handshake regressions cover
rejection in both directions and successful TLS 1.3 application exchange.
`mhome-ble-commission` 0.19.8 consumes the updated Host transport.
Verification passed 67 Host tests, 133 BLE commissioning tests and the minimal
`tls-server` build. Gemini independently reviewed the protocol cutover; its
error-classification observation is covered and TLS 1.2 support is requested
only by the rejected-peer test dependency.

Android source `357a6e77` now requires API 29, and its pinned Host/Node connection builder permits
only TLS 1.3 through the system provider. Public HTTPS retains its own policy;
no bundled provider or TLS 1.2 fallback is added. The Card acceptance fixture
reads the same minimum-SDK configuration. Android product version 0.8.0 records
the changed installation requirement.

Eight JVM tests compiled the actual production Kotlin with its existing library
versions and passed: Host proof/encoding regressions, real TLS 1.3 communication,
TLS 1.2 rejection, wrong-key rejection before HTTP data, bootstrap identity
confirmation and mutation authorization boundaries. This is JDK software
evidence, not qualification of Android's on-device TLS provider. Physical
Android acceptance remains part of M6.

Android follow-up `04d31b5409bfbb241f63154a0664f440c06b60f3` applies the same
authenticated loopback transport to the Camera advertiser. It loads the Host
certificate lazily, retries missing/corrupt identity, and closes its owned HTTP
resources on stop. Local certificate errors have an explicit Java-compatible
IOException boundary. Thirteen JVM tests passed, including the actual advertiser
callbacks with mocked Android scheduling/mDNS, missing-to-corrupt-to-ready
identity recovery, and the real TLS regressions. The isolated compilation uses
the unrelated Camera Host owner's verified endpoint constants; it is not a full
APK or physical-device qualification. Gemini's independent follow-up found no
remaining blockers. Android 0.8.1 records this source fix.

iOS source `c0b1b653c6f4dae59d675f13e91d23e716e91f15` restricts every pinned Host
transport to TLS 1.3: Network.framework HTTP, commissioning identity validation,
URLSession HTTP and WebSocket. Caller-owned URLSession configuration is copied
before applying the local transport policy. Public HTTPS/WSS is unaffected.
The actual Swift transport, commissioning and WebSocket test suites passed on
macOS, including TLS 1.3 data exchange, TLS 1.2 refusal, identity failures and
WebSocket ping/pong behavior. Gemini independently reviewed the final changes.
The iOS App version is 1.4/build 2; physical iOS and complete App qualification
remain M6 gates.

Matter Node source `8508fbc7cebfc0bcb3405c90de722593e9a86bae` enables
certificate-authenticated TLS 1.3 in the ESP32-C5 build and restricts only the
pinned MeowLink LAN connection to that protocol. Matter's DTLS and public HTTPS
remain separate. The custom pin verifier supplies the required empty CA-chain
object without trusting a CA; build guards reject dynamic freeing of that
shared object and a TLS configuration lacking ephemeral key exchange.

All five host test suites passed under AddressSanitizer/UndefinedBehaviorSanitizer,
including actual bidirectional TLS 1.3 exchange and rejection of TLS 1.2 and an
incorrect Host key. Eight release-contract tests passed. The final committed
source also built for ESP32-C5 with ESP-IDF 5.5.6 (`psram_ble`, test mode); these
checks do not claim physical C5 acceptance. Gemini independently reviewed the
transport changes, and its configuration/test observations were addressed.

### Android signing adapter milestone

`mhome-crypto` 0.5.0 adds an explicit Android Keystore signing adapter. JNI transfers
public keys and signing inputs/results only; the Android private key remains a
provider handle. Installation/namespace/name separation, fixed-length aliases,
non-overwriting creation and stable-inode locks preserve identity. Reset proceeds
in bounded batches, including corrupt entries; unavailable storage does not
create or replace keys. Permanent invalidation and transient provider failures
are distinct, without treating every `InvalidKeyException` as permanent.

The private `tests/android-keystore` workspace compiles the actual adapter source
on macOS/Linux with a JCA fixture; its Java dependencies do not enter the public
SDK. Tests cover concurrent creators/signers, exportable/wrong/null entries,
exception cleanup, restart continuity, 128-byte references, more than 4,096 reset
entries, installation isolation, restrictive umask and replaced/unsafe locks.
Android target compilation and host tests are software evidence only. Production
consumer injection and physical Android/ART, boot/lock, restart/upgrade and
hardware qualification remain OPEN. No live credential reset is performed.

The existing crypto 0.3.0 release succeeded. A subsequent Core release exposed
a dependency reconciler bug: Cargo shorthand string pins were omitted while
inline-table pins advanced. The workspace utility now handles both forms, with
75 dependency tests and 14 publication-fix tests passing. The failed Core
1.138.0 tag is retained as evidence; 1.138.1 is the new repair version. Neither
this fix nor a new publication run proves completion of the remaining gates.

### Delivered consumer sources and measured limits

- Lion Runtime `59dec5f08721f151412e3c0dbb5b9219cffb3ba6`, Service
  `1e50acaffaf1bcd640e5a61afe7532aea0276947` and parent
  `57f6138632d59793c3883cbb14eca4748cb1b22b` are locally delivered. Full Java
  regressions passed after the Runtime rebase: 3,275 Runtime tests and 12,058
  Service tests, with 4 and 41 existing skips respectively. Parent class/resource
  and executable-JAR tests also passed. The parent rebase retained exactly the
  tested tree. These changes include strict EC parsing, purpose-isolated signing,
  context-bound encrypted Space keys, verify-only overlap, short-lived artifact
  signatures, cancellation-safe refresh ordering and consistent directory reads.
  Infrastructure source/preflight checks do not provision or qualify live KMS.
- Actual ESP32-S3 GATT measurements at negotiated MTU 247 and 23 accepted the
  one-key and maximum eight-key EC snapshots. At MTU 23 these took 4.74 and 12.03
  seconds. Bounded write backpressure and the measured 30-second exchange ceiling
  retain signed expiry and whole-RTT accounting. The ephemeral signer fixture
  excludes production Cloud latency and does not complete product addition or
  Client-to-Hub handoff. Original Flash was restored and verified.
- `mhome-crypto` 0.3.0 supplies platform custody ports and an optional rcgen/rustls
  signing-handle bridge. Its real TLS 1.3 test performs certificate signing and
  CertificateVerify without exporting the private key; its default library also
  passes the WebAssembly check. This is shared infrastructure, not a claim that
  Native consumers have adopted OS custody. Software service-account storage
  remains an explicit headless profile; it is not represented as hardware-backed
  or encrypted storage. Platform installation and reset policy stay outside the
  leaf library.
- The custody ports are locally delivered as `7c012d1a8f013f0e1257da58d3a2a48e31975551`,
  preserving the independently added Node lifecycle contract. The rebased source
  passed 606 Foundation tests and the default WebAssembly build. Consumer adapters
  still require implementation; publishing the interfaces does not close M3C.
- Core `ae1583c76ed79913695c6a4269dd10afbab7d281` passed 2,697 library tests
  (7 existing ignores) and 30 Android-wrapper tests. Native
  `65b016429a13dca406ae67695c0bdfa479f122e3` passed the 258 Host/authentication
  and 222 Client checks. Both are locally delivered. The Core change also repairs
  provider-triggered composite refresh by resolving its parent before planning;
  the Android webhook fixture now explicitly enables its HTTP ingress.
- Tiger `c0ef2299b66f72dd4ff0e60ec3b81aa6777b6c7f` is locally delivered. Root
  tests (114 passed, 2 existing ignores), the real Script builder, Node tests,
  trust tests and Clippy passed. The additional ignored trust transaction test
  passed against owned, disposable DynamoDB Local. No live KMS/IAM deployment
  or privilege acceptance is implied.
- Mobile `3c7be6725a2a571a65ec523a81ab23c25f3d9a1e` is locally delivered.
  Its 43 targeted JVM tests, 11 Rust binding tests and Swift protocol tests passed;
  Android cross-compilation also passed. Keystore fault tests use real JCA
  encryption with a fixture key provider, not physical Android Keystore hardware.
  Native Node SDK `2c0d08e70c11d4c3b4774baeaf5fdf239791a350` is locally delivered
  with 363 Node tests and the Plugin SDK suite passing.
- Onboard SDK `633257d86defb8a90a550f602de87f6f20be23e3` and Wave
  `1fa12ce94cc1801bcb361b84f9ff36da748787b7` are locally delivered. The common
  engine's 14 sanitizer suites and the Wave native smoke checks passed. These
  commits include the bounded 30-second exchange and EC radio evidence above.
- ESP Pod `3b55058c50f65cc42815872b82092718de7b3b42` is locally delivered with
  32 host suites passing, including actual TLS 1.3 pin/downgrade tests and the
  separate camera DTLS suite. S3 and supported 32 MiB C5 production builds passed.
  The C5 source now declares 4 MiB OTA slots because the TLS 1.3 image exceeds the
  old 2 MiB slots; no installed partition table or NVS was changed. Matter Node
  `66181156df1d7a8142e2333e723f5ab84e45204c` passed four host sanitizer programs
  and its C5 PSRAM/BLE build with a disposable test publisher. Neither compilation
  establishes physical Pod/Matter acceptance.
- Complete pure-BLE product attachment, PAKE platform qualification, Native
  store adapters and all M6 deployment/hardware gates remain open. The consumer
  commits above are source delivery evidence, not a declaration of a fully
  accepted or deployed cryptography cutover.

Coupled changes: Onboard Plan Hub key ID and actual Hub identity must switch
together. M3A includes any freshness/carrier fix necessary to pass its MTU 23
full-operation gate. Space signer algorithm, key schema/custody, short-lived
artifact purpose and normal VERIFY_ONLY rotation form one maintenance cutover.

Existing ESP32-S3 PAKE measurements compare different password processing and
hardware acceleration profiles; they do not establish a universal winner. The
2026-12-01 S3 remeasurement passed both PAKEs and negative transcript tests;
original Flash was restored and verified. Its 20-byte writes still negotiated
MTU 247, so they are not an actual MTU 23 full-operation result. Wider supported-
target evidence remains pending; no global PAKE winner is frozen by this milestone.

Protocomm 0.3.0 keeps the ESP-IDF Security 2 wire format. Its 2026-12-02 local
regression covers the independent ESP-IDF vectors, every proof-byte mutation,
invalid peer values, failed/partially written entropy, bounded salt sampling,
failure after proof verification, and a fresh handshake after failure. The BLE
commissioning suite exercises its real client/responder paths. Fixed-width
exponentiation and wipe-on-drop owners do not establish whole-handshake
constant-time execution or complete erasure of library/compiler scratch. The
general-purpose BigUint implementation and infallible RNG APIs are removed from
this crate; no alternate implementation is retained.

Host cloud authorization source now uses the shared ES256 verifier and an EC
directory with RFC 7638 IDs. Normal verify-only overlap, disabled-key rejection,
offline verification of unexpired known-key tokens, strict claim types and
exact-evidence claim retries are regression-tested. This preserves the existing
claim/ACL policy; it does not update Cloud issuers, mobile adapters or live trust
caches. Those consumers remain a coordinated publication/implementation gate.

Test records must name exact source commits and distinguish Rust/Node software
interop, firmware compilation, actual radio measurements and real KMS/IAM. A
successful parser/unit test does not close a device or production gate.

Identity protocol preparation (2026-12-02): Core API 1.83.0 declares ES256 as the
sole Node challenge algorithm; BLE commissioning 0.19.0 verifies P-256 first-Hub
proofs and RFC 7638 Hub/Host IDs. The owned Foundation test source also includes
Host Auth 1.19.1, App Facade 1.179.2 and OS Permissions 1.5.12 for exact dependency
alignment. Consumer source cutover and physical radio/KMS acceptance remain
separate; publishing these contracts alone does not establish product readiness.

Host TLS handle entrypoints (2026-12-03): the still-unpublished Host Auth 1.21.0
preparation now includes `certificate_with_signer` and
`server_config_with_signing_key`. The first creates only a public certificate;
the second accepts the direct platform TLS adapter or restricted broker handle,
checks the public key against the certificate, and enforces TLS 1.3. Host-specific
tests perform real pinned handshakes through both handles, reject missing or
mismatched certificates, and preserve a signing-store failure without replacing
the identity. The broker handshake also exercises an IP address without SNI.
Product Authority persistence, installation-owner drain/reset and Core/Node
private-file consumer replacement remain pending. These entrypoints make that
cutover possible; they do not claim that product private-key exports are removed.

Authority custody source preparation (2026-12-03): Host Auth 2.0 removes private
key creation, JSON persistence and PEM export from Authority. Its caller supplies
a signing handle and explicitly selects new-state initialization or existing-state
open. Reopen requires matching public key/Host/environment/product metadata;
absent, corrupt or old state is not replaced. Claim, administrator and Preview
proofs use the handle; synchronous platform work runs off the async executor.
Cancelled signing and ACL writes retain the handle through their actual completion.
The product must supply a handle retaining its exclusive installation lease and
coordinate key creation, restart recovery, shutdown and reset. Native consumers
still use the previous published API until that coordinated source cutover.
This breaking Rust API is prepared as 2.0.0, without an old-state reader; publishing
that major version requires its own frozen version approval. It is not part of
the already captured Host Auth 1.21.0 publication run.

Authority verification at `ea366eb` passes 89 Host checks (the separate ignored
SIGPIPE helper is exercised by its parent), all-feature/all-target Clippy and
Android API 29 arm64 compilation with `authority,tls-broker`. The earlier
Authority snapshot `0cc09ce` also passes 133 BLE consumer checks; the later fix
only changes the Authority cache's ownership/refresh serialization. The 20 Dev
rebuild inventory fixtures pass; the same non-SQLite Host identity path remains
outside that database-only rebuild inventory. No real data is erased.

The cancellation regression includes a real HTTP key-directory response blocked
at the atomic cache writer. Cancelling its caller retains both the installation
handle and refresh serialization until durable and in-memory publication finish.
This is software evidence for the shared Authority. Product OS stores, installation
recovery journals, full shutdown/reset and production Keychain acceptance remain
consumer work, not conclusions from these tests.

## Shared Host installation owner, 2026-12-03

Host Auth 2.0.0 was published and registry/tag-CI verified in run
`20261203T020525Z-23u1uk05`. The 2.1.0 source adds optional Unix
`installation::HostIdentity` so native desktop and Android consumers can share
one initialization/lease/reset implementation. Products explicitly select an OS
store. Missing committed keys and damaged journals are not recreated; interrupted
initialization retains the original key. Signing handles keep ownership until
their OS work completes. The public certificate and TLS broker never export a key.

Validation: 96 Host Auth tests passed (the SIGPIPE child fixture is run by its parent test),
133 BLE commissioning tests passed, all-feature/all-target Clippy passed with
warnings denied, and ARM64 Android API 29 compilation passed. Publication now
checks Host Auth optional features. These checks do not establish production
Keychain/Keystore acceptance. Native Node adopted the Host broker in Integration
`447b7357`; desktop ownership adoption and Android product wiring remain separate
consumer work. Whole-product reset must also delete each component's OS-owned
credentials before its durable reset marker is cleared; Host-only cleanup is
not evidence that Core/Client reset is complete.

### Public Host snapshot and platform boundary correction

Host Auth 2.1.0 and BLE Commissioning 0.19.13 were published and registry/CI
verified by run `20261203T032727Z-arel9zui`. The follow-up 2.1.1 / 0.19.14 source
corrects the existing child identity validator to consume the public Host ID and
key ID, reject the retired private-key state, and require no private-key file.
The helper now uses the same secure snapshot reader as other Host state reads.
The installation owner is available on Linux/macOS/Android, not iOS; iOS retains
Client/TLS operations without a native Host product entrypoint.

Software validation passed 96 all-feature Host tests (the ignored SIGPIPE helper
is invoked by its parent), 32 TLS-feature tests, 133 BLE tests, all-feature
Clippy with warnings denied, and an all-feature iOS simulator compile. Android
consumer work separately passed 12 Rust and 71 JVM tests, native ARM64 API 29
build/bindings, and an iOS Client compile; Android Core's real-broker suite passed
31 tests and ARM64 compilation. These consumers are still in local delivery.
Production Keychain/Keystore acceptance and whole-product Core credential reset
remain open. No live installation credentials were reset.

### Installation-scoped credential reset port, 2026-12-03

Crypto 0.6.0 adds `InstallationReset` separately from runtime signing/secret
access. Apple deletion uses the exact installation attribute and signed access
group; Android P-256 aliases identify the installation independently of their
purpose; service-account cleanup removes credential files and interrupted writes
while preserving stable locks and unrelated files. No business database or secret
decoding is needed to clear orphaned/corrupt credentials. These are clean
development storage layouts, without a legacy reader or automatic conversion.

The product owner must still persist reset intent, stop/drain users, hold its
stable lease through credential AND product-data deletion, and leave failures
pending for retry. This library delivery does not close the Core factory-reset
consumer gap or authorize resetting any real installation.

Verification: 629 Foundation tests passed (the isolated signal child is invoked
by its parent); crypto all-target Clippy passed with warnings denied; the actual
Android adapter passed the JVM fixture including cross-installation isolation,
unknown purposes, corrupt keys and bounded multi-batch deletion. ARM64 Android
and iOS simulator compile checks passed. Apple query-policy tests are not positive
production Keychain qualification. Desktop/Android native consumer deliveries
above passed 260 Host, 19 Host-auth, 69 Core-service, 12 mobile Rust, 71 JVM and
31 Android Core tests plus their platform checks; full reset attachment remains
next. No live credentials, database or firmware were erased.

## Desktop credential generation policy, 2026-12-06

The approved reset boundary permits orphaned OS credential records. It does not
promise secure erasure or third-party token revocation. No dedicated cleanup
executable is added and Host receives no Core Keychain entitlement.

- Core owns a private `security/core-owner/generation.json` record and stable
  `core-writer.lock` outside deleted business data. The record is not in cloud
  synchronization or business backup imports. It contains only format version,
  environment and a random local generation, never credentials.
- Both desktop Core startup variants use the same Core-owned backend selection.
  macOS production's Keychain installation namespace includes canonical workdir,
  environment and generation. Explicit service-account storage uses a generation
  subdirectory. Routine startup/upgrade and uninstall preserving local data retain
  the generation; a business-database-only rebuild retains it too.
- Host records one target generation in its existing durable factory-reset
  request. After service containment has stopped, reset holds Core's stable lease
  across exact default/custom database cleanup and generation commit. Failures
  retain the reset marker and target for retry. Core refuses normal startup while
  that marker exists and validates its prepared generation after acquiring its
  runtime lease, before database initialization. Restored Connection references
  cannot select an older batch, even if its OS records still exist.
- Full uninstall with local-data purge fences the previous generation before
  destructive deletion and retains the same lease through cleanup. This path has
  no durable Host reset worker: interruption requires retrying purge, rather than
  reusing old credentials. Uninstall preserving data does not rotate the batch.
- Only an empty first installation may initialize missing metadata. An existing
  installation with missing/corrupt metadata requires explicit local reset or
  recovery; there is no old-layout reader, silent conversion, database deletion
  or automatic replacement of an existing identity. Existing development data
  must be handled explicitly before adopting this source cutover.
- Android retains its existing process/Keystore cleanup boundary. This desktop
  policy does not introduce another onboarding state machine or change Cloud
  authorization, product roles, algorithms or user-facing permission prompts.

Software evidence uses Core `2d204a281edfcfe38c74ff811674e7dbd6596908`,
Baycat `de4b6cdd088e16a67681c9be159d87d9e47f818e`, and the Core-declared Agent
`462ad32fa3028c775cec16df1dbacdd87d22209d`. The task's
`../.repo/tasks/credential-generation-20261206/merged-test-inputs.json` and test
logs retain the source set and results: 37 custody tests (plus isolated child
fixtures), strict custody Clippy, 3 actual Core runtime lifecycle tests, 263 Host,
140 runtime-manager and 91 external Core-service tests, 16 component source/graph
tests and 20 database-rebuild fixture checks. Post-rebase checks also cover the
preserved Room creation batch scenario and 3 Room CLI tests. Embedded/external compilation is
checked separately in the task results. Core Integration OAuth namespace
isolation is covered with real persistent local backing and restored references;
this is not positive production Keychain acceptance. No actual user's database,
OS credentials, device or cloud authorization was modified. The source versions
are Core 1.155.0, Host 1.9.8, Client 1.52.1 and Core Service 1.11.8; publication
and formal downstream source-pin/fingerprint alignment remain a separate run.
