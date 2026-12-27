# Agent model settings

The Space owns its catalog and selections. A Hub can use platform, BYOK,
node and system providers in one Space. Cloud Spaces use platform providers.
Test Spaces cannot execute platform requests. Space mode continues to locate
the Agent, conversation history and approvals.

## Reads

All targets below are relative to `/app/agent/llm/`. Empty input is `{}`.

| Target | Input | Result |
| --- | --- | --- |
| `summary` | Empty | Providers, grouped models, effective mappings and use cases |
| `provider/list` | Empty | Allowed providers and their models |
| `provider/get` | `provider` | One provider and its models |
| `mapping/list` | Empty | Effective mappings and use cases |
| `usage` | Optional reporting dates | Hub usage, unavailable in a cloud Space |

The separate `/app/agent/credit/usage` reads platform debits. Provider
`channel` is platform, byok, node or system. Its `billing` is credits,
provider or none. The same fields on each selection describe its cost and
execution. Unknown values may be null. The selected provider and model stay
visible when unavailable, with `ready: false` and a reason.

Every model includes `selectableUseCases` with the actual purpose IDs, including
Suggestion separately from Chat. The Space owner computes eligibility from the
adapter, model, language and credential profile. Credential presence and current
readiness are separate. Request-specific capabilities (such as tools for Pod
submission) are checked by the caller's admission path.

Hub owns Node and system catalog entries. Mapping reads evaluate selected targets
only. An unavailable remote catalog does not suppress local choices. Summary
and provider list expose `catalogProblem` and a partial warning for a failed
cloud source. Affected selections keep their identity, revision and known billing
and report a scoped problem. Authorization and shared storage failures propagate.

Local configuration exposes credential presence and readiness separately.
Never return secrets. Provider metadata, generation controls and model
capabilities describe the catalog, independent of credential ownership.
Full returns the public DTO. Essential uses the shared YAML projection.

## Changes

Only a user's explicit `mapping/save` sets one concrete provider and model
for a use case. Supply `expectedRevision` (zero for a new selection) and the
desired generation overrides. A stale revision fails. Reading, authorizing,
changing language, or updating the catalog cannot replace any model.
Suggestion can copy a concrete Chat choice once. Subsequent Chat changes
have no effect. No selection, invalid controls, lost access or an unavailable
target must fail that use case without invoking another model.

`provider/credential/save`, `provider/credential/delete` and
`provider/auth/{start,complete,status,cancel}` manage Hub provider access.
They never configure model selections. Automated callers may read selections
and offer the user a handoff to credentials settings.

## Personal voices

`tts/voice/list`, `tts/voice/enroll`, `tts/voice/default/save` and
`tts/voice/preview` require a personal user and a Hub. List reads the current
TTS target, feature availability and enrollment status without transferring
audio. List identifies the current capable binding with `nodeId` and an opaque `bindingRevision`. Enroll requires
an explicit request ID and the same `expectedBindingRevision`. A changed binding requires
a fresh read. A capable model must supply a nonempty opaque
`personalVoiceCacheRevision` in its internal metadata. It changes on cache loss
or reset and must never be reused for a new cache. Stale receipts cannot
authorize synthesis or replace explicit enrollment. Save checks the default
revision and accepts an explicit null person to clear. Preview is temporary.
Selecting a person requires their current decimal-string voice revision and
consent. Every mutation checks the selected TTS mapping revision. An
unavailable or revoked personal voice must fail closed.

Only a model advertising personal voice support can receive a preparation
request. The selected Node reads the recording in order on the authenticated
connection via `/llm/tts/voice/sample/read`, starting at offset zero. Each
response contains at most 64 KiB before base64 encoding. Advance by the
decoded length until EOF. The opaque URI expires with the operation or after
50 seconds, whichever is sooner. No retries, other sessions or general
artifact access are permitted. Preparation must consume the full recording
and acknowledge the same model and voice identity. Purge is idempotent.

A personal default applies to all authorized Space speech callers, including
devices and automations. The existing consent, mapping and voice revision are
checked for every synthesis. Personal audio output is temporary. Loss of the
node cache requires a new explicit enrollment. Never transfer samples on a read
or retry a failed synthesis with a different voice.

Independent catalog read failures keep the affected provider, mapping or
person with an ID-scoped problem and return partial with warnings. Missing
catalogs omit model groups and counts. Known configuration failures are
reported through readiness. A revision of -1 denotes invalid stored version
metadata and cannot be used to save. Zero denotes an absent mapping only.
