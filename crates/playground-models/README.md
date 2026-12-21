# mhome-playground-models

Deterministic device fixtures, capability projection, observed-state updates and
command handling for the MeowLink Playground HTTP Provider.

The registry includes sensors and controls, lighting, locks and covers, air and
alarm devices, laundry and kitchen appliances, vacuum and consumables, water
systems, energy management, media controls and camera controls/detections.
`known_model_ids` lists the models and `capabilities` declares each model's native
capabilities. The RGB dimmer applies a fixed turn-on brightness only on an off-to-on
transition. Its default and restore modes retain the last brightness. The
deadbolt reports its sound setting without accepting volume writes. The configurable lock accepts
volume writes and reports operation attempts independently of bolt state. The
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

Normal switching stores separate on and off fades. Light output changes immediately in this fixture.
Shade and garage devices accept in-flight destinations, remaining time and faults as observations.
Stopping clears the destination and retains current position and active faults.

Lighting presets and effects are mutually exclusive. Saved startup settings
do not change current output or normal turn-on behavior. Stream playback simulates
track and timeline changes without fetching media. The infrared fixture stores a
pending command only after a matching `captured` observation. Sending a command
records the emission without changing a simulated appliance.

The controls camera supports device-scoped motion regions and privacy masks.
Select the native ID from `data.videoZones` as `zone` in HTTP requests. Only
enabled motion regions produce detection events. Deleting a region invalidates
its ID, even when a later region reuses the name.

Power-adjustment and motion hold time advance explicitly through `advance_simulated_time`.
The HTTP Provider exposes this as the authenticated `advanceTime` operation with
`deviceId` and `payload: {"seconds": 30}`; it does not change the system clock.
Commands that initiate work do not fabricate successful job completion or measured
feedback. Tests can supply observations or advance the fixture clock.

Oven and microwave observations keep the running program independent from the
selected mode. New tasks discard stale estimates. Microwave `addTime` accepts a
positive whole-second Duration on a running or paused task and updates both
the remaining time and cooking setting. It preserves a pause and invalidates
prior progress and finish estimates.

`playground.camera.controls.v1` remains a controls/detection simulator.
`playground.camera.media.v1` declares real RTSP, native WebRTC, snapshots and
microphone recording. Its backend-dependent observations and commands deliberately
fail in this pure library; the Playground HTTP runtime supplies them. Runtime-only
values are omitted from static `capabilityData`, rather than inventing a URL,
session, recording state or artifact. The media model exposes software privacy,
mirror/flip, viewport and microphone controls; it does not claim mechanical PTZ,
night vision or two-way audio.

The Sensor Station exposes independent rain and freeze sensitivity levels.
The Alarm Device reads and writes separate high and low temperature thresholds.
Select one alarm for reads, observations and subscriptions. A threshold change
does not simulate an alarm. Completion and stop reports expire stale active
programs, phases and estimates while retaining explicit final measurements.

The capabilities test checks every model against the reviewed rows in
`tests/registry.txt`. Keep one sorted row per capability, with all supporting
model IDs in lexical order. Exercise every deterministic command with a valid
request, supply required read selectors and inject valid events. Media runtime
operations are exercised separately by the Harness media fixture.
