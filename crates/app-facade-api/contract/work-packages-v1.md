# Local work packages v1

Hub routes use /app/work/package/ followed by the operation below. The route supplies
the operation tag of the Rust Request type. The body excludes this tag. Reject unknown
fields, remote bridge calls and caller-supplied identity. Use a direct local Hub
connection for these routes. Do not fall back to a cloud proxy. Tenant and Space are implicit.
Only authenticated individuals with current Space write access may use author routes.
Status and resource require Space read and a visible target, including on enrolled terminals.
No operation here publishes, grants device rights, executes client commands or authorizes
generic Agent delegation. A type adapter must check its capabilities, target and single
work semantics. An unavailable adapter fails closed.

| Operation | Result and concurrency |
| --- | --- |
| environment | Check local prerequisites for one kind without installing anything. Returns kind, tool and state (ready, onDemand, preparing, missingDependency, unsupportedPlatform or incompatibleDependency). Readiness does not guarantee a successful build or client display. |
| skinCard | Read a placed single-card target's views, latest generation, pending build and active selection including compatibility. An optional patternId must belong to the card and requests its pinned Hub contract and starter text files. This does not report a client render. |
| validate | Check current projectId, revision and params without starting a preview or creating a job. Omit target for Panel. For Skin supply one card target, use the same offline compiler as preview, and recheck membership, revision and view after compilation. A rejected source can return valid=false and a bounded diagnostic. |
| list | projects filtered by kind, name substring, last target and modifiedSince (Unix ms). Includes usageCount (live roles), canDelete and an optional problem code for the latest failed draft build. The target filter is personal history, never an occupancy check. |
| snapshot | project plus the requesting author’s last target and parameters and files for the current draft or live origin. snapshotRevision identifies the source. revision identifies the latest draft. |
| upload | Stage one SHA-256 file by sizeBytes and sequential offset. Standard base64 data decodes to at most 262144 bytes. Empty data probes nextOffset. Repeated bytes must match. An overlapping retry may append new bytes. An empty reset=true request at zero discards abandoned partial data. Complete verifies the hash. Save releases consumed staging. |
| source | One chunk by path, rechecking the draft or live origin and source revision on each request. |
| save | No projectId and baseRevision zero creates an identity. Subsequent saves replace the full index at exactly baseRevision, preserving kind. Returns projectId, packageId and revision. Submit the inventory first. A matching receipt or a stale base is resolved before checking bytes. Only PRECONDITION_FAIL with details.missingUploads asks for the listed source digests. Upload those and repeat the identical save. A missing upload creates no revision or receipt. A transfer interrupted by concurrent edits can be resumed until staging expires. |
| preview | Compare revision and generation (zero for first use). Returns immutable buildId and admitted generation after admission. The Hub owns execution after disconnect. Query job even on retries. Only the latest authorized build may replace an overlay. |
| job | buildId, original target, projectId, revision, state and optional digest, problem and diagnostic. Terminal states are ready, failed, cancelled, superseded and interrupted. |
| status | Target generation and effective buildId, effective digest and manifest if active. No author data. A commit does not imply rendering. |
| resource | One chunk of an active file by exact target, generation, digest and path. Revalidate on every request. |
| stop | Compare generation. Omit buildId only to stop the entire target. With buildId reject a changed or mixed pending/overlay pair. |
| enable | Compare generation, buildId and effective preview digest with no pending build. Bind the exact configured build to this target and end preview atomically. |
| usages | Filter by projectId, packageId, buildId or target. Return targets with generation, independent pending, preview and enabled roles, stopped Panel instances and Dashboard placements. |
| unbind | Detach the formal selection at one target. Remove Panel placements first. Keep the latest draft. |
| delete | Compare baseRevision. Reject any pending job, preview or enabled binding and report blockers. |

A failed job may carry an author-only diagnostic. Panel diagnostics identify an
unknownSlot in panel.html or a missingBinding in panel.json, with a safe slot
identifier. Skin typeScript diagnostics include the project-relative file, positive
line and column (one-based UTF-16), and numeric TypeScript error number. Omit
untrusted or unavailable details. Never return compiler text, paths outside the
project, bindings or source excerpts. Status, notifications and runtime resources
never include these diagnostics.

The local personal Agent can discover projects, inspect usages,
check prerequisites and read jobs on behalf of a current Space writer. This limited
inspection grant excludes transfers, source, author preferences and mutations.
Separate bundled Panel and Skin tools can request selected project text and file
metadata, save edits at an exact revision, validate, preview and stop an exact build.
Skin tools inspect placed cards or shared pattern defaults, compile without activation
and target a specific card or pattern. In interactive mode, editing from an origin,
enabling, detaching and deleting require
confirmation of the exact selection or project revision. These in-process tools
use the same Hub operations and grant no general Agent access to package routes.
Forwarded, messaging, group and device sessions cannot use either grant.

Source and resource return data, nextOffset, sizeBytes and sha256. Validate the entire
file before consumption. Transfer offsets count decoded bytes. No arbitrary digest reads.
Upload staging is private to the actor and expires after one day. Save, preview, stop,
enable, unbind and delete require requestId (1–96 ASCII letters, digits, dash or underscore).
Replay under the same principal and Space returns the original receipt, changed payload
fails. File cleanup after commit cannot change a durable receipt. A conflict is
PRECONDITION_FAIL with the current revision or generation.
Invalid requests fail BAD_REQUEST, absent objects NOT_FOUND, damaged bytes
TEMPORARY_UNAVAILABLE, missing tools UNSUPPORTED. Refresh after reconnect and after
/ui/workPackage/reportUpdate (spaceId and monotonically increasing sequence only).

Usages returns at most 32 rows. Pass nextAfter as after to continue
in ascending target order. Refresh on a changed sequence. Formal target
writes compare generation and advance it once. Except enable, they require no
pending job or preview. Unplaced or temporarily incompatible cards keep their
selection but cannot read it until compatible. Physical removal clears the links
and advances generation. Reusing an ID never reactivates a selection.
Only the latest draft, pending jobs and live bindings retain source snapshots.
Unreferenced jobs retain at most 128 recent metadata records per Space for polling.
Only enabled bindings survive restart. Space archives include the latest drafts
and enabled results with their sources and parameters. There is no version picker.

Snapshot, source, save and preview accept an optional origin, an object with
target, generation and buildId from one enabled or preview usage of this project.
Without it only the latest draft is addressable. Revision is a conflict check.
Save always compares baseRevision to the latest draft. Interactive edits from
an origin merge against that complete source only, after confirmation.
Preview with origin checks the source and destination and reuses the immutable
output with freshly validated destination parameters and a new target binding.
An edit requires a live source binding through commit, even when the source
card is off canvas or temporarily incompatible. Preview and enable still
require a compatible display. Reuse needs no compiler when the output is intact.
If an output file is missing, preview may rebuild from that exact source
revision without replacing the draft. Check the binding again at completion.
Corrupt content fails verification. A stale source or destination requires refresh.

One package has exactly one immutable kind, one entry and one sorted inventory.
The Manifest type and valid_inventory define the v1 envelope. Paths use portable ASCII
components. Reject case aliases, file ancestors, reserved names and unlisted content.
Up to 128 files, 8 MiB each, 32 MiB total. Package digest is lowercase SHA-256 of compact
UTF-8 JSON with recursively sorted keys, literal ASCII strings and decimal integers.
File hashes cover exact bytes. No digest inside its own header. Require a registered
adapter for matching kindVersion, requirements, permissions and payload semantics.
A failed build preserves the prior selection. Restart drops temporary overlays, preserves
drafts, last editor settings and formal bindings, and fences unfinished builds.

## Panel work packages

A local `panel` work v1 has one UTF-8 `panel.html` entry with inline styles and
scripts. It may include one UTF-8 `panel.json` and referenced PNG, JPEG or WebP
images under `assets/` (.png, .jpg, .jpeg, .webp). Use `{{asset:assets/dial.png}}`
for an embedded image and `{{slot:room}}` for a bound entity URL. Markers are
case-sensitive literal substitutions. Put URLs inside quoted strings. The Hub
never executes the document. Space entity links belong only in local bindings.
The descriptor and its slots are closed JSON objects. Omit it for a static work.
Preview requires local Panel support in this Space. If its Integration model
is absent, report UNSUPPORTED. Saving the draft does not require that model.

```json
{"slots":[{"name":"room","capabilityId":"basic.device.state.temperature"}]}
```

Slot names follow the work package name grammar, are unique and must be used.
All files and slots must be referenced. The manifest requires `panel.v1`, and
declares `panel.read` only for nonempty slots. The digest covers the portable
inventory only. The [Panel contract](panel-v1.md) applies to the bound document,
including name, 16 unique read requests, size, session consent and isolation.
Bindings request data and never grant permission. The host must restrict access
even if a script constructs a link at runtime.

For preview, supply the project and revision, requestId and these additional fields.

```json
{"target":"panel:new","generation":0,"params":{"name":"Living room","bindings":{"room":"meowlink://entity?type=basic.device.Device&id=D1"}}}
```

The bindings object has exactly the declared keys (empty for static works).
The receipt adds the allocated `target` (`panel:<panelId>`), `panelId` and
`href`. Repeating the same requestId replays the allocation. Use a fresh requestId
with panel:new for a separate instance. Reuse the concrete target and latest
generation for editing that same instance of the original package. Wait for
job readiness. A new preview can be opened by link via /app/panel/get. Only
enabled instances appear in the catalog and accept new dashboard references.
While editing, an existing placement keeps its ID and formal title. A successful
preview overlays the document, stop or restart restores the enabled binding.
Without an enabled binding, stop makes the link unavailable. A later preview may
reuse the target. Enable pins the exact preview including its local bindings.
Detach all enabled instances before deleting a project. Only work operations can change an instance.
Refresh open panels on /ui/panel/reportUpdate.

## Skin work packages

The Hub builds a local `skin` from a DevKit project containing `skin.json`
and its sources. The Hub sets the portable packageId from the project identity.
Version 1 uses Card API 2 and one renderer with one bundled JavaScript module.
It supports multiple compatible patterns, sizes and a detail view. Assets are
bundled into the module for offline execution. The outer inventory names
`skin.json` as entry and requires `card.v2`. Its other files exactly match the
inner manifest. Local bindings and config never enter the portable inventory.

Preview and enable use the normal revision and generation checks. Targets
are `skin:<baseUi>:card:<cardId>` or `skin:<baseUi>:pattern:<patternId>`.
The two bases are `default` and `default-pod`. Send the exact pattern and
an object matching the renderer config schema in params.

```json
{"target":"skin:default:card:123","generation":0,"params":{"patternId":"basic.device.light","config":{}}}
```

A single-card binding requires a visible card with the requested pattern.
A pattern target must equal the declared pattern. An explicit single-card
selection takes precedence over the pattern selection. Preview overrides
only its own target. Stop restores that target's previous formal selection.
Enabling an active preview replaces that selection atomically. The target
belongs to the Space and keeps its generation when a project is deleted.

Status with `target` set to `skin:default` or `skin:default-pod` lists active
target references (target, generation, digest and pending flag) for that base.
Omit unplaced cards. For a placed card whose views no longer include the
bound pattern, return only its target and problem in the same targets array.

```json
{"target":"skin:default:card:123","problem":{"code":"PRECONDITION_FAIL"}}
```

Reject status and resource reads for that concrete incompatible binding.
Recheck visible views on every chunk, even if generation is unchanged. A
secondary view with the bound pattern still qualifies. Reading does not
delete the binding. On a target-specific failure, keep unrelated targets
usable. Do not treat a failed higher-priority choice as removed or silently
select a lower-priority skin. A failed index read is a request error.

A build can replace parameters without changing bytes between pending and
ready. Include pending in the cache key. Removing a card retires both UI
bindings and preserves the generation fence. The index does not
include source or parameters. On a concrete target, status returns the
effective runtime parameters alongside the manifest. Read each file with the
same target, generation and digest, verify every size and hash, and reject
stale or inconsistent responses. Refresh after work reports and reconnects.

Only the local Hub with the pinned, installed macOS compiler can build v1.
The read-only environment check reports onDemand if a managed Hub can fetch
an absent Kit, preparing during a transfer and missingDependency if the
tool is absent with no provider. A registered provider can fetch only its
pinned signed UI Kit and managed Node on first use for a selected starter
(patternId), validation or preview. Reading views alone never downloads.
An incompatible installation fails closed. Downloads carry no project files.
A background transfer can outlive a request. While preparing, retry after
readiness. A preview refused before admission with TEMPORARY_UNAVAILABLE
creates no job, receipt or generation. Retry the identical request ID.
Reading and enabling built artifacts do not
depend on the compiler or a distribution server. Load bytes only inside
an isolated Card frame on a supported host. Recheck the renderer, contract
and parameters there. Never grant an author access to the host SDK.
