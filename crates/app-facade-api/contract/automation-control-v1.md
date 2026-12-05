# Automation control receipts

`/app/automation/start`, `/app/automation/stop`, and the internal generated-program
`/app/presentation/automation/generated/enable` and
`/app/presentation/automation/generated/disable` return a control receipt, not a
promise that a Task Flow is still running or that all actions completed.

After the control manager explicitly accepts the control, `accepted` is true.
A successful post-control observation has `stateStatus: known` and boolean
`enabled` and `running`. A failed observation has `stateStatus: unknown` and omits
both flags. Both receipts return Facade `success`; unknown adds the structured
warning `AUTOMATION_STATE_UNAVAILABLE` scoped to the Automation ID.

Input, authority, prerequisite and control failures remain errors. A transport
failure without a receipt never establishes acceptance. Do not catch those failures
as unknown observations. Never replay control to repair an observation failure.
Full/Essential preserve the receipt discriminator and warnings. Clients may issue
an independent status read; they must not turn unknown into false or retry a start.

This operation-specific state does not add a Facade status or a response mode.
