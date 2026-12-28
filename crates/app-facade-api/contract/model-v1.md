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
