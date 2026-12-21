# Transient internal backend events v1

This is the shared cross-process notice contract. It contains no bus implementation,
subscriber descriptors, remote predicates, client subscriptions, broker credentials,
authorization grants or delivery receipts. Producers publish after a known commit;
an uncertain outcome uses `invalidated`, never a fabricated committed value.

## Envelope and trust

`schema_version=1` is mandatory. `event_id` deduplicates; it provides no order.
`origin` binds a server-selected deployment namespace and process incarnation.
Authenticated transport adapters check that binding independently. LOCAL development
Relay participants retain their original process identity in their authorized cloud
namespace. A receive operation never becomes trusted local publication: origin-only
handlers are selected by the local API entrypoint, never by a flag from this document.

Authority is Account(user_id), Space(tenant_id, space_id) or Tenant(tenant_id).
An account event must not invent a tenant/Space; its consumer resolves its audience.
Space authority on this cross-process wire requires a known tenant. Local-only Core
facts without that binding remain local typed events, not fabricated cloud envelopes.
Host private state observation and local post-apply resource events are not exported
by this catalog. There is no transparent bridge of every internal event.

`visibility` is either shared within the authority or one named user. Account events
require the account owner. Only account, personal catalog and personal Suggestion
notices may use user visibility. This is an exposure constraint, not access permission;
recipients still apply current authorization. An authorized origin projection may
derive member-display invalidations for joined Spaces from a profile change; it
must not forward private account values or assume every field is shared. No profile values, secrets, full App DTOs,
Provider commands or executable payloads travel in the envelope.

`subject_id` identifies the resource whose kind is fixed by the table below.
`changed_fields` names persisted business fields (at most 32 distinct ASCII paths,
1–64 characters from letters, digits, dot and underscore). Empty means this named
resource needs rereading, never every resource in the Space. Changes coalesce by
consumer/authority/visibility/type/subject with union of fields; a whole-resource
invalidation dominates a field subset. Do not coalesce occurrences/actions through
this contract. Deletion is explicit but remains a notice: a delayed deletion cannot
overwrite a later recreation without reading current authoritative state.

`resource_revision` is an optional opaque equality token, not a globally ordered
sequence. `occurred_at_unix_ms` is diagnostic, never an ordering or expiry oracle.
Correlation and causation are optional IDs. Optional keys are present with null;
unknown fields, duplicate JSON keys, additional documents and old aliases are rejected.
All identifiers/revision tokens use 1–128 ASCII letters, digits or `._:-`.
Integers stay within 0–9007199254740991. Receivers reject raw UTF-8 documents over
16 KiB before parsing, including whitespace. Senders use compact JSON.

## Shared catalog

| Event | Authority | Subject |
| --- | --- | --- |
| space_metadata_changed | Space | Space |
| space_location_changed | Space | Location |
| space_preferences_changed | Space | Space |
| space_release_channel_changed | Space | Space |
| space_membership_changed | Space | Affected user/membership |
| user_profile_changed | Account | User |
| agent_identity_changed | Space | Agent identity |
| agent_memory_changed | Space | Agent memory |
| integration_membership_changed | Space | Integration |
| integration_connection_changed | Space | Connection |
| integration_catalog_changed | Tenant, optionally user-visible | Integration/catalog source |
| provider_environment_invalidated | Tenant | Provider |
| bridge_route_invalidated | Space | Connection incarnation |
| user_navigation_changed | Account | Navigation layout |
| widget_inventory_changed | Space | Widget |
| canvas_layout_changed | Space | Canvas |
| card_content_changed | Space | Card |
| canvas_document_changed | Space | Canvas |
| twin_inventory_changed | Space | Entity |
| entity_attributes_changed | Space | Entity |
| automation_definition_changed | Space | Automation |
| suggestion_run_changed | Space, optionally user-visible | Suggestion run |
| suggestion_item_changed | Space, optionally user-visible | Suggestion item |
| group_membership_changed | Space | Group |

Provider-environment and Bridge-route events require `change=invalidated`.
Subscription matching, field-to-fact dependency tables, publishers, authorization,
resource reads and recipient projections belong to their runtime/business owners.
This table defines types; it does not assert implementation of every producer.

## Delivery and recovery

These notices are transient, bounded and best effort. There is no durable outbox,
ACK/retry, consumer-group replay, exactly-once promise or distributed sequencer.
One subscriber failure cannot fail a committed write. Local publication and remote
receipt have separate dispatch entrypoints; only local publication can invoke
origin-only global audience projection. Process observers must tolerate duplicates.

Adapters bound driver queues, ingress, consumer work, bytes and dedup state. A full
data queue cannot discard its own sticky resync-required state. A consumer clears
only the observation generation it captured; a later gap survives. Agent consumers
reconcile on genuine user input, never by invoking a model on a system notice.
Unobserved publisher loss remains accepted. A user input can beat async delivery.

Redis subscriptions may reconnect and signal gaps. Transient publication must not
replay driver-buffered commands on reconnect; isolate it from unrelated KV/Streams
recovery. Relay forwarding is allowlisted/authenticated, not arbitrary topic access.
Permissions remain in the permission owner: accepted old grants expire within
60 seconds of the authoritative read start even when a notice is silently lost.
Caches, delayed refresh, socket queues and physical cleanup cannot extend that grant.

## Conformance

`fixtures/internal-event.conformance.json` is the shared Rust/Java consumer corpus.
Rust and strict AJV execute the shape cases in this repository. `binding_invalid`
cases are shape-valid but require typed semantic rejection. Java consumer validation
and real Redis/Relay behavior are downstream acceptance, not proven by these fixtures.
Cross-identity ACL and independent trusted-origin tests remain runtime obligations.
