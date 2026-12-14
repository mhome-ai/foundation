# Dashboard card copy

`/app/dashboard/card/copy` is a direct Space-write operation. `cardIds` selects Card, composition or collection IDs. optional `toCanvasId` selects a destination, otherwise each selection stays on its original Canvas.

Optional `operationId` contains 1–128 ASCII letters, digits, hyphens or underscores. Reuse the same value and input for a retry; a distinct user copy action uses a new value. The key is local to the authenticated Space and executing backend. Omitting it means a new copy command on every call. Full/Essential preserve the existing `spaceId` and ordered `copied` and `copiedCollections` results. Each copied Scene Card has `sourceCollectionId`, `collectionId` and `canvasId`. A scene-only copy returns an empty `copied` array. Replays retain the same IDs. No legacy field aliases are accepted.

The backend records allocated IDs and the copy snapshot before body writes. It writes bodies in internal batches of 20 and publishes the complete Canvas write set using revision checks. A checkpoint never grants placement or permission. Source Widgets must all be readable, present and available before any clone write.

A completed operation returns its original result without recreating later moved/deleted Cards. Key reuse with a different input is rejected. A pending operation may resume with its allocated IDs while each source Canvas still contains the selected group structure or scene rule, including title, scope and exclusions. A changed or deleted source invalidates a prepared copy. New commands first retire abandoned attempts without deleting authoritative placements.

After an unknown publication result, only an authoritative membership read or unchanged target revisions can settle the outcome. Changed revisions plus missing/partial copies are indeterminate: do not automatically replay or delete published copies. Unavailable reads are never absence. Receipt persistence failure after confirmed publication does not turn a successful copy into a failed business result.

Checkpoints are backend-local, excluded from household definition sync, and removed with the Space. Pending cleanup failures retain their checkpoint for retry.

Errors carry `details.operationId` and `details.copyState` where a copy command was established. `rejected` ends this attempt, `retryable` permits the same command ID, and `indeterminate` requires inspecting the Canvas before explicitly starting a new command. Transport failures may have no structured details. The App SDK retains unresolved IDs within its instance and validates successful receipts before forgetting them. Clients can persist and explicitly reuse an ID across their own sessions; no automatic cross-backend or cross-session recovery is implied.
