# Developer capability contracts

`/app/developer/contracts/list` and `/app/developer/contracts/export` are read-only
Hub operations. The authenticated caller needs Space read access to reach its
online Hub. The Hub requests the matching `/bridge/schema/contracts/*` operation
from Lion using its existing authenticated connection. There is no direct
Client-to-cloud implementation of these operations. Both accept optional
`source: "published" | "space"`, defaulting to `published`. Explicit null and
unknown source values are invalid. A caller never supplies another Space ID,
schema channel, package version, Preview snapshot or source body.

For `published`, Lion selects the latest complete, unarchived official production packages and
their necessary dependencies, including `base`. Space Beta settings, installed
versions, personal staging and local Preview do not participate. A missing or
invalid requested dependency fails the operation. Unrelated catalog packages are
not loaded. Sources are checked again before returning a result; a publication
change causes a bounded retry, then an explicit temporary-unavailable error.

For `space`, Lion reads the authenticated Space's effective resource selection
through the existing source-owner interface. Active Preview overrides the same
installed ID. Only selected packages and their selected dependencies are read;
an unpublished author-owned Preview does not need production publication.
The existing compiler validates those exact inputs. A missing selected package
fails instead of falling back to a published version or another Space's cache.
Recheck the resource selection and Space schema mode after compilation; a
concurrent replacement retries the whole capture once, then reports temporary
unavailability. Export remains read-only: it does not mount Preview, install
packages, or select packages based on authorship.

List input is `{ "integrationId": "basic.device", "source": "published" }`
(the source field may be omitted). The result contains
`integrationId`, `sourceSnapshot` and `capabilities`, with each capability's `id`,
`method`, `abstract` flag and `description` from the resolved compiler graph.

Export input contains `selected` (1..64 unique fully-qualified command/state/event/
data IDs), optional `source`, and optional lowercase SHA-256 `ifNoneMatch`.
Unknown fields are rejected.
The result is either `{ "kind": "ready", "document": <export> }` or
`{ "kind": "unchanged", "sha256": <digest> }`. These are business results inside
the ordinary Facade response. The compiler-owned document keeps the
`meow-capability-contracts` version 1 format: compiler identity, exact source
inventory/digests, input snapshot, explicit selections, resolved contracts and
referenced types, plus its canonical result digest. It preserves inheritance,
main entity routing fields, request/result semantics, constraints and data
discovery dependencies. It executes no provider code or live business queries.

`ifNoneMatch` is only a transfer optimization: Lion first checks the current
sources for the selected mode, and may reuse immutable content and compiled/exported results. Cached
data is never a freshness fallback when the cloud cannot be reached. A digest is
a content identity, not a publication signature or operation grant.

Each business result is limited to 512 KiB so the ordinary envelopes remain below
the Client's 2 MiB WebSocket message budget. Over-limit queries fail explicitly;
request fewer capabilities. Export does not install a package, activate a source,
change server-managed integration credentials, or return runtime credentials/household data.
