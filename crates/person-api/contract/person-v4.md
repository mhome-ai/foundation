# Person v4

Core owns the Space-wide library and all identity decisions. Producers describe an
immutable embedding contract and submit live observations. There is no gallery download,
review workflow, separate sample submission, or observation replay.

An observation expires after five minutes. Core returns its current recognition decision
and a transient retained/skipped learning result. No decision receipts, rejected evidence,
or request history are persisted. Retained samples alone carry their source ID for deduplication
within the producing node and Space across models. Vectors only match within one model.
Capture timestamps and source device IDs are not retained in the library or archive.

Core reads a consistent snapshot, releases the database transaction, and computes matching
and learning in memory. Matching projections are derived, never stored separately.
A short transaction validates epoch/revision and applies useful changes atomically.
Reliable identification of an unknown Person refreshes one last-seen timestamp,
coalesced within one minute. There is no sighting history. Touches do not change
matching/card revisions, retain new photos, or refresh known people.
Card revisions describe the representative photo, name and identity assignment;
hidden sample changes only invalidate the internal Space snapshot revision.
All decisions in a batch use its pre-learning snapshot. Unavailable or ambiguous recognition
is not evidence of a stranger.

Each group retains at most ten vectors with corresponding metadata-free face crops of
at most 256 by 256 pixels. Similarity deduplication applies from the first sample;
body track IDs and run IDs are neither required nor stored. Unknown candidates need
at least four retained, nonredundant face samples before recognition can identify them.
A continuous visit or a face without a body can supply these samples. Learning uses stricter thresholds and ambiguity checks than recognition.
Assigning a group anchors the reviewed sample. A stranger has a temporary
`h:<uuid>` identity and a reserved four-digit hexadecimal short code. A member
creates a formal profile before moving a group to it. Assignment preserves the
group ID and changes its owner, never the identity of the destination profile.
Formal names are unique using Unicode 16 default full case folding. Use the same
comparison for alias uniqueness, promotion and search. A profile has up to 16
trimmed aliases distinct from its name, each 1–80 Unicode scalars. Identity comparisons always use IDs.
Among formal profiles only known people can own groups. Virtual profiles cannot own faces or bind to members.
Formal profile kind is immutable.

Unknown People and all their bounded evidence expire together after thirty days
without reliable identification, initially counted from creation. A one-minute grace
covers coalesced last-seen writes, so retention is never shortened. Old photos may
remain while the Person is active. Uncertain/provisional matches do not refresh the
clock. Deleting the final group removes only an unreferenced stranger.
Reset preserves formal profiles, membership bindings and local voice assets.

Both known and confidently matched unknown people return `identified` with the
canonical Person ID. `stranger` means no matching identity; `uncertain` includes
ambiguous/provisional matches. Creating a Person during learning cannot rewrite the
same batch's pre-learning decision. Base Person values have `id`, `name`, `kind`
and optional `aliases` and `features` (`face` or `voice`). The catalog lists formal profiles. Local resolution
also supports retained strangers; matching evidence stays private to Core.

Explicit encrypted backup contains only the current library, including naming anchors.
Transfers are temporary, scoped to the member and Space, and closed or expired. The archive
format is v3 and includes last-seen clocks and reserved short codes. Restore preserves
those clocks; older archive versions are rejected before replacing any data.
Face evidence and voice audio stay on the Hub. Formal profiles participate in Space
directory synchronization. A restore requires each known destination profile to
still exist as a known person. Voice assets are excluded from face backups.

## Assigning one face group

The Hub checks the gallery epoch, group revision, representative sample and
target profile revision in one write transaction. The target must be a known
profile in this Space. An unchanged assignment is a validated no-op. A change
keeps the group ID and all its samples. Protect the displayed sample when
promoting an unknown group, or preserve its existing anchor on correction.
Remove only an unreferenced stranger. Keep every formal profile, admission
binding and rule. Refresh both owners' image summaries and invalidate the old
gallery epoch. Restoring a backup restores the group ownership in the backup.

## Camera identity directory

Check `/person/describe` for `person.v4` before using the directory and Watch
references. On mismatch discard cached authority and directory data. Version 4
uses ID-only directory pages and per-ID image results. It does not change the
encrypted archive format.

Only an authenticated Camera Node may call `/person/list` in its bound Space.
Send `ListInput` and receive `Page<String>` with canonical IDs in ascending
order, including known people and retained strangers, excluding virtual profiles. Continue with the returned `nextCursor`
until null. The directory never includes profile data. Check the authority and
epoch again before accepting the complete set. Explicit Watch subjects still
require known profiles. The App profile list is a separate contract.

## Camera Watch reference images

Only an authenticated Camera Node may call `/person/summary-images/batch-get`.
The input contains only ids, an array of canonical Person IDs. There is no count
limit or pagination. Return items in first occurrence order, one per distinct ID.
Empty input yields an empty items array. Invalid input, failed authorization
and shared read failures fail the request.

Each item contains requestedId and found. A ready image has found=true and
resource.uri, a scoped image Artifact URI. A confirmed absence of a reference
has found=false and reason not_found. A failed lookup or render has found=false,
reason unavailable and a problem containing code RESOURCE_UNAVAILABLE, message
and details.requestedId. Preserve each receipt even if no image succeeds.
Evaluate only predicates whose subjects all have usable reference images.
Revalidate only submitted references before accepting model answers.
