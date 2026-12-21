# Local Composite action host v1

This host module extends the [JavaScript v1 execution contract](../crates/script-api/contract/javascript-v1.md).
It uses the existing ScriptRef, ScriptValue and ScriptError wire formats.
It does not add an Automation permission or a client transport.

## Operation

The SDK exposes `invokeDependency(capabilityId: string, params: ScriptObject = {}): Promise<Value>`.
The native import is `call("composite.invokeDependency", [{capabilityId, params}])`.
There is exactly one object argument with those two fields. Use a full canonical
capability ID. Parameters contain only business fields accepted by the target
request decoder. Host value limits apply. Binary fields are not accepted.

An authorized local Composite command's main script can invoke any directly
declared data read or command. The script supplies the complete business
request, including the selected business target subjects (such as
`{device: {uid}}` or `{client: {id}}`), which the host validates against the
authorized subjects and Space boundary; Core never supplies an implicit target.
Never accept authority, execution role, tenant, Space, connection or route
overrides from script input. Resolve a current-client selector only against
the originating client. Preserve the original caller and automation origin
for each subcommand. Resolve the target's own current provider and access.

The compiled model's optional `compositeEntryScript` is an exact ScriptRef
issued by compiler policy. Check the package, version or Preview snapshot,
command, action Plan and artifact bytes before use. Dependency declarations,
visibility and a package name by themselves confer no privilege. Only the
authorized entry receives its invocation-local grant. Its other allowed host
operations are `random.u64` and `time.sleep`. A child provider runs with its
own permissions and cannot inherit the dependency grant. Pure Composite
recursion, group/batch calls, subscription lifetimes and detached tasks are
excluded. Keep admission bounded independently of ordinary provider requests
and reserved channel hooks.

A complete data response must be non-null. A successful command resolves
to its business result or null if it declares no response fields. Reject
partial failures, never replay effects and preserve error codes while
redacting sensitive provider details. An unsupported bound subject reports
`DEPENDENCY_UNSUPPORTED`. Optional reads may explicitly handle this condition.
The deadline and cancellation of the originating operation remain in force.

## Media sessions

A media transfer uses a single fresh session ID, one source device, one
signaling family and one concrete App client. Reserve it atomically before
device preparation. Bind the recipient and inject the authoritative device
and opening capability before the App prepares. Reusing an existing session,
changing its ID or recipient, supplying hidden routing fields or switching
families is invalid. The initial exchange is limited to 15 seconds and the
remaining caller deadline. Only a successful App adoption and matching
returned ID release the lifetime to the App. On failure or cancellation,
revoke the original session and schedule bounded cleanup for any admitted
recipient. The host has no general-purpose script handoff operation.
