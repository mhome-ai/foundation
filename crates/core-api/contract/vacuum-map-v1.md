# Vacuum map file v1

The [JSON Schema](../schema/vacuum-map.v1.schema.json) defines the opaque payload
of `basic.device.data.vacuumMap.map`. This is a map producer/consumer contract,
not a collection of Integration field types. Providers normalize native maps to
UTF-8 JSON (`application/json`) and publish an immutable FILE Artifact in the
current Space. Raw proprietary map bytes do not satisfy this format. Artifact
references and integrity/retention rules remain owned by the Artifact API.

## Identity and cleaning

`deviceUid` is the runtime device UID. `mapId` is device-scoped, backed by persisted
provider evidence; a confirmed rebuild creates a new identity. `frameId` changes
when origin, axes, orientation or scale changes, including uncertain continuity.
Ordinary occupancy updates, labels and raster cropping with a valid origin do not
change the coordinate frame. Artifact digests identify exact file bytes; no extra
content revision is needed.

Regions have snapshot-local geometry IDs, independent of cleaning selectors.
Optional `areaName` is the exact canonical name in this device's current
`data.vacuumAreas.areas` catalog, only with verified same-map native correspondence.
An absent name means geometry alone cannot select a cleaning target. Pixel labels
do not prove native cleaning IDs. Providers publish a new snapshot when a contained
canonical name changes. Commands still revalidate names against the current catalog;
an old file is not execution authority. Names resolve current targets and may be
reused after removal/rename. There is no system Area resource or Room binding.

## Coordinates and layers

Coordinates are meters, +x right, +y up. Headings are counterclockwise radians
from +x in [0, 2*pi). `originCellCenterM` is the center of cell (0,0); columns
increase rightward and rows upward. Cell (i,j) is origin + (i,j)*resolutionM.
RLE runs are [value,count], expanded row-major; adjacent equal runs coalesce and
sum(count) equals width*height. Occupancy values are 0 unknown, 1 observed floor,
2 observed obstacle/wall and 3 unclassified. Region-label zero is unassigned.

Grid/layer IDs are unique and every reference resolves. Raster masks reference a
regionLabels layer containing the positive label. Region IDs are unique within
the snapshot. Polygon rings repeat their first point; outer rings are CCW and
holes CW. Reject self-intersections, exterior holes and overlapping interiors.

`requiredLayerIds` must exist; unsupported required layer kinds reject the map.
Unknown optional layer kinds may be skipped. Extension JSON is inert data.
Missing layers/statuses mean unreported, not empty. A status is unique by kind:
available requires corresponding usable data; empty requires affirmative absence;
unsupported is a known limitation; unknown lacks evidence; unavailable contains a
scoped problem and cannot coexist with apparently current data of that kind.
Failure of the base map fails the read. Optional layer failures can preserve a
useful map with their diagnostics. A failed read never yields a successful empty
map or silently current cached data.

Consumers validate byte size, schema, global limits, references and geometry
before rendering: at most 32 MiB UTF-8, JSON depth 32, 4096 cells per dimension,
16,777,216 cells across all grids, 16 grids and 128 layers. JSON Schema alone does
not validate cross-references, RLE totals, topology or provider correspondence.
Those checks belong to producer/consumer semantic validators.

## Position and House consumers

Moving robot position is separate `state.vacuumPose`, not baked into static map
geometry. Localized observations require mapId/frameId/xM/yM; map/frame IDs appear
together. Unlocalized/unknown observations omit position and heading. Heading is
optional when localized. receivedAt is source-ingestion time, unchanged by cache
reads; observedAt is optional source measurement time. Communication failure is an
error, not localization=unknown. A pose extracted from an old map retains its age.
Consumers do not overlay stale poses or interpolate through mismatched frames.

House geometry and calibration remain local. A later House consumer binds explicit
house/floor/map/frame identities and a metric-to-floor transform. House coordinates
use +y down; the transform must handle that reflection and the explicit floor scale.
The same transform applies to 2D and the horizontal 3D plane; floor elevation owns
vertical placement. Raster obstacles do not establish architectural walls, wall
height or furniture. Automatic House generation, Room mappings, full House sync,
map management and trajectory streaming are outside this contract.

## Implementation boundary

This package defines the file contract. Provider conversion, semantic validators,
File result plumbing, House calibration persistence and renderers require separate
implementations. A schema validation pass does not establish those runtime paths.
