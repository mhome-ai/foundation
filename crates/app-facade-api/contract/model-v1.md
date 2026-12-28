# Space model service

The Space owns a selection per use case. A Hub offers platform, BYOK, node and
system channels. A cloud Space offers the platform channel. A test Space cannot
execute a platform request. Space mode locates the service, session history and
approvals. It never selects a model.

Each selection names a source and model. A source defines the provider,
authentication kind, channel, catalog and protocol per operation. Multiple
sources can share one provider and catalog. Credentials and billing stay with
the source. The reviewed source registry lives in manifest/model-sources.v1.json.

## App targets

Paths in this table are relative to /app/model/. Empty input is {}.

| Target | Input | Result |
| --- | --- | --- |
| summary | Empty | Sources, sourceModels, selections and useCases |
| source/list | Empty | Sources and sourceModels |
| source/get | sourceId | One source with models or a scoped problem |
| selection/list | Empty | Selections and useCases |
| selection/save | useCase, sourceId, modelId, expectedRevision, optional preferences | Saved selection |
| usage | Optional reporting dates | Local daily usage per operation, unavailable on cloud |
| source/credential/save | sourceId, expectedRevision, credential data | New configuration revision |
| source/credential/delete | sourceId, expectedRevision | Revision retained on deletion |
| source/auth/start | Source, flow and revision | Actor-bound session |
| source/auth/complete | Session and proof | Explicit completion or pending result |
| source/auth/status | Session identifier | Read-only progress |
| source/auth/cancel | Session identifier | Cancellation |
| tts/voice/list | Empty | Current target, registered voices and default revision |
| tts/voice/enroll | Person, requestId, voice, binding and selection revisions | Pending or ready with enrollmentId |
| tts/voice/default/save | Person or explicit null, selection and default revisions, voice revision and enrollmentId when setting | New default revision |
| tts/voice/preview | Person, voice and selection revisions, enrollmentId and text | Temporary audio |
| capabilities | Empty | Per-use-case state and operation capabilities |
| asr/transcribe | audio.uri, optional language and localOnly | Transcript |
| decision/decide | Evidence and typed questions | Hub-only decision |

Platform credit debits use /app/billing/space/credit/usage. Credential and voice
management require a personal session on the Hub. Credentials, endpoint
metadata and private plan references never appear in public source responses.

## Invariants

- Chat and suggestion select independently and both use complete. Decision
  uses decide, ASR uses transcribe and TTS uses synthesize. Text is implicit
  for complete. Extra inputs are additional modalities.
- Revision zero denotes an absent record. Writes compare the supplied revision.
  Preferences replace the complete saved preference set and apply only to
  complete. A capability mismatch cannot erase a preference.
- An absent selection is unconfigured, a valid one is ready, a known failure
  is blocked and insufficient evidence is unknown. Preserve sourceId, modelId,
  preferences and revision in every stored selection. Never choose a successor,
  change channels or save defaults during reads, retries or inference.
- Independent failures carry an ID-scoped problem. Shared enumeration and
  authorization failures remain request failures. Missing directory data is
  never represented by a fabricated empty model list.
- Node enrollment binds to the exact recipient, cache generation, recording
  revision and digest. A new enrollment never changes the default. Clearing
  a default is an explicit conditional write. Personal speech is temporary
  from its first storage operation.

## Background catalog refresh and retirement

A Hub checks the platform (even before the first selection), selected remote
sources and those with credentials in the background every 24 hours,
on overdue startup/reconnect and after an authenticated catalog change hint.
The hint has no authority to change settings. An explicit source/get in the configuration flow can fetch a missing or stale
directory. Its optional boolean refresh flag defaults to false. Only an explicit
user refresh sets it to true to revalidate a fresh directory. Cloud Spaces read
the authoritative catalog directly. An ordinary summary never fans out remote reads. Discovery and inference never initiate a refresh.
Node and system catalogs remain local. Successful revalidation grants at most
14 days of use. The deadline is the earlier of verified check time plus
14 days and the publisher’s validUntil. An unchanged response cannot
change the signed-off content, revision or publication expiry. Failures never extend it.

The authenticated /bridge/model/catalog/get takes sourceId and optionally
catalogRevision for a verified local snapshot. Return the complete current
source with retirementOverrides, or {sourceId, catalogRevision, notModified:
true, validUntil} only for the same current revision. Recovery without usable
cached content requests a complete reply. A confirmed revocation takes effect
even if the previous snapshot has time left. Never regress a revocation floor.

retirementOverrides maps retired IDs to RetirementOverride in one source.
Each release retains removed IDs and resolves each chain to its final active
target before publication. Reject cycles, unsupported targets and cross-source
changes. Ordinary removal, failures or missing credentials authorize no switch.
The Hub owns local choices, Lion owns cloud choices. Both apply a verified
rule in background maintenance, preserving preferences and billing. For each
matching choice compare its current revision, source and model, then commit
the new ID, revision increment and overrideNotice together. On a conflict
reread and re-evaluate. Reject the next dispatch of a revoked frozen plan. Never redirect it,
replay a paid request or transfer a personal voice. Each retired ID, including
the start of a compressed chain, must share at least one operation with
a final model that meets the minimum requirements for a use of that operation.
Optional modalities, languages and formats need not be supersets. For each
saved use case independently, Hub and Lion require the target to be selectable
for that purpose. Keep an incompatible choice blocked without a switch notice
or fallback. Request-specific constraints still apply after a switch.

Summary, selection/list and selection/save omit an absent notice and
include an existing notice. Preserve the original
user-chosen ID and name across consecutive overrides, using the ID if a name
is unavailable. The target, reason, catalogRevision and switchedAtMs (actual
commit time in Unix milliseconds) describe the latest change. Keep the notice
on preference-only writes. Clear it when the user chooses another source or
model. Clients cannot submit a notice or an override rule.
