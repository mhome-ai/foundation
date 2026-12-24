# Integration UI presentation

`/app/presentation/integration/get` is a read-only App Facade for UI consumers.
Input is `{integrationId}` for one root Integration. Tenant, Space and caller
come from authenticated context; Space read membership is required. Empty IDs,
unknown fields and Provider IDs are rejected; missing Integrations are not found.
This operation is not registered in Agent, MCP or CLI catalogs.

The Space execution authority performs the complete read. Integration names and
icons include the root and every Provider in its visible catalog, regardless of
installation. `typeNames` labels object types; `typeKinds` declares each type as `value`,
`entity`, or `twin`; `groupSupported` indicates type-level group support.
`fieldLabels` maps public request and response paths (for example
`command.powerStartupSetting.request.onOffBehavior`) and Type property paths
(`types.basic.device.AlarmStatus.properties.severity`) to the active Space language.
The owning package supplies the English fallback. Entries without labels are
omitted. Option codes and their labels use the existing option reference contract.
These maps describe the schema, never an instance's active state. `twinNames`
labels the root's applicable production Twin templates, not entity instances.
Developer draft overrides belong to developer tooling, not ordinary App display.
`capabilities` uses the shared CapabilityDescriptor with effective merged
`visibility` (`internal` > `protocol` > `full`, inheriting canonical parent
restrictions: `full` or `protocol` on client views; `full` only in Agent/MCP
discovery). Capabilities marked `interface.ui.visibility: internal`, along with
their `fieldLabels` and `optionLabelRefs` entries, are filtered out of external
presentation responses. Generic UI capability lists hide non-`full` descriptors.
No scripts, entity instances, live states or connection data are read.

The optional display maps are omitted when empty. For state, event, data,
command and named object fields, look up the exact field path in
`optionLabelRefs` (same paths as `fieldLabels`, e.g.
`data.vacuumAttributes.response.supportedModes`). Use that opaque reference
to index `valueOptions`. Each referenced canonical or composite vocabulary
appears once per response as a list of distinct `{value, title}` pairs sorted
by code in Unicode scalar order. Titles use the Space language, then English,
then the original code. Missing metadata or unknown values display the
unaltered code. Never infer supported options from this display map. Render
only observed or explicitly advertised values and submit only original codes.
Refresh presentation on language or schema changes. No provider reads occur.

Other collections are always present and empty when the model has no corresponding
metadata. Optional empty names/icons are omitted. Upstream failures propagate;
existing metadata cache refresh policies remain in effect. No installation,
entity synchronization or business writes are performed.

UI sends `control: {mode: "direct", responseDetail: "full"}` and receives
`{status: "success", data: ...}`. Essential retains the same business fields in
YAML `data`; this interface has no separate field reduction. Mutating control
modes are not supported. SDK indexes the capability array by full ID for UI use.
