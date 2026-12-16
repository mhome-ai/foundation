# mhome-playground-models

Deterministic device fixtures, capability projection, observed-state updates and
command handling for the MeowLink Playground HTTP Provider.

The registry includes sensors and controls, lighting, locks and covers, air and
alarm devices, laundry and kitchen appliances, vacuum and consumables, water
systems, energy management, media controls and camera controls/detections.
`known_model_ids` lists the models and `capabilities` declares each model's native
capabilities. The RGB dimmer applies a fixed turn-on brightness only on an off-to-on
transition. Its default and restore modes retain the last brightness. The
deadbolt reports its sound setting without accepting volume writes. The
thermostat screen unit is independent of measured and target temperatures.
Settings and operating feedback remain separate. Reportable choices
can include values that cannot be selected by commands. Invalid compound updates
leave the fixture unchanged. State writes reject unknown fields and invalid values
before committing; numeric commands reject out-of-range inputs rather than silently
clamping them. Related state changes are reported alongside the commanded state.

Use `project_state_request` and `project_discovery_request` for parameterized
queries, including consumables and power-adjustment checks. Subscriptions must
preserve the same selection. Vacuum map JSON is a private Provider result;
the Playground Core adapter stores it through the existing Artifact service and
returns the canonical File reference using the selected Device's identity.

Power-adjustment time advances explicitly through `advance_simulated_time`.
The HTTP Provider exposes this as the authenticated `advanceTime` operation with
`deviceId` and `payload: {"seconds": 30}`; it does not change the system clock.
Commands that initiate work do not fabricate successful job completion or measured
feedback. Tests can supply observations or advance the fixture clock.

`playground.camera.controls.v1` remains a controls/detection simulator.
`playground.camera.media.v1` declares real RTSP, native WebRTC, snapshots and
microphone recording. Its backend-dependent observations and commands deliberately
fail in this pure library; the Playground HTTP runtime supplies them. Runtime-only
values are omitted from static `capabilityData`, rather than inventing a URL,
session, recording state or artifact. The media model exposes software privacy,
mirror/flip, viewport and microphone controls; it does not claim mechanical PTZ,
night vision or two-way audio.
