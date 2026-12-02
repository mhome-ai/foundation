# mhome-crypto

The shared Rust implementation of the [ES256 encoding profile](contract/profile.md).
It owns bounded encodings, signature conversion and RFC 7638 key IDs. It uses
RustCrypto primitives; it does not implement a cryptographic algorithm.

Host authentication consumes this crate through its existing DTO adapter. The
Cloud, Onboard and other runtime consumers are being migrated as coordinated
source sets; adding this crate does not mean those consumers already use ES256.
See the [migration ledger](../../docs/crypto-convergence.md).

This is a leaf library: no transports, database, KMS client, account policy,
trusted-key directory, credential lifecycle or onboarding state machine.
`verify_jws` verifies the signature, key ID and explicit message purpose. The
caller must still validate issuer, audience, target, nonce, time, revocation and
operation authority. `inspect_unverified_payload` and `inspect_unverified_key_id`
are explicitly unauthenticated. The latter checks the fixed profile and expected
purpose before returning a directory-selection hint; only `verify_jws` against a
trusted key authenticates the signed message.

`fixtures/es256.json` contains a fictional Node/OpenSSL signature and a public
JWK. `tests/profile.rs` exercises it and signed negative inputs. For bidirectional
interop, run the `conformance` example and pass its JSON output to
`node crates/crypto/tests/interop.mjs <output.json>`. Every test key is fictional.
The example never reads production keys or creates a persistent identity.

The crate is versioned and published before `mhome-host-auth`. Its initial
consumers have no old-algorithm reader or negotiation fallback.
