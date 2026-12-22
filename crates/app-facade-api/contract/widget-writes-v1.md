# Widget writes

Widget create and configuration Facades are shared by UI, Agent, CLI and MCP.
Creation requires displayName; description may be omitted. A supplied description
must remain nonblank. Existing text value inputs remain supported. All public
Widget inputs use canonical camelCase field names only (`widgetId`, `dataType`,
`locationId`, `unit`); legacy snake_case or generic `id` aliases, unknown fields,
explicit `null` reference/control fields, and explicit empty `clearFields: []` are
rejected.

## Data Widget unit preference and configuration updates

NumberUnit Data Widgets (`Duration`, `Temperature`, `TemperatureDiff`, `Weight`,
`Length`, `Speed`) accept an optional persistent `unit` preference using canonical
unit codes for that family (`ms|sec|min|hour|day`, `C|F|K`, `dC|dF|dK`,
`g|kg|mg|oz|lb`, `m|cm|km|mm|inch|foot|yard|mile`, `kmh|mph`). Supplying `unit` on
non-NumberUnit types or with an unrecognized/cross-family code is rejected.

- Standalone `/app/widget/data/create`, `/app/widget/data/config/update`, and
  Dashboard `/app/dashboard/card/widget/create` all support `unit`.
- On sparse config update, omitting `unit` preserves the existing preference;
  `clearFields: ["unit"]` removes it. Supplying and clearing the same field (`min`,
  `max`, `step`, `unit`) in one request is rejected, and `clearFields: []` is
  rejected.
- Convertible bounds (`min`/`max`) and typed `options` within the same unit family
  are compared as normalized physical quantities; updating `unit` never relabels an
  existing stored numeric quantity without conversion.
- Client and Pod unit precedence: current typed value's unit -> configured `unit`
  preference -> deterministic family default (`min`, `C`, `dC`, `g`, `cm`, `kmh`).

## Circadian configuration idempotency

`/app/widget/circadian/create` and `/app/widget/circadian/config/update` require a
non-null, nonblank `operationId`. Both Local and Cloud compute a canonical sparse
request digest covering operation kind, target identity, and every explicitly
supplied configuration and control field (including `offset` and `multiplier` with
explicit presence), excluding resolved location contents, current merged state,
computed values, deadlines, and revisions. Terminal operation receipts are retained
per operation alongside permanent Widget-level cancellation tombstones and transfer
portably between Local and Cloud Spaces.

## Data runtime values

`/app/widget/data/update` accepts widgetId and exactly one non-null input:

- value: a text-encoded scalar, for example "false" or "25C".
- values: an array of text-encoded values, including an empty array.
- typedValue: typed JSON, for example false, 0, [], or
  {"_type":"Temperature","value":25,"unit":"C"}.

Explicit typedValue:null is rejected; clearing is a separate Automation capability.
The stored definition determines type, scalar/array shape, options and bounds.
Object selections are restricted to stored Automation candidates. Only their type
and UID identify a candidate; stored business fields replace caller-supplied fields.
Both text and typed inputs use the same manager, write constraints, history and events.
The request never changes configuration, visibility or ownership.

## Circadian runtime controls

`/app/widget/circadian/runtime/update` accepts widgetId and at least one of curve,
offset, multiplier. Unknown fields and explicit null controls are rejected.
Curve must identify an existing schedule; offset must match the stored data type;
multiplier must be finite. Updates retain existing manual adjustment timing and
recompute the current and next values. Automation-owned parameters are operable.
Visibility, owner, name, location and schedule definitions remain unchanged.
This is a direct operation, independent of prepared definition edits.

Data value updates, Button triggers, Circadian runtime controls and delete return
an acknowledgement: {"status":"success"}, without business data.
Create/configuration responses retain action, widgetId, type and displayName.

## Deletion

`/app/widget/delete` retains the required explicit safe flag. The UI passes false
to preserve its previous deletion behavior. This migration does not change the
shared safe=true protection for Widgets referenced by Automations.

After validation, Local Core executes same-database Widget deletion atomically
in a single SQLite transaction (and retains `pendingDeletion` read and
continuation support for synced Cloud state). Cloud marks each Widget
`pendingDeletion: true` before cascading cross-table cleanup. A pending Widget
remains readable and rejects controls, edits and new Automation or Dashboard
references. Its list/detail projections carry `pendingDeletion: true`. Call the
same delete endpoint with the original IDs to finish a pending Cloud deletion.
Missing IDs are already complete. A validation failure leaves unstarted Widgets
available.

All legacy public /widget/* request Controllers and retired internal
/dispatch/widget/{list,listDefault,batchGet,update} routes are removed.
/widget/reportUpdate is a push event carrying canonical `spaceId`, and internal
Automation widget dispatch retains its own role.
