# Media session Facade (`media-session-v1`)

Live media sessions (camera live video, audio listening and two-way talkback)
use dedicated App Facade endpoints instead of exposing `interface.ui.visibility:
internal` device WebRTC or RTSP capabilities to external callers.

## Targets and authority

| Target | Routing | Authorization | Business recording |
| --- | --- | --- | --- |
| `/app/media/session/describe` | `spaceMode` (Hub-authoritative) | `spaceRead` | Excluded |
| `/app/media/session/prepare` | `spaceMode` (Hub-authoritative) | `spaceWrite` | Excluded |
| `/app/media/session/open` | `spaceMode` (Hub-authoritative) | `spaceWrite` | Excluded |
| `/app/media/session/candidates/add` | `spaceMode` (Hub-authoritative) | `spaceWrite` | Excluded |
| `/app/media/session/candidates/get` | `spaceMode` (Hub-authoritative) | `spaceWrite` | Excluded |
| `/app/media/session/close` | `spaceMode` (Hub-authoritative) | `spaceWrite` | Excluded |
| `/app/playground/media/session/describe` | `hub` | `spaceRead` | Excluded |
| `/app/playground/media/session/prepare` | `hub` | `spaceManage` | Excluded |
| `/app/playground/media/session/open` | `hub` | `spaceManage` | Excluded |
| `/app/playground/media/session/candidates/add` | `hub` | `spaceManage` | Excluded |
| `/app/playground/media/session/candidates/get` | `hub` | `spaceManage` | Excluded |
| `/app/playground/media/session/close` | `hub` | `spaceManage` | Excluded |

These endpoints are direct authenticated client traffic. They are not registered
in Agent, MCP, Messaging, prepared-action or household business-recording
catalogs. SDP payloads, ICE credentials and opaque `sessionHandle` tokens must
never be written to household behavior recording or command history.

## Single authoritative lifecycle

Every client (Web, Desktop, Mobile, MeowPod, Playground console) follows one
uniform protocol without branching on provider preparation support or internal
WebRTC command families:

1. **`describe`** (on demand, no session allocation): accepts `{deviceId,
   streamId?}` and returns `{available, sources?, supportedReceiveMedia?,
   supportedSendMedia?, audioDuplexMode?, supportsVideoTranscode,
   candidateMode}`. Internal transport names, RTSP locators and provider
   preparation flags are never returned.
2. **`prepare`** (**mandatory**): accepts `{deviceId, requestId, streamId?,
   forceVideoTranscode?, videoMaxWidth?, videoMaxHeight?, videoMaxFrameRate?,
   videoTargetBitrateBps?, videoMaxBitrateBps?}`. `requestId` is a
   caller-generated idempotency key for this session attempt so a lost response
   can be recovered safely under the same caller authority. Hub reserves one
   authoritative lifetime in its bounded `media_sessions` registry, selects the
   best available internal transport family from execution support `S` (Camera
   enhanced when associated and eligible, otherwise native), transparently runs
   provider preparation when supported, and **immediately returns an opaque
   `sessionHandle`**, optional `configuration` (`RTCConfiguration`), optional
   `dataChannel`, `candidateMode` and known direction metadata. Abandoned
   preparations are reclaimed by bounded TTL.
3. **`open`**: accepts `{sessionHandle, offerSdp}` and returns `{answerSdp,
   outputVideo?}`. The handle binds `(tenant, space, target, owner, caller or
   authorized recipient, lifetime)`; the offer is immutable for that attempt.
4. **`candidates/add`**: accepts `{sessionHandle, candidate, sdpMid?}` and may
   run concurrently with `open` so sources that require client ICE before
   answering never stall. Empty `candidate` marks end-of-candidates.
5. **`candidates/get`**: accepts `{sessionHandle, index}` (zero-based cursor)
   and returns `{candidates: [{candidate, sdpMid?}]}` without consuming remote
   candidates.
6. **`close`**: accepts `{sessionHandle}` and idempotently terminates the
   original owner lifetime without rediscovering or reselecting a replacement
   owner. Unknown or already-closed handles return `{closed: false}` without
   dispatching to any active replacement.

## Identity separation, Cast handoff and Cloud routing

- Twin UID (`deviceId` on `/app/media/session/*`), Playground provider-local
  device ID (`deviceId` on `/app/playground/media/session/*`), provider session
  ID, AppClient Cast session ID and opaque `sessionHandle` are distinct values.
- During `castStream` / `cameraCastStream` handoff, Core issues a
  recipient-authorized `sessionHandle` before `basic.app.command.prepareWebrtcSession`
  and delivers it alongside `deviceId` (replacing the retired internal
  `sourceCapability` field). The receiving AppClient uses that handle for ICE
  continuation and `close` on `/app/media/session/*`. Decoder-failure recovery
  creates a fresh lifetime via `prepare` using `deviceId` and
  `forceVideoTranscode: true`; an old handle never authorizes a replacement
  automatically.
- Lion forwards `/app/media/session/*` statelessly using `spaceMode` routing
  while preserving the authenticated caller principal and rejects unsupported
  Cloud-owned media targets without creating a cloud session registry.
  Space-authenticated Pod traffic stays local to the Space Hub.
- `/app/playground/media/session/*` shares the exact request/response payloads
  and lifetime rules through a dedicated Playground management target adapter,
  allowing pre-onboarding simulator media preview by provider-local `deviceId`
  without inventing a Twin or permitting generic invocation of `internal`
  capabilities.

## Structural dashboard eligibility (`mediaEligibility`)

Batch Device, Entity and Card metadata reads may include optional
`mediaEligibility: {liveVideo?, listenAudio?}` derived from internal execution
support `S` and cached authoritative facts without triggering provider probes.
Omitted fields mean unknown; clients confirm exact source-specific directions
through `describe` or `prepare`.
