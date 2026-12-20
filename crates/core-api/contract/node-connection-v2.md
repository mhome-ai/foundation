# Node connection protocol V2

This contract governs a single Node binding on a pinned TLS WebSocket.
The App authentication branch, onboarding, Node runtime envelope and each
Node type's private RPC revision have independent version spaces.

## Admission

1. The Node verifies the enrolled Hub-side Host TLS identity. It sends
   `/node/v2/hello` as a request with a fresh 32-byte random client nonce,
   the exact environment and binding coordinates, the enrollment fingerprint
   and the running manifest digest. The identity fields are hints until verified.
   Never send a long-lived credential before verifying the Hub.
2. The ingress selects the Node role permanently and associates an unrepeatable
   connection key with the physical WebSocket. It supplies the key to Core
   outside the wire message. Core checks the local Hub, environment, tenant and
   Space. It creates a fresh 32-byte server nonce and signs the Hub transcript.
   The reply contains protocolVersion, role, hubKeyId, serverNonce and signature.
   Retain one pending challenge for that connection for at most ten seconds.
3. The Node reconstructs the challenge with its original hello and verifies
   the reply against its enrolled Hub identity. It signs the Plugin transcript
   with its commissioning key. The managed Host verifies the caller and running
   release, limits the operation to the current launch and Space policy, and
   signs the Host transcript through its identity authority. Both proofs are
   required, including when a firmware product uses the same key for both roles.
   Neither a delivery label nor a caller-supplied flag selects a weaker path.
4. Send `/node/v2/auth` with the token, metadata, server nonce, binding fields,
   uncompressed Plugin public point and the two proofs. Ingress consumes the
   pending challenge once, including on failure. Core checks the proofs against
   the stored enrollment and verifies the live token, binding, release, private
   revision and permissions before activation. The proof check alone never grants
   access. Unverified attempts cannot revoke or replace an existing session.
5. The success reply echoes the server nonce and includes the admitted identity,
   session ID, private revision and verified binding metadata. The client checks
   all of these before exposing business traffic. Disconnect, error or timeout
   retires this generation and its pending operations. A late callback cannot
   activate or remove a different generation.

All four messages require integer `protocolVersion` 2 and `role` `node`.
Reject missing or unsupported values, duplicate or unknown fields, out-of-order
messages, role changes, legacy Node targets and extra authentication attempts.
App proofs cannot satisfy this handshake. Use a fresh socket and challenges on
reconnect. Keep the Node token, proofs and private material out of logs.

## Signed data

Use the existing ES256 identity profile. Proofs are raw 64-byte R || S
signatures. Encode them, the 65-byte uncompressed public point and nonces
as unpadded base64url. The fingerprint is the lowercase hexadecimal SHA-256 of
the public point. The manifest digest covers the exact release manifest bytes
or the existing Preview manifest representation.

Each field uses an unsigned 64-bit big-endian byte length followed by UTF-8.
Fields are ordered as follows.

1. One of `meow.node.connection.v2.hub`, `meow.node.connection.v2.plugin`,
   `meow.node.connection.v2.host`, with no other purpose accepted.
2. Literal `node`, explicit environment, tenantId, spaceId, hubId, hubKeyId.
3. nodeId, nodeType, hostId, fingerprint, manifestSha256.
4. coreProtocolVersion in unsigned decimal, or an empty string when absent.
5. clientNonce, serverNonce.

The [test vectors](../fixtures/node-connection-v2.json) contain the expected
digests of the exact bytes before signing. Do not hash the digest again.
The wire types are defined by `node::connection`, `NodeAuthRequest` and
`NodeAuthResponse`. An optional private revision does not make the common
protocol version optional.

## Security boundary

V2 binds the signed challenges to application state on the accepting socket.
It supplies no TLS exporter proof. Any future mandatory transport binding
requires its own protocol revision, signature purposes and negative tests.
V2 has no optional TLS binding mode, negotiation or retry at a lower revision.
