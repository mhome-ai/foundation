# Formal Person profiles

Space members use the current Space execution side for profile operations. Cloud Spaces
have no local face recognition or local voice biometric data. The member directory, face
clusters, local voice assets, and the Person entity have distinct views.

| Direct target | Execution | Input | Result |
| --- | --- | --- | --- |
| `/app/person/list` | SpaceMode | ProfileListInput | All formal profiles (`known` and `virtual`) in ascending ID order. The input is an empty object. |
| `/app/person/me` | SpaceMode | ProfileMeInput (empty object) | ProfileMeOutput, the current membership’s formal Person EntityRef. |
| `/app/person/batch-get` | SpaceMode | ProfileBatchGetInput | One complete profile receipt per distinct ID in first-request order. Require a non-empty `ids` array of canonical IDs with no count limit. |
| `/app/person/create` | SpaceMode | ProfileCreateInput | ProfileWriteOutput with a fresh ID and revision 1. Optional `kind` (`known` default, or `virtual`, immutable after creation) and `aliases` (0–16). No membership or recognition data is attached. |
| `/app/person/rename` | SpaceMode | ProfileRenameInput | ProfileWriteOutput. Require the current revision. A real change advances it once and refreshes all associated face groups. |
| `/app/person/update` | SpaceMode | ProfileUpdateInput | ProfileWriteOutput. Require the current revision and at least one mutable field (`name` and/or `aliases`). `kind` is immutable after creation. |
| `/app/person/delete` | Cloud | ProfileDeleteInput | ProfileDeleteOutput with the deleted ID. Cloud coordinates admission checks and forwards to the active Hub for local Spaces. Requires the current revision and an unbound formal profile without face groups (`PERSON_HAS_FACES`) or a voice asset (`PERSON_HAS_VOICE`). External references are neither checked nor rewritten. |
| `/app/person/voice/get` | Hub (personal user only) | VoiceGetInput | VoiceGetOutput with the current voice state `revision` and the local asset in `voice` (`VoiceAssetView` or `null`). |
| `/app/person/voice/save` | Hub (personal user only) | VoiceSaveInput | VoiceAssetView. Requires the last observed voice state `expectedRevision`, including on first save and re-creation. Accepts a canonical Artifact v5 stored `AUDIO` `audioUri` in the same Space (no inline base64), strictly verifies decodable uncompressed PCM / IEEE-float WAV (`audio/wav`, 3–30 s, <= 10 MiB), stores a dedicated durable internal-only `MAN_STD` Artifact, and advances the monotonic voice revision. |
| `/app/person/voice/consent` | Hub (personal user only) | VoiceConsentInput | VoiceAssetView. Updates explicit local/cloud synthesis consent flags against `expectedRevision`. |
| `/app/person/voice/delete` | Hub (personal user only) | VoiceDeleteInput | VoiceDeleteOutput. Deletes the Person's voice asset against `expectedRevision` and removes the underlying managed Artifact; voice revisions stay monotonic across deletion. |

The input and resource definitions are in [the Person schema](../schema/person.v1.schema.json).
List and batch-get follow [independent reads](resource-read-failures-v1.md) and return `items`
with `requestedId`, `found` and `resource` (Profile) or `reason` and any `problem`.
Both return the same complete public fields without pagination. Validate the entire
selection before reading. Confirmed absence is `not_found`. Keep a separate
`unavailable` receipt for each unreadable profile. If all lookups are unavailable,
return an error with per-item details. Authority and failed shared enumeration fail the request.

`kind` distinguishes physical formal profiles (`known`, eligible for Space membership binding
and face groups) from non-physical personas (`virtual`, ineligible for membership binding and
face groups, eligible for local voice assets). `kind` is immutable after creation. `aliases`
holds 0–16 trimmed non-empty display labels (each 1–80 Unicode scalar values), unique ignoring
case within the profile and never duplicating `name`. `member` indicates a current admission
link and grants no access. `hasFaces` means at least one local face group exists. `hasVoice`
means a local voice asset exists on the active Hub (always `false` on Cloud Spaces). None of
these fields establishes an identification.

The profile excludes account identifiers, join keys, images, voice audio URIs, transcripts,
and short codes. Names use 1–80 Unicode scalar values without surrounding whitespace. Formal
names are unique ignoring case within one Space. System-generated names use the first free
numeric suffix starting at 2. Never bind by name. Revisions are canonical positive decimal
strings in signed 64-bit range. Assign reviewed face groups only to existing physical `known`
formal profiles (`virtual` profiles are rejected). Temporary strangers can appear in
observations and history, but are never selectable as fixed rule subjects. No face archive
may recreate a missing formal profile. A delete requires current roster evidence. Offline
deletion is unavailable. An external rule may continue comparing a deleted ID or lose its
reference image.

Me requires the authenticated user in this Space. Delegated Agent calls also require
an App personal conversation or Messaging direct chat. Group, background and shared
actors cannot act as a person. Resolve the current membership binding without
creating or changing it. Missing bindings fail with PERSON_BINDING_UNAVAILABLE.
Never infer a person from name, client, account owner or an old membership.
Persist the returned reference for an explicit choice, never a dynamic me alias.

## Local face groups

`/app/person/clusters/list` returns ClusterPage. Each enumerated group ID
appears exactly once as requestedId. A complete card has found=true and
resource.id equal to requestedId. An unreadable card has found=false,
reason unavailable and problem.details.requestedId equal to requestedId.
Return partial with one warning per unavailable group even for a page of
entirely unavailable groups. Derive nextCursor from the last enumerated
group when another page exists. Shared enumeration failures fail the request.
An unavailable item provides no evidence for assignment or deletion.

## Local voice assets

Read the voice state before saving. Its decimal string `revision` is initially
`"0"`, equals the current asset revision when present, and advances on deletion
even when `voice` becomes null. It is independent of the profile revision.
An outdated write fails with `PERSON_REVISION_CONFLICT`. Read the new state and
confirm the action again. Never automatically replay an old consent decision.

If a row is unreadable but its owner, managed reference and current revision
can be independently verified, the read fails with details containing
`reason: PERSON_VOICE_DAMAGED`, `personId` and `revision`. Use these details only
to offer an explicit, revision-checked removal. Never treat a failed read as
a free slot. When ownership cannot be verified, no recovery revision is given.
Hub maintenance can rebuild derived WAV metadata from the same verified
artifact. It advances the revision and never invents consent or a transcript.

Voice assets are strictly Hub-local biometric reference materials managed through
`/app/person/voice/{get,save,consent,delete,transcribe}`. The Space-level
`/app/person/voice/gate/get` returns `enabled` and the nonnegative integer
`revision` even without recordings. To change the gate, send `enabled` and
`expectedRevision` to `/app/person/voice/gate/set`. On conflict, read it again
before asking for another decision. Speaker identification requires separate
voiceprint consent. The Space switch cannot grant it.

Every voice endpoint requires SpaceWrite and a direct
authenticated personal user (`ClientPrincipal::User`); Space-bound client tokens, Agent
delegation, MCP tools, and service ingress are rejected, and voice endpoints are never
projected into household recordings. Managed voice Artifacts stay pinned to Hub internal storage, are protected from generic
`/app/artifact/delete` and client creation-ID spoofing, cannot cross cloud-mediated
Artifact delivery bridges, and are rejected by external cloud ASR transcription providers.
Local face-library reset (`/app/person/reset`) does not remove voice assets; only explicit
`/app/person/voice/delete` or full Space data purge removes them.
