# Retained history reads

Device, general Entity (including Location weather), Widget and Automation activity
history support optional `startAt` and `endAt`, RFC3339 instants with explicit UTC
offsets. The range is inclusive at the start and exclusive at the end. An omitted
bound is unbounded. Invalid timestamps and reversed/equal bounds are BAD_REQUEST.
Range precision is never rounded downward to include an earlier stored second.

These reads return all matching, currently retained records without a public
cursor, quantity limit or an additional latest-100 projection. Storage batching
remains internal. Source-owned write, retention, compaction and expiry policies
are unchanged; erased observations cannot be recovered by a read. Historic reads
never refresh providers or trigger storage compaction/repair. Current state remains
a separate read. Device/Entity timelines preserve trace references and outcomes
while excluding `interface.ui.visibility: internal` capabilities and skipping
command history writes for all non-`full` (`protocol` and `internal`) commands; Widget values retain their original types, including false and null.

Automation activity also accepts the existing `since` duration as a convenient
relative window (up to seven days), mutually exclusive with explicit bounds. Both
forms use the same half-open filtering rule. Without `since`, activity defaults
its start to the Unix epoch and its end to the query time when those bounds are
omitted, returning retained past activity. Activity contains management events,
not proof of ordinary successful execution. Existing response fields remain;
`truncated` is false because this read no longer clips the overview.

`/app/behavior/history/list` requires both `startAt` and `endAt`, returning
`{records: BehaviorRecord[]}` in chronological order. Tenant and Space come from
authorized context, never caller-supplied partition keys. The backend consumes
all storage pages; raw immutable business records are returned without a second
excerpt/truncation policy. No new record is written by this read.

Existing per-domain Full/Essential output units and projections remain. Full
Device/Entity timeline and behavior timestamps are milliseconds; Full Widget
history timestamps remain seconds. Essential displays explicit time fields in
the authorized Space Home timezone. Numeric business values are not timestamps.
