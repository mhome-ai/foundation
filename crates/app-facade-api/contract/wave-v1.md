# Wave authorization and business management

These Hub-routed App Facades require current-Space Manage access and an active
local Hub. Each physical product has one Space owner. Keys, grants, certificates,
Hub selectors and device addresses never enter these inputs or results.

Physical addition uses the common device-owned operation and its Cloud approval;
see [onboarding](../../onboard-api/contract/onboarding-v1.md). There is no separate
Wave discovery/pair Facade or Integration Connect initial writer.

- `/app/wave/list`: `{}` -> `{bindings:[{deviceId,grantState,inventoryState,entityIds}]}`. Candidate,
  committed and removing describe saved authorization. This is a read-only snapshot:
  `inventoryState:ready` means at least one currently available business Entity
  has been projected for this committed binding; `entityIds` lists those Entities.
  Disabled/offline devices retain prepared Entities. Missing/unavailable definitions
  do not: an empty projection is `unavailable`, including candidates/removing
  bindings. This is not a reachability probe or a guarantee that every endpoint
  is available. Reading never triggers acquisition, refresh, or onboarding.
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
`inventoryState:ready` means at least one business Entity was projected; warnings
can still identify unavailable endpoints. An unavailable
business definition or endpoint preserves committed product ownership and may
produce partial results/warnings. Business failure never starts onboarding.
Normal Device/capability interfaces own later observations and control.

Core initiates business inventory after successful operating confirmation, on
Hub readiness, and through the existing resource-recovery lifecycle. These are
bounded, cancellable derived-projection jobs, not another onboarding state
machine. Periodic recovery need not reread products with retained Twin sources;
resource changes can revalidate all committed products.

Authenticated product inventory selects its business Integration definitions. Core
resolves missing pure Wave definitions from the published or active Preview source
and maintains them while bound products use them. `wave.device` is installed by
default. A custom pure Wave package may use ordinary `installType:direct` as an
optional data-only preinstallation; this does not bind a product or create a
Connection. There is no Wave-specific `/app/integration/connect` selection flow,
InstallWave session, lifecycle `wave` result, or accepted-install receipt.

Whole-product onboarding owns binding and credentials. Missing or unsupported
business definitions preserve that ownership and leave the affected endpoint
unavailable. `/app/wave/refresh` explicitly synchronizes an existing product's
business inventory and rechecks the binding before applying its result. Normal
Integration installation/removal and product removal retain their own contracts.
Definitions never authorize arbitrary provider script or Plugin installation.
Credentials remain Core-local and outside sync/exported Twins.
