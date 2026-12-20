# Formal Person profiles

Space members use the current Space execution side. Cloud Spaces have no local recognition
data. The member directory, face clusters and the Person entity have distinct views.

| Direct target | Input | Result |
| --- | --- | --- |
| `/app/person/list` | ProfileListInput | Formal profiles in ascending ID order, after the optional exclusive cursor. Default 50, maximum 100. |
| `/app/person/me` | ProfileMeInput (empty object) | ProfileMeOutput, the current membership’s formal Person EntityRef. |
| `/app/person/get` | ProfileGetInput | One receipt for the selected formal profile. An absent profile has reason `not_found`. |
| `/app/person/create` | ProfileCreateInput | ProfileWriteOutput with a fresh ID and revision 1. No membership or recognition data is attached. |
| `/app/person/rename` | ProfileRenameInput | ProfileWriteOutput. Require the current revision. A real change advances it once and refreshes all associated face groups. |

The input and resource definitions are in [the Person schema](../schema/person.v1.schema.json).
List and get follow [independent reads](resource-read-failures-v1.md) and return `items`
with `requestedId`, `found` and `resource` (Profile) or `reason` and any `problem`.
List supplies `nextCursor` only when there is another page. A directory containing
unreadable entries retains their receipts and pagination. All unavailable returns
an error with per-item details. Authority and failed shared enumeration fail the request.

`member` indicates a current admission link and grants no access. `hasFaces` means
at least one local group exists. Neither field establishes an identification.
The profile excludes account identifiers, join keys, images and short codes.
Names use 1–80 Unicode scalar values without surrounding whitespace. Duplicate names
are allowed. Revisions are canonical positive decimal strings in signed 64-bit range.
Strangers use the separate Hub-only recognition operations until named.
The Base Entity projection remains `id`, `name` and `kind`. It also includes
temporary strangers on the Hub. Only list, get, me, create and rename are public
Agent profile operations. Recognition, backup and membership changes are separate.

Me requires the authenticated user in this Space. Delegated Agent calls also require
an App personal conversation or Messaging direct chat. Group, background and shared
actors cannot act as a person. Resolve the current membership binding without
creating or changing it. Missing bindings fail with PERSON_BINDING_UNAVAILABLE.
Never infer a person from name, client, account owner or an old membership.
Persist the returned reference for an explicit choice, never a dynamic me alias.
