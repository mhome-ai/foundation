# Client object IDs v1

The [vectors](../fixtures/client-object-id.conformance.json) specify the bytes
and results for the Rust and Java implementations. The [authenticated session](client-identity.md) carries the result of
trusted authentication. Hashing alone grants no authority.

## Canonical bytes

Encode the following five fields in order. For each field write an unsigned
32-bit big-endian count of its UTF-8 bytes followed by those bytes. Preserve
case and Unicode scalar values exactly. Do not trim, normalize or replace
invalid input. The first field is the literal `meowlink/client-id/v1`.

| Object | Second | Third | Fourth | Fifth | Prefix |
|---|---|---|---|---|---|
| Personal AppClient | `app` | tenantId | userId | installationId | `ac:` |
| Dedicated Space AppClient | `space-app` | tenantId | registered spaceId | validated device key fingerprint | `ac:` |
| Personal MessagingClient | `personal` | tenantId | linkId | base personal recipient | `mc:` |
| Shared MessagingClient | `shared` | tenantId | bindingId | base shared recipient | `mc:` |

Append the unpadded Base64URL encoding of the full SHA-256 digest of the
five fields to the prefix. Require exactly 43 canonical digest characters,
including zero unused bits. Input IDs from other namespaces are invalid.
The digest is opaque. It cannot identify a protocol version or prove ownership.

Tenant, user, registered Space, fingerprint, link and binding values must be 1–256 UTF-8 bytes each, without
leading or trailing Unicode whitespace or C0/C1 controls (including DEL)
anywhere. Use the original IDs from verified authentication and current
relationships. Never hash an opaque UI handle in place of an authoritative ID.
A personal installation uses the lowercase hyphenated text of an RFC variant
UUIDv4. A dedicated Space endpoint uses the registered Space and validated
device key fingerprint. Its credential, commissioning user and active connection
never enter the digest. Changing the key changes the endpoint.

Use the canonical [Messaging recipient](recipient-id-v1.md) with the matching
personal or group kind. Reject controls and surrounding Unicode whitespace
in the decoded account, conversation and optional lane. Validate the complete
recipient before dropping the lane for hashing. Retain the original recipient
for dispatch. Rebinding with a new link or binding ID changes the object ID.

## Resolution

The same authenticated installation or relationship can be selected in
different Spaces. The object key remains Space, nominal type and ID within
the authenticated tenant. Check the current membership, registration or
binding at use time. Neither a well-formed digest nor an index hit authorizes
a read, a settings change or a delivery. Connection IDs, push addresses,
provider lanes, execution location and a user's current Space never enter these
hashes. A dedicated terminal's registered Space is fixed at enrollment.
