# Native local setup

Host onboarding and Space creation are independent, non-forwardable operations.
A candidate or Bluetooth session is never the verified Host identity.
Re-identify the same installation on transport changes. Shared Host access,
single-Space product binding, and permission to pair a running Core are distinct.

An onboarding completion exposes verified hostId and env, and the outcome
onboarded or wifiUpdated. The latter cannot complete Add Host or produce a Hub.
Pending administrator approval and incomplete receipt confirmation are not
success. Only onboarded projects to the Agent's exact {hostId, env} result.

The local creation driver pins requestId, addressId, name and Host. Never
allocate for a vanished candidate. A current physically paired session may
precede Wi-Fi. Prepare establishes the Space identity before single-Space
binding. Attach to an existing first-Hub operation; never start a second one.
Inspect the exact connected, ready local Hub before confirm. A lost reply
requires status. A Created receipt ends setup even if opening later fails.
Close detaches observation. Cancel is an explicit user action and does not
reset the product. No secrets belong in results or public progress events.
