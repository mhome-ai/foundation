# mhome-artifact-api

Storage-independent artifact references shared by mHome runtimes.

The crate is the source of truth for the unified `meowlink://artifact/v5/` URI format and its
immutable image, audio, video, and file metadata across both content-addressed stored artifacts
(`std` / `tmp`) and zero-storage real-time proxy artifacts (`proxy/direct` / `proxy/inline`).
The published schema and conformance fixtures are intended for non-Rust runtimes. Only v5 under this scheme is accepted by the runtime.

The crate also defines the transport-neutral `/artifact/resolve`, `/artifact/put`, and
`/artifact/upload/prepare` request and response contracts. The upload preparation
contract keeps large artifact bytes on an authenticated HTTP data plane instead of
embedding them in a control-plane message.
Delivery is an explicit `DATA_URL`, `SIGNED_URL`, or `SESSION` union; a signed URL may point to
a cloud object store or an authenticated local streaming endpoint, while `SESSION` grants a
Hub-authoritative renewable playback/read lease for proxy artifacts (unbounded `proxy/direct` MUST always
use `SESSION` and never cloud HTTPS delivery).

The shared resolver contract (including Node `/artifact/resolve`) accepts optional
`delivery`. Explicit HTTPS requests use
`{"transport":"https","route":"local"}` or `{"transport":"https","route":"cloud"}`.
The runtime must honor the requested route or fail. Direct proxies reject cloud HTTPS.

The shared schema reserves `transport: "native"` with routes `auto`, `local` and `p2p`.
Current Hub and cloud runtimes reject explicit native delivery with `UNSUPPORTED`.
For private reads, the native App omits `delivery` for both stored references
and direct playback. The native file gateway uses
LAN HTTPS when both the endpoint and a local connection are available, or negotiates direct P2P.
A registered App may receive a Host-bound URL reference without a LAN origin.
For stored reads this is exactly `/artifact/v1/content/<signed-grant>` with
`hostIdentity`. Prepared reads use `/artifact/v1/proxy/<read-id>`. Sessions
omit `localUrl` and use `/artifact/v1/proxy/<sessionId>`. Only the pinned
private channel can resolve these paths. Never pass them to a browser or resolve
them against a default origin. Public and explicit HTTPS responses require absolute URLs. It never retries through cloud delivery.
The authenticated connection identifies the App. Each resource requires a grant
or renewable playback lease even when several reads share a connection.

The App Facade narrows this contract. `/app/artifact/resolve` rejects an explicit
HTTPS `cloud` route with `BAD_REQUEST`. Omitting delivery still allows ordinary
signed reads of cloud-owned files. The separate `/app/artifact/external/resolve` accepts only
`ExternalResolveArtifactRequest`, an object containing just the canonical stored
`uri`. It rejects proxies and all extra fields, including `delivery`. The response
uses the stored resolve shape with a short-lived public HTTPS `SIGNED_URL`.

Omitting `delivery` preserves default stored-artifact delivery behavior. Local delivery reuses the
Host's self-signed HTTPS endpoint and does not establish trust in external receivers. Cloud
delivery preserves the storage owner, URI and retention, with a separately issued short-lived
grant. Hub-owned cloud relay content is currently bounded to 1,523,712 bytes (`proxy/inline` is
capped at 1 MiB finite non-video/non-subtitle/non-manifest assets; `proxy/direct` never traverses
cloud bytes). Session lifecycle uses `/app/artifact/session/{renew,close}` routed to the
Space Hub. Deletion remains a stored-only URI request (`StoredArtifactUri`).

Each session renewal carries a fresh `renewalId` (16 random bytes as 32 lowercase hex digits).
If the response is lost, retry the same request including the original lease and ID. The Hub
rechecks the live session, owner, Hub generation and source authorization. Only the most recent
successful renewal can return the same grant again, and only before the original lease expires.
A retry neither rotates the lease nor extends any deadline. A different ID cannot use an old
lease, and the last ID cannot rotate the new lease. Closing or revoking the session discards
this state. The previous lease remains usable for reads for at most 15 seconds after rotation,
bounded by its original expiry, independently of response recovery.

Finite producers whose length and digest are unknown at start use
`/artifact/upload/start`, one binary HTTP PUT, then `/artifact/upload/complete`
or `/artifact/upload/cancel`. Start declares a byte limit; completion confirms
the sender's final size and digest. Staging does not publish a readable Artifact.
The [streaming upload contract](contract/stream-upload-v1.md) specifies authority,
completion replay, cancellation and storage boundaries. These shared definitions
do not implement a runtime endpoint or change the existing known-file upload.

Retention mode and resource identity are encoded in the reference. Exact TTL deadlines,
filesystem paths, signed URLs, and cloud object keys remain runtime concerns.

Capability media values (`Image`, `Audio`) use `MediaReference`: exactly `{ "uri": "meowlink://artifact/v5/..." }`. The reference has no URL, inline bytes, MIME or creation timestamp fields. Parse and check kind and tenant/Space at capability boundaries; do not implicitly import media. Upload bytes with `PutArtifactRequest` or explicitly download finite HTTP(S) content with `ImportArtifactRequest` via `/app/artifact/put` and `/app/artifact/import`. Storage metadata and upload transports retain their MIME and byte fields. Resolve to temporary delivery URLs or Hub sessions only at consumers. Conversation media sources and LLM inputs remain stored-only (`StoredArtifactUri`). Video storage remains unsupported by the runtimes; large video/media streams use zero-storage `proxy/direct` artifacts.

Upload/import preserves bytes. Callers perform conversion before upload. Public ingress is limited to 1 MiB; internal producers retain their own limits. The shared reference and storage contracts do not impose the public ingress limit.

`put` and `upload/prepare` require canonical lowercase MIME types matching the URI
metadata grammar: a nonempty type and subtype, one slash, and at most 255 ASCII
characters. Parameters, whitespace and uppercase letters are rejected before
decoding content or issuing an upload grant, for every policy combination. Callers must
send `audio/ogg`, for example, rather than `audio/OGG` or `audio/ogg;codecs=opus`.
Image content is still inspected by storage to determine its actual format.
Put and upload schemas also enforce kind-dependent MIME and duration rules:
image/audio/video require their respective MIME prefix; files cannot use a video
MIME type, and only audio/video may carry `durationMillis`. Shared negative fixtures
cover these combinations so schema-based callers and Rust reject the same inputs.
Put content uses canonical padded standard base64; missing padding, whitespace and
nonzero unused trailing bits are rejected across runtimes.

### Independent identity and retention

`put`, explicit HTTP `import`, and `upload/prepare` accept `identity` (`auto` or
`man`, default `auto`) and `retention` (`std` or `tmp`, default `std`). Responses
report both dimensions. All four combinations are supported. Removed `lifecycle`
and `temporary` fields are rejected. Optional fields must be omitted when absent;
explicit `null` is rejected.

The canonical stored URI is
`meowlink://artifact/v5/<tenant>/<space>/<retention>/<identity>/<resourceId>/<sha256>/<metadata>`,
and the canonical proxy URI is
`meowlink://artifact/v5/<tenant>/<space>/proxy/<policy>/<resourceId>/<revision>/<metadata>`
(`policy` = `direct` | `inline`, 22-character canonical unpadded base64url 128-bit `resourceId`
and `revision`). SHA-256 always hashes the original bytes for stored artifacts. Both policy
dimensions participate in resource identity and deletion. The same bytes stored as `std` and `tmp`
are independent. Metadata remains canonical base64url JSON. Versions 1 through 4 are rejected;
callers and runtimes must cut over together, without automatic legacy data migration.

Choose retention at the producer. Use `auto/tmp` for on-demand camera snapshots
(`command.captureSnapshots`). A saved conversation keeps the URI and the tool
outcome, without extending the lifetime of the image. Use `std` for content
whose owner requires retention, such as a saved file. Resolving a reference
does not change its policy.

- `auto`: resource ID equals the content digest. Repeated identical content shares
  a resource within the same tenant, Space and retention namespace.
- `man`: callers supply and retain `creationId`; the service never generates it.
  IDs contain 1-128 ASCII letters, digits, hyphens or underscores, preserving case.
  UUID strings are accepted. Identity is `(creationId, sha256)` within the policy
  namespace. Identical pairs retry idempotently; different IDs or bytes are independent.
  Manual identity does not disable temporary expiration or add creator authorization.
- `std`: durable content retained until explicit deletion or Space/store purge.
  Reads, metadata queries and repeated ingestion do not maintain expiry timestamps.
- `tmp`: local MeowCore uses memory only, with one-hour idle retention and loss on
  process restart. Content reads and repeated ingestion renew it; metadata and
  resolve do not. Each local StorageRuntime shares a 64 MiB budget across stream
  reservations and retained temporary content. Open readers keep the bytes charged
  even after deletion or expiry. Exhaustion returns TEMPORARY_UNAVAILABLE without
  spilling to disk. Cloud uses
  shared object storage with one-hour access lifetime from server Last-Modified;
  re-upload renews it, reads do not. Both reject expired content immediately and
  report `expiresAtUnixMs`. Existing per-upload limits apply. Cloud physical
  reclamation uses an asynchronous tmp-only bucket rule (one day). Callers may
  explicitly delete sooner. These rules apply equally to auto/tmp and man/tmp.

`/artifact/delete` takes `{ "uri": "meowlink://artifact/…" }` and returns `{}`. Missing content succeeds.
It deletes only the selected resource in its tenant, Space and identity/retention namespace;
metadata aliases of that resource share deletion. Independently created manual resources
do not share deletion. An already opened snapshot may finish after deletion or expiry.
Content-addressed identities can be recreated: do not treat an unexpired signed
URL as a permanently revoked object ID.

The App Facade exposes `/app/artifact/delete`; Wasm hosts expose
`artifact_delete_async`. LLM inputs continue to use
canonical references. Local temporary HTTP uploads and native reads transfer bytes from memory;
large native transfers use bounded attachments on the existing IPC connection. Temporary
delivery uses `no-store`; resolve grants never outlive the reported object expiration.
Only `tmp` responses contain `expiresAtUnixMs`. Native transport descriptors retain their
`temporary` boolean to distinguish memory from disk; it is not an ingress policy.

Forwarding services must preserve the owner's policy and URI. Each storage implementation
must adopt the identity/retention contract before consuming this protocol release; a shared cloud
service must not emulate temporary storage with an uncoordinated process-local map.

Explicit import `mimeType` overrides must use the same canonical lowercase MIME and kind rules as uploads. Importers normalize the source HTTP Content-Type only when no override is supplied.

### V5 bounded reads

A direct proxy with canonical metadata field `b` is eligible only for
`/app/artifact/read/prepare`. It cannot be used for renewable playback, inline
delivery or third-party resolution. The registered maximum is distinct from the
optional exact length. For negotiated media, `m` is the first allowed format.
The response Content-Type selects the actual format from `b.mimeTypes`.
Registration accepts 1–32 ordered items per `artifact.proxy.registerMany`.
Preparation normalizes duplicates in first-seen order, validates the whole Space
selection and limits it to 32 entries and 8 MiB. Fetch each successful result
independently via its own pinned GET and Bearer header. Never persist leases.
Registration returns one ordered {uri} or {problem: {code}} per input. Invalid input
and shared authorization failures reject the operation. Independent failures do
not roll back completed registrations. When a registration is no longer available,
refresh the current page through its provider once before retrying the thumbnail.

Return unused tickets with /app/artifact/read/cancel and {ids: [...]} containing
1–32 exact read IDs from the last path segments. Cancellation is owner and Space
bound and idempotent. Already consumed IDs have no effect. Only renew unstarted
work by preparing a new selection. Never replay a consumed ticket. The client
must still check the actual MIME, length and byte limit. JSON Schema checks
structure. First MIME equality, exact size versus limit, decoded URI metadata,
and aggregate size require semantic validation.

For offline inventory conversion, join stored references to authoritative
object records before running the migrate_v4 example. Supply one JSON object
per line with uri, tenantId, spaceId, resourceId, sha256, identity, retention,
metadata (the canonical stored metadata object with k, m, s and optional w, h,
d) and, for temporary objects only, expiresAtUnixMs. Derive identity and retention
from the object key, and size and media attributes from verified object data.
Never copy these checks from the candidate URI. Skip unavailable inventory until
it can be independently verified. Stage output separately. Reject the whole staged output on
any nonzero exit. Re-register proxies, rebuild derived indexes, compare counts
and digests and switch only during a write freeze with a tested backup.
