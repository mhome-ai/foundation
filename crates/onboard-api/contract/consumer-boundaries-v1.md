# Onboarding consumer and cutover boundaries

Status: canonical ownership/acceptance map for the Wave-first migration, not a
registered-route or installed-product capability table. Control/trust/admission
claims have structural conformance; real consumers must satisfy these boundaries.

## Single owners and actual source boundaries

| Fact/interaction | Producing owner | Consuming owner / existing source to change |
| --- | --- | --- |
| Installed root, component identities and role set | Trusted firmware/install configuration | Common C Product validation; Wave root signer uses the actual identity in `meow-wave/sdk/crypto/identity.c` and native private store |
| Generation, exact Plan, binding, pending phase, reset barrier | `meow-onboard/sdk/src/onboard.c`, one protected journal writer | Device role adapters, startup gates, protected status renderer |
| Actual TLS peer/channel and fresh control nonce | Wave carrier/crypto adapter | C ControlGrant/HubControlProof verifier; never a request-supplied verified flag |
| Current Owner approval, one-use challenge and root redemption | New Cloud product authority, reusing `lion/module-service/.../hostauth/HostGrantService.java` CAS and signing-provider patterns | C authority verifier and Core admission; do not extend old User-only Host grants by impersonation |
| Root/signer metadata and live current-key verdict | Isolated platform management/live-signing owners | New common C trust verifier and native atomic store; Client/Core carry opaque messages |
| Client-local LAN/Wi-Fi setup BLE observations and direct selected-Hub route | Native Client connection/discovery owner in `baycat/client` | Owning local Facade; CLI/UI consume defined interaction/status, not per-role writes |
| Relay observations, reservations and physical release | Selected Hub and its authorized BLE Relay Nodes | Scoped Wave discovery and control transport only; Native Client never receives arbitrary GATT access |
| Selected Hub point and fresh control proof | Core `hub_identity_key_manager.rs`, new fixed onboarding-signing purpose | Actual pinned device control; existing generic discovery proof remains unchanged |
| Core transport preparation | Core Wave transport owner | Device control carrier; attachment alone creates no credential candidate |
| Wave candidate, committed record and fresh signed readback | Core `manager/integration/wave/{admission,credentials}.rs` | Device Wave participant/native grant store; exact tuple and candidate private-key possession required |
| Wave private grant and operating protocol access | Wave credential/session owner | Common engine confirms only actual persisted grant + Core committed receipt + authenticated operating key |
| Integration resolution, install and inventory | Core business/Integration owners | Business availability after generic binding; these do not approve onboarding |
| Scoped Hub progress and operating result | Common engine projects the current journal only | Authorized Hub control reads result.get and Wave operating reads binding.get; expose only the scoped operation result |
| User operation rendering | Shared `pallas-cat` operation UI and its native adapters | Current backend facts/input requests only; no App role coordinator |

The Common C engine owns the whole operation; Cloud approval, pairing/TLS/trust
subprotocols and Core's local credential commitment are not competing whole-product
phase machines. Credentials remain in actual protected owners. No authoritative
global Cloud ProductRecord binding table is added; the Cloud approval is per
exact operation, independent of the device's sole Space binding record.

Native local-state/connection protocols remain within Native Client ownership.
Facade backends own product aggregation/outcomes. CLI/SDK/UI may drive their defined
interactive/prepare/commit protocols, but cannot assemble role business writes or
rebuild Full/Essential responses. Full/Essential is caller-selected at the owning
Facade with its authorized display context, including timestamp presentation.

## Required end-to-end cases

| Case | Required result and responsible boundary |
| --- | --- |
| Cold trusted installation, no RTC | Explicit local install saves identity/generation only; no public zero-time Status, no auto initialization on missing/corrupt boot |
| Already-networked standalone Wave | Client discovers locally; direct selected-Hub LAN and Cloud Owner approval; device drives generic admission without Integration prerequisite |
| Initial fixed/dynamic PIN | Actual configured SRP proof and pinned context; wrong PIN never downgrades or creates grant/candidate effects |
| Initial local no-PIN | Physical window required; explicitly weaker active-peer assurance; subsequent authority and operating keys still authenticated |
| All initial business keys retired, no RTC | Same firmware verifies platform transitions/current snapshot, obtains time and proceeds; no firmware-upgrade prerequisite |
| Known cached but now-disabled key | Fresh live verdict is still required; old authority omitted/rejected; unchanged verified material causes no flash write |
| Copied operation/control token or known operation ID | No access without actual caller/channel/root possession and current permission; no anonymous saved Plan/status |
| Wave discovery | [Purpose filtering](wave-discovery-v1.md) before connecting, one selected radio per attempt, independent local/Relay errors, no connection to identify unknown advertisements |
| Wi-Fi first setup | Client direct or protected Client session via selected Hub Relay for standalone Wave; same Plan/pending network action precedes effects; exact Hub through trial interface within 30 seconds after IP; failure discards trial; authenticated same-op LAN handoff precedes roles |
| Configured but offline Wi-Fi | No overwrite fallback; firmware network recovery owns it; removal does not make networking initial again |
| Pure BLE | Selected Hub Relay from discovery onward; protected user pairing/Cloud Start through that Relay, then authenticated Hub session; no phone radio or second grant |
| Pure BLE without a usable Hub Relay | Report unsupported/pending transport honestly; no fake scan success, arbitrary Plugin install or second grant |
| Single-link completion | End the user session, perform Hub admission and read binding.get without another user Start or Observe. An isolated credential commit is insufficient |
| App disappears after accepted inputs/handoff | Device/Core finish while valid authority/carrier exists; App is not the role coordinator |
| Restart, expiry, lost or uncertain reply | Pause; another authorized Client may explicitly retry the same Plan/candidate, without reopening a window; timeout never proves absence |
| Receipt received, crash before operating authentication | Explicitly authorized mode-3 retry repeats the same idempotent `wave.commit`, reads Core's actual committed record for a fresh receipt, then authenticates the same operating key; no new candidate or business replay |
| Standalone confirmed removal | Revoke sole grant, fence stale work, rotate generation, preserve network/other ecosystems; uncertain result stays pending |
| Combined product | Whole-product ownership; component-only unbind rejected by device/Core/Cloud; functions may disable independently |
| Reset interrupted | Persist common reset barrier before cleanup; resume cleanup before old credentials start; roles/root identity and trust rollback floors survive normal reset/upgrade |
| Unknown/uninstalled/unavailable business metadata | Generic binding stays complete; distinguish business states, preserve user names and installation permission |

All seven same-machine/same-firmware nonempty Host/Pod/Wave role sets use one
owner: Host, otherwise Pod, otherwise Wave. Structural role fixtures are not real
Host/Pod/first-Hub product acceptance. Standalone Wave never creates a first Hub.
Future first-Hub owners must finish Cloud data import, durable Cloud handoff and
actual local Hub readiness before dependent Pod/Wave roles, even after the original
physical window expired. Cross-board composition and User Pod/Admin Host changes
are outside this Wave-first cutover.

## Precise removal and retention

At the **first device cutover**, reject the legacy candidate-5 initial bootstrap
and direct window-only `grant.commit` writer. Do not leave them available beside
common authority until final cleanup. Common admission owns the only new grant
path. Reuse the selected SRP/mTLS primitives and actual native storage semantics.

Replace initial Core discovery/enrollment orchestration in
`application/integration/wave_management.rs` and Integration-first completion in
`application/integration/wave_connect.rs` only where superseded. Retain Core's
normal operational discovery/reconnect, BLE Relay routing, candidate persistence,
business execution/subscription, user-approved post-binding Integration install
and useful inventory resolution. Do not delete entire modules based on their name.

The Wave credential record is not the common journal or platform trust store.
No legacy reader, automatic state conversion, dual binding writer, implicit erase
or unrelated NVS repair framework is introduced. Incompatible existing development
state requires the established explicit local recovery/rebuild boundary.

Protocol source, actual consumer wiring, local software acceptance, independent
SDK/Kit builds, supported MCU/radio/storage acceptance, publication and deployment
are separate gates. Publish/verify upstream protocol outputs before changing
consumer registry pins. No capability matrix may infer support from this document.
