# Playground management

All targets use the normal `FacadeCall` and `FacadeResponse` envelopes and execute
on the selected Space Hub. Reads require Space read access; mutations require Space
management access. Service-only callers cannot use these operations. Requests cannot
supply another Space, an environment, Provider address, credential or arbitrary relay
operation.

The Playground HTTP Provider remains the data owner. Core reads its private,
Space-bound runtime connection record. An environment must already be prepared by
the existing Playground runner/CLI; these routes do not launch a Provider, install
software or create a second environment. No runtime or cloud database is added.

| Target | Input | Result data |
| --- | --- | --- |
| `/app/playground/get` | `{}` | `devices`: complete simulator snapshots, including capabilities, attributes, capabilityData and commandHistory |
| `/app/playground/capability/get` | deviceId, state/data capability, optional payload object | result: the selected simulator state or discovery data |
| `/app/playground/model/list` | `{}` | `models`: modelId, displayName, capabilities, defaultAttributes and capabilityData |
| `/app/playground/device/create` | modelId, displayName, optional attributes object | id assigned by the Provider |
| `/app/playground/device/rename` | deviceId, displayName | success acknowledgement |
| `/app/playground/device/delete` | deviceId | success acknowledgement; removes this simulated device, its subscriptions and command history |
| `/app/playground/state/update` | deviceId, state capability, optional payload object | success acknowledgement; validates and saves feedback without emitting a report |
| `/app/playground/event/trigger` | deviceId, state/event capability, optional payload object, optional updateState (default false) | success acknowledgement; sends validated reports, optionally saving the observation |
| `/app/playground/command/invoke` | deviceId, command capability, optional payload object | result: the simulator's command response, including null for a void command |
| `/app/playground/clock/advance` | deviceId, nonnegative finite seconds | success acknowledgement; advances only fixtures with an explicit simulation clock |

Simulator IDs are Provider-local IDs, not Twin IDs. Capability names are relative
standard names such as `state.lightBrightness` and `command.vacuumControl`. Payloads contain
business arguments only. Management routes (`/app/playground/capability/get`,
`/app/playground/command/invoke`, `/app/playground/state/update`, `/app/playground/event/trigger`)
admit `full` and `protocol` capabilities while rejecting `interface.ui.visibility: internal`
capabilities, and simulator snapshots returned by `/app/playground/get` and
`/app/playground/model/list` exclude `internal` capabilities from `capabilities`,
`capabilityData` and `commandHistory` (Agent/MCP discovery additionally hides
`protocol` capabilities).
Names, fields, ranges and commands are checked by the model before mutation. A
failed compound update has no partial state effects.

Device inventory changes use the existing Playground Integration inventory polling.
Management does not create or remove Twin rows directly. Simulation commands use the
same model implementation as ordinary Integration calls, but do not claim to verify
schema compilation or an end-to-end Automation run. Media-capable models also expose
sources and bounded `protocol`-tier WebRTC signaling through these management routes,
before or after Integration onboarding. Provider-owned session limits and explicit close
remain in effect; management does not create a Twin or delegate these sessions to
the standard device-session registry. Snapshots, audio recordings and vacuum maps
are materialized by Core as Space-owned Artifacts. Management map contents identify
the simulator by its Provider-local device ID; standard capability calls use the
selected Twin uid.

For example, a transient brightness report uses:

```json
{"control":{"mode":"direct","responseDetail":"full"},"input":{"deviceId":"lamp","capability":"state.lightBrightness","payload":{"brightness":42},"updateState":false}}
```

The response is an ordinary Facade success acknowledgement. The stored brightness
remains unchanged. Provider failures and unprepared/unavailable environments remain
errors; callers must not replace them with an empty device list or retry mutations
automatically. Environment credentials and Provider HTTP control addresses are never returned.
