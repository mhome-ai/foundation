# Formal Person profiles

Space members use the current Space execution side. Cloud Spaces have no local recognition
data. The member directory, face clusters and the Person entity have distinct views.

| Direct target | Input | Result |
| --- | --- | --- |
| `/app/person/list` | ProfileListInput | Formal profiles in ascending ID order, after the optional exclusive cursor. Default 50, maximum 100. |
| `/app/person/get` | ProfileGetInput | One receipt for the selected formal profile. An absent profile has reason `not_found`. |
| `/app/person/create` | ProfileCreateInput | ProfileWriteOutput with a fresh ID and revision 1. No membership or recognition data is attached. |
| `/app/person/rename` | ProfileRenameInput | ProfileWriteOutput. Require the current revision. A real change advances it once and refreshes all associated face groups. |

The input and resource definitions are in [the Person schema](../schema/person.v1.schema.json).
Both reads follow [independent reads](resource-read-failures-v1.md) and return `items`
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
temporary strangers on the Hub. These operations do not change agent permissions.
