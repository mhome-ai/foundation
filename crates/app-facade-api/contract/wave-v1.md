# Wave authorization and business management

These Hub-routed App Facades require current-Space Manage access and an active
local Hub. Each physical product has one Space owner. Keys, grants, certificates,
Hub selectors and device addresses never enter these inputs or results.

Physical addition uses the common device-owned operation and its Cloud approval;
see [onboarding](../../onboard-api/contract/onboarding-v1.md). There is no separate
Wave discovery/pair Facade or Integration Connect initial writer.

- `/app/wave/list`: `{}` -> `{bindings:[{deviceId,grantState}]}`. Candidate,
  committed and removing describe saved authorization, not reachability or Twins.
- `/app/wave/refresh`: `{deviceId}` -> AdmissionResult. Only an already committed
  common-operation binding may supply authenticated inventory. The operation
  validates it against installed business contracts and feeds ordinary Twin
  synchronization. It cannot create credentials, promote a candidate, open a
  physical window or renew operation authority.
- `/app/wave/remove`: `{deviceId,forgetAfterDeviceReset?:boolean}` ->
  `{deviceId,grantState}`. `removed` confirms authenticated device revocation and
  local cleanup. `removing` retains an uncertain outcome for explicit recovery.
  `unbound` reports no saved binding. After local device reset, explicit
  `forgetAfterDeviceReset:true` may return `forgotten`; this clears bookkeeping
  without claiming that Core reset or revoked the device. Published sources are
  cleared with the binding. Integration uninstall is independent.

AdmissionResult is `{deviceId,grantState,inventoryState,entityIds,reason?}`.
`inventoryState:ready` means business synchronization completed. An unavailable
business definition or endpoint preserves committed product ownership and may
produce partial results/warnings. Business failure never starts onboarding.
Normal Device/capability interfaces own later observations and control.

Core initiates business inventory after successful operating confirmation, on
Hub readiness, and through the existing resource-recovery lifecycle. These are
bounded, cancellable derived-projection jobs, not another onboarding state
machine. Periodic recovery need not reread products with retained Twin sources;
resource changes can revalidate all committed products.

A concrete Integration with `connectAdapter:wave` may use ordinary
`/app/integration/connect` for an explicit business association. Its one typed
form chooses a product already bound to this Hub. There are no transport, PIN,
window or discovery-candidate fields. Authenticated inventory must advertise the
chosen Integration before normal Integration installation and Twin publication.
The flow creates no ordinary Connection or product credentials.

The lifecycle result retains
`wave:{deviceId,grantState,inventoryState,installed,entityIds,warnings,reason?}`.
Complete business projection returns `status:done`; interrupted work returns
`status:failed,recoverable:true,canCancel:false`. An immutable accepted receipt
survives restart. Retry resumes only business installation/synchronization for
its original caller, device and selected resource; a removed device cannot
resume. It never reconstructs pairing input, changes keys or repeats a business
command. Missing definitions do not authorize arbitrary script or Plugin code
installation. Credentials remain Core-local and outside sync/exported Twins.
