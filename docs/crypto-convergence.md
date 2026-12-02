# Cryptography convergence ledger

Implementation baseline: independently reviewed plan, 2026-12-01. Development
cutover has no compatibility reader, dual writes or algorithm fallback. Existing
real credentials/backups are not deleted by a source change. Publication,
infrastructure mutation and hardware acceptance are distinct gates.

## Owners and active paths

Paths are relative to the named workspace repository. This is a source inventory,
not an inventory of secret values or a claim about deployed infrastructure.

| Owner / source | Current responsibility | Work / retained boundary |
| --- | --- | --- |
| Foundation `crates/host-auth/src/signatures.rs` | Host P-256 signatures and RFC 7638 IDs | Delegates encoding to `mhome-crypto`; keeps Host DTO adapter |
| Foundation `crates/host-auth/src/authority`, `core-api/src/host/auth.rs` | Host Cloud ES256 grant verification and EC directory | Shared verifier and strict cached-directory validation prepared; Cloud/mobile producers/consumers must cut over together |
| Foundation `crates/onboard-api` | EC trust/control/authority contract 0.7.1 | Types, limits, schemas and vectors prepared; coordinated consumer cutover remains pending |
| Foundation `crates/protocomm/src/{srp,server,sec2}.rs` | Host/Pod SRP provisioning | Fixed-width arithmetic, constant-time proof comparison, fallible RNG and owned-secret cleanup implemented; PAKE selection and target qualification remain open |
| Foundation `crates/ble-commission/src/hub/proof.rs` | First-Hub proof verification | P-256/SHA-256 first-Hub nonce/TLS proof verification; canonical SEC1/raw signature encodings and fingerprint binding tested |
| Foundation `crates/host-auth/src/storage_grants.rs` | Local capabilities | Retain HMAC and generation/expiry semantics |
| `meow-onboard/sdk/src/{trust,authority,control}.c` | One device operation engine and trust verification | ES256 source and independent vectors locally delivered; registry CI pin/consumer cutover awaits published Onboard 0.7.x |
| `meow-wave/sdk/crypto`, `docs/gatt-carrier.md` | Embedded TLS/PAKE and carrier resource limits | Qualify PAKE; full EC operation at MTU 23 and 247; retain independent SDK |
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
| Lion `RsaSigningKeys`, Host/Onboard/OAuth services | Grant issuance and key directory/discovery | EC JWK, ES256 and metadata; verify all consumers |
| Lion `AliyunAuthTokenService` | Already-ES256 account signer | Custody and rotation, not an RSA algorithm migration |
| Baycat Host provisioning identity / Client store | Device identifier and local credentials | Distinguish display fingerprint from authenticating key; custody and read errors |
| Native mobile Host/Hub crypto adapters | P-256 signatures, RNG and secure storage | RFC 7638, platform RNG, distinguish session recovery from durable identity failure |
| `meow-pod` identity/JWS/TLS adapters | ESP Client identity and transport | EC profile and real TLS 1.3 build/resource gate |
| Integration `sdk/node-core/src/commission_identity.rs` | Node local Ed25519 identity | ES256 migration; never replace identity on arbitrary read failure |
| `meow-matter-esp/main/onboarding/challenge_identity.cpp`, `node/hub_trust.cpp` | MeowLink Node/Hub authentication | In scope; Matter's own protocol crypto remains unchanged |
| Integration/Runtime Catalog signatures | Minisign publisher/update artifacts | Retain standard Ed25519 toolchain; do not conflate with Node runtime identity |
| Cognito, Matter, APNs, WebRTC/DTLS, vendor integrations | External interoperability | Explicit exceptions, not legacy runtime fallbacks |

## Milestones and acceptance

| Milestone | Exit evidence | Current state |
| --- | --- | --- |
| M0 | Caller/key-purpose ledger, exact source set and platform budgets | Source ledger recorded; deployment/credential metadata and hardware qualification remain separate |
| M1 | Shared profile, language vectors, qualified SRP/SPAKE choice | ES256 leaf and Host adapter implemented here; PAKE comparison gate open |
| M2 | Parser/encoding, RNG and durable-state regressions | Shared parser/encoding, fail-closed Node identity, exact-proof retry, iOS RNG, and received first-Hub proof fixes locally delivered; Protocomm fixed-width SRP, fallible RNG and cleanup regression-tested; other consumers pending |
| M3A | Complete Onboard/Wave operation, including trust refresh, MTU 23/247 | Pending coordinated consumer cutover |
| M3B/C | Host/Pod/Node/mobile identities, custody, rotation and offline availability | Pending; do not ship incompatible partial credential/key-ID switches |
| M4 | Full scheduling/coexistence/resource budgets | Pending; TLS 1.3 PSA is not made cooperative just by enabling restartable ECC |
| M5 | Argon2id resource and archive tamper tests | Core source locally delivered: 51 Person tests passed, 1 benchmark ignored in routine run; explicit M4 Max Argon2id benchmark 71–73 ms (64 MiB, t=3, p=4). Mobile resource gate pending |
| M6 | Full source/hardware/KMS/product acceptance and residual-path cleanup | Pending |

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
