# mhome-playground-models

Deterministic device fixtures, capability projection, observed-state updates and
command handling for the MeowLink Playground HTTP Provider.

The registry includes sensors and controls, lighting, locks and covers, air and
alarm devices, laundry and kitchen appliances, vacuum and consumables, water
systems, energy management, media controls and camera controls/detections.
`known_model_ids` lists the models and `capabilities` declares each model's native
capabilities. Settings and operating feedback remain separate. Reportable choices
can include values that cannot be selected by commands. Invalid compound updates
leave the fixture unchanged.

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

Camera fixtures implement controls and detection reports. They do not advertise
RTSP sources, WebRTC sessions, snapshots or microphone recording without a real
media backend. The Integration Playground schema test accounts for the remaining
media capabilities explicitly; adding an override alone is not an implementation.
