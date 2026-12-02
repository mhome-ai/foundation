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
