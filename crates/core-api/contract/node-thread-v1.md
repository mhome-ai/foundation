# Node Thread Network & Border Router Contract (`v1`)

MeowCore owns the Space-scoped Thread network coordination and credential custody layer.
Thread Border Router Nodes (`nodeType = "thread"`, `coreProtocol = 1`, `bindingCardinality = "multiple"`,
physical `instancePolicy = "singleton"`) attach to MeowCore over their authenticated Node WebSocket
for control and dataset convergence, while carrying runtime IPv6 (OMR prefix / ND6 RA) and
SRP/mDNS Advertising Proxy traffic directly on the LAN.

## Two-Plane Contract Targets

### 1. Native Plugin ↔ MeowCore (`/node/thread/v1/*`)

- RPC requests (`NODE_REQ` -> `NODE_RESP`, `control` must be absent):
  - `/node/thread/v1/status` — sanitized Space Thread network summary, router states, OMR prefixes, and structured problems.
  - `/node/thread/v1/dataset` — Space Active Operational Dataset retrieval, strictly restricted to authorized Core Plugins (`nodeType = "matter"`, `kind = "core"`).

All payloads use `RuntimeRequest<T>` (`version: "v1"`) and `RuntimeResponse` (`version: "v1"`, `OperationResult`).

### 2. Private Core ↔ Thread Border Router (`/thread/v1/*`, `coreProtocol = 1`)

Generic App and Plugin callers are rejected by MeowCore; only Core-internal router calls may invoke:
- `/thread/v1/capabilities` — radio backend (`esp32s3H2Rcp`, `esp32c5Native`, `hostOtbr`), Thread version, feature support, and RCP status.
- `/thread/v1/status` — router attachment/role, sanitized active dataset summary + canonical `datasetDigest`, Wi-Fi/LAN backbone IPv6/OMR/RA state, SRP/mDNS proxy state, mesh counters, and RCP health.
- `/thread/v1/dataset/apply` — Core-serialized dataset application carrying monotonic `(ownershipEpoch, revision)` and explicit `mode` (`joinOrForm` | `forceReplace`).
- `/thread/v1/diagnostics` — sanitized neighbor table, advertised prefixes, and SRP service instance names.
- `/thread/v1/state-changed` (`NODE_DATA`, BR -> Core) — asynchronous router state notifications.

## Security, Convergence & Lifecycle Invariants

1. **Canonical TLV Digest**: `datasetDigest` is the lowercase SHA-256 over the active dataset's TLVs
   sorted strictly ascending by MeshCoP TLV type byte (duplicate TLVs, extended `0xff` lengths, and
   Pending/DelayTimer TLVs are rejected). This guarantees digest parity across Core and OpenThread
   regardless of OpenThread's internal TLV storage ordering. Imported PSKc, if present, must be
   exactly 16 bytes. An included Channel Mask must have one page-0 entry enabling the selected
   channel. Datasets missing PSKc or the mask remain incomplete for Border Router operation.
2. **Serialized Authority & Conflict Safety**: Core serializes Space dataset formation, import,
   replacement, and deletion under a monotonic `(ownershipEpoch, revision)` fence. In `joinOrForm`
   mode, Core and BR never silently overwrite an existing router holding a conflicting dataset;
   divergent routers enter `mismatch` until an operator explicitly confirms replacement or re-import.
3. **Custody Fail-Closed**: Operational dataset raw TLVs (Network Key / PSKc) reside in Core's
   native `SecretStore`, never in plaintext SQLite or logs. Missing custody with retained metadata
   fails closed (`THREAD_CUSTODY_MISSING`) rather than auto-generating a replacement mesh.
4. **Physical Singleton vs. Space Multi-BR**: One Space may bind multiple `thread` Nodes converging
   onto the same Active Operational Dataset; each physical ESP BR binds to at most one Space
   (`instancePolicy = "singleton"`). Unbinding clears the physical BR's local OpenThread NVS while
   retaining the Space dataset in Core; transient Core disconnects leave the LAN Thread mesh running.
5. **Narrow Credential Disclosure**: `/node/thread/v1/dataset` is gated by verified `NodeSession`,
   `PluginKind::Core`, and the explicit consumer allowlist (`["matter"]`). Consumers retain the
   dataset in memory only for active commissioning and never persist or log it.
6. **Standardized Error Codes**: `THREAD_ROUTER_NOT_CONFIGURED`, `THREAD_ROUTER_OFFLINE`,
   `THREAD_DATASET_NOT_READY`, `THREAD_DATASET_MISMATCH`, `THREAD_CUSTODY_MISSING`,
   `THREAD_BACKBONE_NO_IPV6`, `THREAD_RCP_UNHEALTHY`, `THREAD_UNAUTHORIZED`, `INVALID_INPUT`,
   `THREAD_TIMEOUT`, `THREAD_STALE_EPOCH` (older fence or conflicting reuse of a fence),
   and `THREAD_PROTOCOL_ERROR` (invalid or inconsistent router payload).
