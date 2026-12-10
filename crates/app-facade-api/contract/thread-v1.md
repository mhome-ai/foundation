# App Facade Thread Network Contract v1 (`mhome.thread.v1`)

## Overview

The `/app/thread/*` App Facade domain exposes Space-level Thread network status,
border-router diagnostics, managed network initialization, external Active
Operational Dataset import, router reconciliation, and explicit credential
export.

All `/app/thread/*` operations are Hub-authoritative (`ExecutionSelector::Hub`)
and are handled by MeowCore's `ThreadNetworkService` backed by the Space's
local `SecretStore` custody and SQLite `thread_networks` metadata.

## Targets and Authorization

| Target | Policy | Routing | Personal User Required | Delegated (Agent/MCP) | Service Ingress |
| --- | --- | --- | --- | --- | --- |
| `/app/thread/status` | `spaceRead` | `Hub` | No | Allowed (read-only sanitized status) | Denied |
| `/app/thread/diagnostics` | `spaceRead` | `Hub` | No | Allowed (read-only sanitized diagnostics) | Denied |
| `/app/thread/init` | `spaceManage` | `Hub` | Yes | Denied | Denied |
| `/app/thread/import` | `spaceManage` | `Hub` | Yes | Denied | Denied |
| `/app/thread/reconcile` | `spaceManage` | `Hub` | Yes | Denied | Denied |
| `/app/thread/export` | `spaceManage` | `Hub` | Yes | Denied | Denied |

## Security Boundaries

1. **No credential leakage in status or diagnostics**: `/app/thread/status` and
   `/app/thread/diagnostics` return only sanitized dataset summaries
   (`networkName`, `extendedPanId`, `panId`, `channel`, `meshLocalPrefix`,
   `activeTimestamp`, `datasetDigest`, `completeForBorderRouter`) and IPv6/SRP/mesh
   telemetry. They never return `operationalDatasetHex`, Network Key, or PSKc.
2. **Explicit secret export**: Only `/app/thread/export` returns
   `operationalDatasetHex` (canonical lowercase TLV hex). Callers MUST be an
   authenticated personal `ClientPrincipal::User` with `SpaceManage` authority;
   Agent, MCP, Space client tokens, and Service ingress are rejected.
3. **Fail-closed custody**: When Space Thread metadata exists but its
   `SecretStore` entry is missing or unreadable, `/app/thread/status` reports
   `custodyAvailable: false`, `readyForCommissioning: false`, and a
   `THREAD_CUSTODY_MISSING` problem; `/app/thread/export` and `/app/thread/reconcile`
   fail closed instead of silently regenerating credentials.
4. **Conflict-safe convergence**: Automatic convergence on router connect uses
   `joinOrForm` and never silently overwrites a non-empty router holding a
   different canonical `datasetDigest`. Operators explicitly resolve mismatched
   routers via `/app/thread/reconcile` (`action: "applySpaceDataset"`) or
   `/app/thread/import` with `applyToMismatchedRouters: true`.
5. **External Thread Border Router compatibility**: `/app/thread/import` accepts
   any valid Active Operational Dataset TLV hex (including minimal datasets from
   external Thread Border Routers with zero bound MeowLink BRs). When
   `completeForBorderRouter` is `false` and MeowLink BRs are bound, Core refuses
   to push the incomplete dataset to MeowLink BRs while retaining Matter
   commissioning compatibility when zero MeowLink BRs are bound.

## Schema & Conformance

- JSON Schema: `schema/thread.v1.schema.json`
- Conformance Fixture: `fixtures/thread.conformance.json`
