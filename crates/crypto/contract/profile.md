# Platform cryptography profile

Status: encoding implementation and Host adapter landed together; other runtime
cutovers and PAKE qualification are tracked separately in the migration ledger.
This document defines the shared target, not a claim of deployed support.

## Runtime signatures

Platform-owned identity and authorization signatures use ECDSA over P-256 with
SHA-256 (`ES256`). Each purpose fixes its algorithm; an untrusted message cannot
select an algorithm, key URL, embedded key or alternative verifier. Signing keys
for platform trust roots, trust-refresh responses, business authority and device
identities remain independent even though their algorithm is the same.

- Public JWK: `kty=EC`, `crv=P-256`; `x` and `y` each encode exactly 32 bytes in
  unpadded base64url. Validate the point with the crypto library before use.
- `kid`/`keyId`: unpadded base64url of SHA-256 over the RFC 7638 canonical object
  containing exactly `crv`, `kty`, `x`, `y`, in that order. No `p256:` prefix,
  SPKI/SEC1 digest alias or display fingerprint is accepted as the same key ID.
- A durable product/Host/Pod ID is not a key ID. Rotating a key does not rename
  the product. Display fingerprints are labels, never an authority substitute.
- Compact JWS has exactly three nonempty segments. The protected header contains
  exactly `alg`, `typ`, `kid`; duplicate members and unknown header members fail.
  `typ` is caller-selected, case-sensitive, 1–128 visible ASCII bytes. Verify
  against the expected purpose, never a purpose chosen by the received token.
- Base64url is unpadded, canonical and has zero unused trailing bits. The JWS
  signature is exactly 64 bytes (`R || S`, each unsigned big-endian 32 bytes).
  ASN.1 DER is confined to explicit KMS/native crypto adapters, using vetted
  parsers; DER is not a second accepted JWS wire representation.
- Verify the exact received `header.payload` bytes. JSON object order and
  whitespace need not be canonical. Reject duplicate names (including escaped
  equivalents) recursively in JSON payloads. Keep the parser's depth limit.
- The generic Rust envelope cap is 16,384 bytes, decoded header cap 512 bytes.
  Protocols may impose smaller bounds. They must check their own field counts,
  safe integer ranges and resource budgets before accepting a business object.
- Both mathematically valid ECDSA S representatives are accepted. A signature's
  byte string is not an operation identity. Retry/cache binding must use an
  explicitly authenticated operation and evidence contract, not signature
  equality or a re-sign-and-compare trick.

KMS adapters must select the configured key and algorithm, distinguish `RAW`
from `DIGEST`, hash exactly once, convert DER to fixed-width R/S and verify a
cross-language vector. These encoding functions do not establish KMS policy or
prove that a live IAM deployment is correct.

Each token contract owns `iss`, `aud`, subject/target, lifetime, time units,
nonce/transaction binding and key status. Do not shorten long-lived offline
credentials by applying a short-lived token policy globally. Verification success
alone is not authorization. Unverified inspection can select a candidate key;
it must never establish trusted time, identity, binding or permission.

## Other purposes

| Purpose | Profile / boundary |
| --- | --- |
| Own IoT secure transport | TLS 1.3, P-256 ECDHE, AES-128-GCM; qualify every actual platform before cutover |
| Same-owner local capabilities | HMAC-SHA-256 with independent random keys, purpose and expiry/generation checks |
| General hashes / KDF | SHA-256 / HKDF-SHA-256; protocol-specific hashes remain explicit |
| Password backup | Target Argon2id with bounded authenticated parameters and AEAD; qualification pending |
| PIN PAKE | SRP-6a-3072/SHA-512 remains current; SRP versus reviewed SPAKE2+ selection is an engineering gate, not yet closed |
| Release/catalog signing | Existing standard Minisign Ed25519 retained |
| External protocols | Cognito, Matter, APNs, WebRTC/DTLS and vendor protocol algorithms retained by their own contracts |

No common fallback from ES256 to old runtime RSA/Ed25519. No client/device
manufacturer attestation is introduced. Independent device developers remain
supported; explicit local no-PIN onboarding remains a separate product policy.

## Storage and lifecycle

Secure entropy is mandatory; failure cannot select a deterministic fallback.
Initial key provisioning, absent user sessions, unreadable/corrupt durable
identities and explicit reset are distinct operations. Never overwrite an
unreadable identity or trust floor with a new identity. Platform adapters provide
key custody; headless service boot must not require a GUI unlock. Software file
protection must not be described as resistance to physical key extraction.

Normal key rotation retains verification-only keys as required by actual issued
credentials. Emergency revocation is a different state. Platform trust refresh
keeps fresh nonce binding, version floors, atomic persistence and existing
no-RTC rules; it does not add another onboarding state machine. Future rotation
within the supported algorithm must not require firmware updates. The initial
development RSA-to-EC cutover requires matching software/firmware and explicit
handling of incompatible development state, never automatic deletion/conversion.

## References

- [RFC 7518 §3.4](https://www.rfc-editor.org/rfc/rfc7518.html#section-3.4): ES256 signature encoding.
- [RFC 7638](https://www.rfc-editor.org/rfc/rfc7638.html): JWK thumbprints.
- [RFC 8725](https://www.rfc-editor.org/rfc/rfc8725.html): algorithm, issuer/audience and explicit-purpose validation.
