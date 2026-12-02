# Deployment lifecycle controls

`lifecycle.v1.schema.json` defines a separate message on the existing authenticated
Lion/Tiger connection. It is not an Agent command, user permission, conversation,
dispatch, or public Facade endpoint. Portable Agent execution stays unchanged.
Foundation owns the Rust types, schema and shared conformance fixtures; deployment
hosts own the authenticated transport and implementation. This contract alone
does not establish runtime support.

## Commands and terminal responses

| Command | Meaning | Successful response |
| --- | --- | --- |
| `drain_process` | Close all process admission; settle its work and physical writes | `quiesced` |
| `freeze_space` | Close admission only for the identified Space; settle its work and physical writes | `quiesced` |
| `release_space` | Reopen this exact settled pause after durable release authorization | `released` |

Every command may instead return `failed`, with a nonblank diagnostic and a code:
`rejected` (invalid lifecycle/maintenance state), `uncertain_writes` (unknown
physical outcome), or `internal_error` (settlement failed). None authorizes
reopening or clean retirement. There is no positive acknowledgement that means
only "received". Cancelling a task or finishing an HTTP response is not quiescence.

```json
{
  "version": 1,
  "agent_session_id": "agent-session-3",
  "request_id": "control-42",
  "payload": {
    "type": "freeze_space",
    "maintenance": {
      "tenant_id": "tenant-home",
      "space_id": "home",
      "operation_id": "maintenance-7",
      "generation": 7
    }
  }
}
```

A successful reply copies the version, session and request IDs and sets
`payload` to `{"type":"quiesced"}`. A later release has a fresh request ID and
the same maintenance identity; its reply is `{"type":"released"}`. A process
drain carries no Space or maintenance identity and permanently closes that
process incarnation. A Space release cannot revive a draining process.

## Binding and ordering

Hosts authenticate the connection before accepting any control frame. Session IDs
are assigned by the host, not trusted from incoming JSON. Both endpoints verify
the active connection when receiving a command or response. An old connection's
request/reply cannot complete a new connection's drain, even if request IDs match.
The Rust `validate_for_session` and `validate_response_to` helpers perform these
binding checks given the host's current authenticated session ID.

Request IDs are unique within a session and identify an immutable command.
Receivers reject reuse with different contents. Repeated identical commands are
idempotent: they observe the same pause/drain; they do not reset cancellation or
uncertainty. Senders retain the exact pending command for response validation;
unsolicited/late replies do not create new successful operations.

The authority persists the Space freeze before collecting participating nodes.
Receivers enforce tenant, Space, operation and generation together. Generations
are positive integers no larger than 9007199254740991, so JSON consumers can
compare them exactly. They identify a durable maintenance generation, not a
timestamp or count of control deliveries. An older/conflicting operation cannot
release a newer pause. A newer generation never discards unsettled work or unknown
outcomes from an earlier one. Release requires durable authorization and a settled
matching pause; local wire validation alone supplies neither.

Timeout, failed delivery, connection replacement and process disappearance are
not clean retirement evidence. Retain the pause and its uncertainty until the
coordinator's defined retry or operator reconciliation resolves it. Control and
storage transports remain alive while receipts and actual writes settle. These
controls do not introduce business replay, rollback, billing recovery, per-write
journals or Redis/Dynamo checks in ordinary warm admission paths.

## Conformance

All object shapes are closed; unknown fields, payload kinds and failure codes are
errors. No `scope_id` aliases or conversation metadata are accepted. The shared
`fixtures/lifecycle/conformance.json` corpus is checked by Rust DTOs and JSON
Schema validators, including the strict JavaScript consumer. Cross-message
correlation and lifecycle ordering are additional host responsibilities, tested
separately from shape. Publish this contract before updating consumer exact pins;
do not introduce local Foundation source fallbacks in Tiger.
