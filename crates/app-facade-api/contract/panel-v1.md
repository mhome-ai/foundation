# Shared Panel documents

The local Space Hub owns documents. All calls require Space write access from
the authenticated user or bound client. No external messaging or unverified
forwarding. The [catalog](entity-read.md#panel) supplies identity and name only.
The caller cannot supply an owner, Space, or entity reference.

| Target | Required input | Full success data |
| --- | --- | --- |
| /app/panel/create | requestId, name, html | panelId, revision, href |
| /app/panel/get | panelId | [document](../fixtures/panel/document.json) |
| /app/panel/update | panelId, expectedRevision, requestId, name, html | panelId, revision, href |
| /app/panel/delete | panelId, expectedRevision, requestId | omitted |

Inputs are closed JSON objects. IDs and revisions match [0-9a-f]{32} exactly.
requestId matches [A-Za-z0-9_-]{1,96} and identifies one immutable change per
actor and Space. Create and update optionally take reads, an array of up to 16
distinct objects with only href (single entity link) and capabilityId (public
state, today’s camera recordings, printer attributes or counters). Omission
replaces the list with []. Grants are per viewer and opening. Saving never
authorizes device operations. Supply a nonblank name (120 characters after
trimming, no controls) and nonblank HTML without NUL. Preserve source exactly
up to 1572864 UTF-8 bytes. The twice JSON encoded document must fit 2032 KiB.
Use Full when editing. Essential encodes the same data as YAML.

All targets support direct execution. Update and delete also support prepared
actions. Interactive Agents must prepare these changes and await approval.
FullAccess can execute directly. Explicit NoAccess cannot request approval.
Previews exclude HTML. Commit rechecks authority and revision. A conflict
identifies panelId and an occupied deletion also lists placements. Malformed
input returns BAD_REQUEST. Never retry an uncertain commit as a new change.
The stable href is meowlink://panel?id=<panelId>. Links grant no access.

A repeated request never emits another document change notification. Preparation
reports a conflicting requestId before requesting approval. Approval deadlines
come from the Hub. A business error ends preparation without opening a prompt.

Canvas layout keeps its geometry when a Panel cannot be resolved. The result is
partial with cardProblems keyed by card ID (including grouped cards), a warning
per affected card and no invented title for a failed Panel.
