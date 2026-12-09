# Node BLE Transport Contract (`v1`)

MeowCore owns the unified local BLE transport framework and mediates all BLE
access through Space-bound `ble-relay` Nodes (co-located Host or edge firmware).
Native Plugins consume BLE exclusively through `/node/ble/v1/*` over their
authenticated Node-to-Core WebSocket connection and never connect directly to
`ble-relay` data sockets.

## Targets & Envelopes

- RPC requests (`NODE_REQ` -> `NODE_RESP`, `control` must be absent):
  - `/node/ble/v1/scan`
  - `/node/ble/v1/open`
  - `/node/ble/v1/op`
  - `/node/ble/v1/close`
- Async events (`HUB_DATA`, `control` must be absent, pinned to the caller's exact connection revision):
  - `/node/ble/v1/event`

All RPC payloads use `RuntimeRequest<T>` (`version: "v1"`) and
`RuntimeResponse` (`version: "v1"`, `OperationResult`). Async events use
`RuntimeRequest<BleEvent>` (`version: "v1"`).

## Security & Lifecycle Invariants

1. MeowCore derives `(tenantId, spaceId, nodeType, nodeId)` and source
   `connectionKey` exclusively from the authenticated Node WebSocket transport.
   Requests lacking an authenticated `connectionKey` fail closed.
2. Candidates and open BLE sessions belong strictly to the exact source
   `NodeSession` lease. Connection close or replacement irrevocably invalidates
   that lease, tearing down active BLE links and preventing in-flight requests
   from registering resources on a replacement connection.
3. GATT operations execute full-duplex alongside pushed GATT notifications and
   indications (`kind: "value"`). Non-fatal GATT/ATT operation errors
   (`BLE_UNSUPPORTED`, `BLE_VALUE_TOO_LONG`, `BLE_OPERATION_FAILED`) keep the
   session open as long as the underlying BLE connection remains intact, so
   callers can recover from optional attribute reads or unsupported operations
   without tearing down the link. Loss of the underlying BLE link, Relay,
   operation timeout (`BLE_TIMEOUT`), protocol error (`BLE_PROTOCOL_ERROR`),
   buffer capacity (`BLE_BUFFER_OVERFLOW`), or idle/hard lifetime cap terminates
   the session and emits `kind: "closed"`.
4. Relay scan errors preserve structured classification
   (`BLE_RELAY_NOT_CONFIGURED` when zero `ble-relay` Nodes are bound to the
   Space vs `BLE_RELAY_UNAVAILABLE` when bound relays are offline/unreachable vs
   `BLE_RELAY_BUSY` vs `BLE_TIMEOUT`) and never silently degrade authentication
   or binding failures into empty scan results.
5. Standardized error codes: `BLE_RELAY_NOT_CONFIGURED`, `BLE_RELAY_UNAVAILABLE`,
   `BLE_RELAY_BUSY`, `BLE_BUSY`, `BLE_SCAN_LIMIT`, `BLE_CANDIDATE_EXPIRED`,
   `BLE_SESSION_NOT_FOUND`, `BLE_LIMIT`, `BLE_TIMEOUT`, `BLE_LINK_LOST`,
   `BLE_BUFFER_OVERFLOW`, `BLE_UNSUPPORTED`, `BLE_VALUE_TOO_LONG`,
   `BLE_OPERATION_FAILED`, `BLE_PROTOCOL_ERROR`, `INVALID_INPUT`.
