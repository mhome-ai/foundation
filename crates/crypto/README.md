# mhome-crypto

The shared Rust implementation of the [ES256 encoding profile](contract/profile.md).
It owns bounded encodings, signature conversion and RFC 7638 key IDs. It uses
RustCrypto primitives; it does not implement a cryptographic algorithm.

Host authentication consumes this crate through its existing DTO adapter. The
Cloud, Onboard and other runtime consumers are being migrated as coordinated
source sets; adding this crate does not mean those consumers already use ES256.
See the [migration ledger](../../docs/crypto-convergence.md).

This is a leaf library: no listeners, database, KMS client, account policy,
trusted-key directory, credential lifecycle or onboarding state machine.
`verify_jws` verifies the signature, key ID and explicit message purpose. The
caller must still validate issuer, audience, target, nonce, time, revocation and
operation authority. `inspect_unverified_payload` and `inspect_unverified_key_id`
are explicitly unauthenticated. The latter checks the fixed profile and expected
purpose before returning a directory-selection hint; only `verify_jws` against a
trusted key authenticates the signed message.

`custody` defines platform-owned `P256Signer`, `P256KeyStore` and `SecretStore`
ports, bounded purpose-scoped references and distinct missing/unavailable/corrupt
errors. It does not choose or initialize a store. A handle reports the protection
actually supplied: ephemeral, service-account access controls, operating-system
protection or qualified hardware. Software files are not described as hardware
protection or encrypted storage. There is no automatic backend fallback.

The optional `service-account` adapter supplies explicit software custody for
Linux/headless/container installations (also testable on macOS). The product
owner supplies an existing persistent 0700 directory owned by the effective
service account. Opening a store never creates or repairs it. Keys and opaque
secrets use separate namespaces, private 0600 files, bounded names, atomic
replacement and durable no-replace key creation. All entry access uses the opened
directory handle and refuses symlinks, extra hard links and non-regular files.
Missing, unreadable and malformed records remain distinct. Explicit namespace
reset requires stopped writers and includes interrupted writes; it never collects
keys merely because a database record is missing.

This backend deliberately reports `ServiceAccount`, including on macOS. It does
not provide encryption, hardware protection or protection against the same
account, root or offline volume access. Windows adapters, installation selection and product consumer migration
are separate work.
Never choose this backend after an OS store error. The default crate keeps
this filesystem adapter and its OS RNG dependencies disabled.

The optional `apple-keychain` adapter targets Apple's Data Protection Keychain
exclusively. Its stable installation ID and exact signed access group are supplied
by the product owner. Generic-password uniqueness provides atomic key creation;
software signing keys load from OS-protected PKCS#8 records and expose only the
signer interface. Protection is `OperatingSystem`, not Secure Enclave `Hardware`.
Records use `AfterFirstUnlockThisDeviceOnly`, disable synchronization and disallow
interactive authentication. A missing profile, locked keychain or service error
never creates a replacement identity or selects file storage.

On macOS, the credential-owning executable must have the required entitlements
and provisioning profile in its app-like bundle, and run in a user login context.
The `apple_custody_probe` example accepts explicit `create`, `check` and `reset`
operations for a test installation/access group so packaging qualification can
verify persistence across process restarts and software upgrades. Its ordinary
unentitled Cargo invocation must fail. Successful compilation and query-policy
tests do not establish real Keychain, locked-session or deployed app acceptance.

The optional Android-only `android-keystore` adapter uses Android Keystore
P-256 signing keys (API 23+). The owner supplies its Java VM, a stable installation
ID and one existing private 0700 lock directory shared by every process using
that installation. A stable 0600 lock serializes alias creation/reset; replaced
or unsafe locks are refused. Alias length is fixed and namespace resets make
bounded progress. Signing returns raw ES256 signatures through JNI without
exporting the private key. Keys do not require interactive authentication.
Protection is `OperatingSystem`; no TEE/StrongBox qualification is inferred.
Temporary provider failures remain unavailable, explicit permanent invalidation
is corrupt, and neither causes identity replacement or file-store fallback.

The isolated, unpublished `tests/android-keystore` workspace compiles this same
adapter source against a JVM fixture with real JCA signatures. Its JDK dependency
is absent from ordinary SDK builds/tests and public archives. It checks concurrent
creation/signing, reset, failures and lock safety; it is not an Android emulator.
Real ART/Keystore execution, locked/reboot state, app restart/upgrade and device
hardware qualification remain separate acceptance gates.

`InstallationReset` is a separate trusted-owner capability, not part of ordinary
key or secret access. It clears this installation's credentials across namespaces,
including corrupt/orphaned values, without reading a business database. It never
deletes another installation, an OS access group, or the adapter's stable locks.
The owner must stop/drain signers, hold a stable lease through credential and data
cleanup, and keep a durable reset intent until every step succeeds. A partial or
unavailable-store result leaves reset pending; idempotent retry completes it.

Apple records carry an exact installation attribute within their signed access
group. Android P-256 aliases have separate installation and namespace prefixes
(205 ASCII bytes including a maximum-length credential name). These development
storage layouts replace the earlier layouts without a legacy reader or automatic
conversion. Query-policy/JVM tests do not replace real OS-store qualification.

`sign_jws_with` uses the signing handle directly. The optional `tls` feature
provides the same handle to rcgen and rustls without exporting private key bytes.
Certificate names/usages, trust policy, lifecycle and platform adapters remain
with their product owner. The default library has no TLS or OS dependency and
retains its WebAssembly encoding/verification use. The real TLS 1.3 regression
checks certificate signing and CertificateVerify through one private test handle;
it does not establish OS key-store availability or deployed consumer adoption.

`fixtures/es256.json` contains a fictional Node/OpenSSL signature and a public
JWK. `tests/profile.rs` exercises it and signed negative inputs. For bidirectional
interop, run the `conformance` example and pass its JSON output to
`node crates/crypto/tests/interop.mjs <output.json>`. Every test key is fictional.
The example never reads production keys or creates a persistent identity.

The crate is versioned and published before `mhome-host-auth`. Its initial
consumers have no old-algorithm reader or negotiation fallback.
