# Local work packages v1

Hub routes use /app/work/package/ followed by the operation below. The route supplies
the operation tag of the Rust Request type. The body excludes this tag. Reject unknown
fields, remote bridge calls and caller-supplied identity. Tenant and Space are implicit.
Only authenticated individuals with current Space write access may use author routes.
Status and resource require Space read and a visible target, including on enrolled terminals.
No operation here publishes, grants device rights, executes client commands or authorizes
generic Agent delegation. A type adapter must check its capabilities, target and single
work semantics. An unavailable adapter fails closed.

| Operation | Result and concurrency |
| --- | --- |
| list | projects filtered by kind, name substring, last target and modifiedSince (Unix ms). Last parameters belong to the requesting author. |
| snapshot | project plus files for the chosen revision (default current). |
| upload | Stage one SHA-256 file by sizeBytes and sequential offset. Standard base64 data decodes to at most 262144 bytes. Empty data probes nextOffset. Repeated bytes must match. An overlapping retry may append new bytes. An empty reset=true request at zero discards abandoned partial data. Complete verifies the hash. Save releases consumed staging. |
| source | One chunk of an exact revision file by path. |
| save | No projectId and baseRevision zero creates an identity. Subsequent saves replace the full index at exactly baseRevision, preserving kind. Returns projectId, packageId and revision. |
| preview | Compare revision and generation (zero for first use). Returns immutable buildId and admitted generation after admission. The Hub owns execution after disconnect. Query job even on retries. Only the latest authorized build may replace an overlay. |
| job | buildId, projectId, revision, state and optional digest or problem. Terminal states are ready, failed, cancelled, superseded and interrupted. |
| status | Target generation and selectionRevision, effective digest and manifest if active. No author data. A commit does not imply rendering. |
| resource | One chunk of an active file by exact target, generation, digest and path. Revalidate on every request. |
| stop | Compare generation, invalidate pending work and remove this overlay only. |
| enable | Compare generation, selectionRevision and effective preview digest with no pending build. Pin that artifact locally, increment selectionRevision and end preview atomically. |
| delete | Compare baseRevision. Reject any live preview or pending job for this project. Independent installations survive. |

Source and resource return data, nextOffset, sizeBytes and sha256. Validate the entire
file before consumption. Transfer offsets count decoded bytes. No arbitrary digest reads.
Upload staging is private to the actor and expires after one day. Save, preview, stop,
enable and delete require requestId (1–96 ASCII letters, digits, dash or underscore).
Replay under the same principal and Space returns the original receipt, changed payload
fails. A conflict is PRECONDITION_FAIL with the current revision or generation.
Invalid requests fail BAD_REQUEST, absent objects NOT_FOUND, damaged bytes
TEMPORARY_UNAVAILABLE, missing tools UNSUPPORTED. Refresh after reconnect and after
/ui/workPackage/reportUpdate (spaceId and monotonically increasing sequence only).

One package has exactly one immutable kind, one entry and one sorted inventory.
The Manifest type and valid_inventory define the v1 envelope. Paths use portable ASCII
components. Reject case aliases, file ancestors, reserved names and unlisted content.
Up to 128 files, 8 MiB each, 32 MiB total. Package digest is lowercase SHA-256 of compact
UTF-8 JSON with recursively sorted keys, literal ASCII strings and decimal integers.
File hashes cover exact bytes. No digest inside its own header. Require a registered
adapter for matching kindVersion, requirements, permissions and payload semantics.
A failed build preserves the prior selection. Restart drops temporary overlays, preserves
drafts, last editor settings and formal bindings, and fences unfinished builds.
