# Formal Person profiles

Space members use the current Space execution side. Cloud Spaces have no local recognition
data. The member directory, face clusters and the Person entity have distinct views.

| Direct target | Input | Result |
| --- | --- | --- |
| `/app/person/list` | ProfileListInput | All formal profiles in ascending ID order. The input is an empty object. |
| `/app/person/me` | ProfileMeInput (empty object) | ProfileMeOutput, the current membership’s formal Person EntityRef. |
| `/app/person/batch-get` | ProfileBatchGetInput | One complete profile receipt per distinct ID in first-request order. Require a non-empty `ids` array of canonical IDs with no count limit. |
| `/app/person/create` | ProfileCreateInput | ProfileWriteOutput with a fresh ID and revision 1. No membership or recognition data is attached. |
| `/app/person/delete` | ProfileDeleteInput | ProfileDeleteOutput with the deleted ID. Cloud coordinates admission checks and forwards to the active Hub for local Spaces. Requires the current revision and an unbound formal profile without face groups. External references are neither checked nor rewritten. |
| `/app/person/rename` | ProfileRenameInput | ProfileWriteOutput. Require the current revision. A real change advances it once and refreshes all associated face groups. |

The input and resource definitions are in [the Person schema](../schema/person.v1.schema.json).
List and batch-get follow [independent reads](resource-read-failures-v1.md) and return `items`
with `requestedId`, `found` and `resource` (Profile) or `reason` and any `problem`.
Both return the same complete public fields without pagination. Validate the entire
selection before reading. Confirmed absence is `not_found`. Keep a separate
`unavailable` receipt for each unreadable profile. If all lookups are unavailable,
return an error with per-item details. Authority and failed shared enumeration fail the request.

`member` indicates a current admission link and grants no access. `hasFaces` means
at least one local group exists. Neither field establishes an identification.
The profile excludes account identifiers, join keys, images and short codes.
Names use 1–80 Unicode scalar values without surrounding whitespace. Formal names
are unique ignoring case within one Space. System-generated names use the first free
numeric suffix starting at 2. Never bind by name. Revisions are canonical positive
decimal strings in signed 64-bit range. Assign reviewed groups only to existing
formal profiles. Temporary strangers can appear in observations and history, but
are never selectable as fixed rule subjects. No face archive may recreate a missing
formal profile. A delete requires current roster evidence. Offline deletion is unavailable.
An external rule may continue comparing a deleted ID or lose its reference image.

Me requires the authenticated user in this Space. Delegated Agent calls also require
an App personal conversation or Messaging direct chat. Group, background and shared
actors cannot act as a person. Resolve the current membership binding without
creating or changing it. Missing bindings fail with PERSON_BINDING_UNAVAILABLE.
Never infer a person from name, client, account owner or an old membership.
Persist the returned reference for an explicit choice, never a dynamic me alias.

## Local face groups

`/app/person/clusters/list` returns ClusterPage. Each enumerated group ID
appears exactly once as requestedId. A complete card has found=true and
resource.id equal to requestedId. An unreadable card has found=false,
reason unavailable and problem.details.requestedId equal to requestedId.
Return partial with one warning per unavailable group even for a page of
entirely unavailable groups. Derive nextCursor from the last enumerated
group when another page exists. Shared enumeration failures fail the request.
An unavailable item provides no evidence for assignment or deletion.
