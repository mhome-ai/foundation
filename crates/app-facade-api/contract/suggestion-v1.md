# Suggestion contract v1

This package declares the shared Suggestion data contract and proposed Facade
operations. The declarations alone do not register routes, enable scheduling,
execute models, or expose a UI. Runtime and product integrations are delivered
separately. Existing conversation and Now Attention protocols are unchanged.

## Responsibilities

- Foundation owns these DTOs, strict schemas and shared conformance fixtures.
- Agent owns SuggestionGenerator: prompts, allowed read/validation tools,
  analysis, natural-language intent and adoption-time draft generation. Automation is the first
  production content type, not a restriction of the common framework.
- The backend responsible for a Space (Core or Lion) owns admission, budgets,
  authorization, persistence, run completion, feedback and business handlers.
- Tiger adapts shared Agent execution, model routing and billing for cloud
  Spaces. It does not own a second Suggestion database.
- Assistant, UI and future clients consume the same business Facades. They do
  not compose Automation saves, enablement and feedback writes themselves.

A local Space retains its run and Suggestion data locally even when its model
inference uses the cloud. Data follows the existing Space migration/deletion
boundary. Runtime integration must verify that boundary before enabling runs.

## Triggers, authority and payment

Only periodic generation and an authenticated user's explicit request start a
run. No event wakeups, per-Suggestion rechecks, observation states or observation
tasks are introduced. Expiration changes applicability, not scheduling.

The trusted `SuggestionInvocationContext` in conversation-api is independent of
chat surfaces and threads. Its trigger selects payment attribution:

| Trigger | Payer | Result owner |
| --- | --- | --- |
| `EXPLICIT`, verified requesting `userId` | That user | The Space |
| `ADOPTION`, verified `principal` | Requesting User, or the current owner for a Space principal | The Space |
| `SCHEDULED` | Current Space owner, resolved by the billing adapter | The Space |

For example, if owner Alice and member Bob share a Space, a periodic run bills
Alice; Bob's explicit run bills Bob. Transferring Space ownership changes the
owner resolved for future scheduled billing admission. The billing adapter must
freeze its resolved payer consistently with existing model-accounting rules;
the public input and model output cannot select a payer. Billing failure must
not silently select another member or account.

This is a payment rule, not an authorization grant. A scheduled service is not
an enrolled `ClientPrincipal::Space`, nor a user impersonation. Core/Lion use a
backend-only scheduled entry, bind its Space and current execution
ownership, check enabled settings/model/budget, and restrict reads and validation
to that Space. Explicit generation additionally checks the requesting user's
Space access. Shape validation cannot substitute for those checks.

## Cloud transport

The existing authenticated execution envelope has a `suggestion` family with
`generate`, `adopt`, `read`, `completed`, `failed` and `cancel` messages. Each carries the
trusted Suggestion invocation and existing dispatch/session binding, without
inventing a conversation identity. `generate` freezes the collected input, facts
and model plan. `completed` carries registered result documents, candidate
failures and measured usage. Input/result JSON remains opaque to the leaf wire
crate; the shared generator and Space host validate the registered business
models. Nested transport facts, plans, errors and usage remain strict.

Lion authorizes callback reads against the stored active invocation and dispatch.
Explicit callbacks recheck the requesting user's Space authority; both explicit
and scheduled discovery callbacks use the backend-only read port with Space
visibility and the same business dispatch and presentation. Adoption retains its
separately authorized principal. A shared read view does not enroll the scheduler
as a Client. Recognizing the wire shape alone grants no internal authority.
Terminal delivery is best-effort with bounded execution deadlines, without a
second durable outbox, reasoning replay or write replay.

## Generic content and validation

`SuggestionDraft<C>` contains title, summary, reasons, evidence, optional `audience`
(defaulting to `{"kind":"space"}`), optional expiry, and flattened content selected
by `type`. `Suggestion<C>` adds backend-owned identity, Space, run, version, lifecycle,
millisecond timestamps and resolution. The generator cannot assign those backend fields.
A suggested expiry is checked against admission/publication time before persistence.

### Audience and visibility

Discovery is one Space-owned analysis, for both scheduled and explicit runs.
Its facts, optional read tools, pending context, recent decisions and retained
summary use the shared Space view. An initiating User remains the authenticated
requester/payer, not an expansion of the analysis's information access. Rare
personal outputs may be derived from these shared facts; their audience selects
recipients, never permission to ingest private information.

Personal pending/processing Suggestions and personal resolution feedback are
excluded before context bodies are read. Suggestion lifecycle behavior events
are not analysis evidence: shared decisions already have an audience-filtered
source. The shared behavior stream retains only event/status/errorCode for
generation, adoption and dismissal, without Suggestion, run or operation
references, request text, comments or result bodies. Read projection applies the
same restriction to retained events; per-item private records remain available
to their authorized recipients.

Hosts stamp admitted runs and successful retained context with the input policy
`space-visible-v1`, independently of model-authored text. Unmarked or unknown
context is not consumed and its observation cutoff is not reused; the next normal
run rebuilds from shared facts. In-flight results admitted without this policy
cannot publish. Failed/partial runs preserve only previously verified context;
a successful run without a new summary never retains an unverified old summary.
The portable generator rejects private pending/decision inputs before model work.

Every Suggestion belongs to its Space and carries a `SuggestionAudience`:

- `{"kind":"space"}` (default and mainstream): visible to all authorized Space members
  and enrolled shared Space principals (`ClientPrincipal::Space`, e.g. wall panels).
- `{"kind":"users","userIds":["..."]}` (rare): visible strictly to the listed Space
  members (`userIds` must be nonblank and unique). Hidden from all other members and
  from shared Space principals; non-audience calls to detail, handle, or feedback
  return `NOT_FOUND` without disclosing existence.

Whenever `audience` is omitted in a draft or older record, it defaults to `{"kind":"space"}`.
Backends validate that every `userId` in a `users` audience is a real current member of the
Space before persisting a generated draft, and enforce that any recorded resolution actor is
authorized by the Suggestion's `audience`. `GenerateInput` does not accept an `audience` field;
explicit requests do not override audience modeling.

Type names use `UPPER_CASE`. A registered type declares its strict content model,
validator and supported business actions. The content must serialize to an
object with the matching `type`, without shadowing common fields. Production
writers must reject unknown types and undeclared fields. The generic JSON Schema
leaves room for extension fields; passing it alone is insufficient for admission.
Validate the concrete registered type as well. Test-only `INFORMATION` fixtures
prove heterogeneous output without registering another production feature.

Extension needs are independent: a new input requires an authorized reader/tool;
a new output requires a content model, validator and appropriate consumer/handler.
Neither requires an independent scheduler or Suggestion table. Prompt changes
cannot authorize unknown executable types or arbitrary Facade targets.

Evidence preserves a source type, source identifier, optional observation time
and a concrete excerpt. The producer checks references against actual authorized
reads or already validated evidence. Missing, expired, truncated or unavailable
history must not be treated as proof that an event did not happen. Excerpts stay
with the Suggestion when raw history expires. They do not override current facts.

The Rust `validate()` methods enforce cross-field invariants as well as shape.
JSON Schema enforces portable shape/conditional rules; time ordering, same-Space
resolution actors, evidence provenance, business permissions and actual script
validity require host checks. Deserialization alone is not semantic validation. Nonblank text and identity
padding use Unicode White_Space, consistently with Rust `str::trim`; schemas
spell out that set because JavaScript `\s` treats NEXT LINE and BOM differently.

## Automation content

`AUTOMATION` adds `operation`, `request`, optional `automationId` and optional
`relatedAutomationIds`. `request` describes the proposed behavior in natural language.
CREATE has no target ID; UPDATE names the existing Automation. No script or source
hash is generated or stored in the proposal.

Adoption uses a separately authorized `ADOPTION` invocation and the current Chat
model mapping, frozen at start. It reads current Automation source, generates and
verifies an ephemeral draft through the existing read-only workflow. The host saves
that draft; UPDATE checks the hash read during this adoption inside the editor's
atomic write boundary. An earlier change since discovery does not reject adoption;
a change during generation must not be overwritten. Background discovery continues
to use the Suggestion model and its own schedule/context watermark.

The first Automation handler declares `APPLY`: a newly created Automation is
saved and enabled; an update preserves the existing Automation's enabled or
stopped state within the editing boundary. A deliberately stopped Automation must
not be re-enabled by applying an update. UI labels state the resulting action.
Handling is one-shot. Admission returns `PROCESSING`; the detail and list show the
processing state until its durable receipt settles. The bounded owner survives caller
disconnection. Duplicate clicks do not start another generation or write. During
PROCESSING, resolution identifies the admitted operation and has no final result.
No queue, replay or recovery worker is introduced. After an admitted action ends, its Suggestion is `RESOLVED`
regardless of success, partial success, failure or an unknown write outcome. For
example, saving the new Automation and failing to enable it records a `partial`
result with its Automation ID and the enable failure. The UI says what succeeded
and failed and offers the ordinary Automation entrypoint. It does not leave a
pending Suggestion, retry button, recovery task or compensation workflow.
Enabling a new task-flow Automation does not mean executing its task immediately.

Other type handlers declare their own actions. The common framework does not
equate acceptance with enabling or running a resource. The UI shows the intent
and reasons. Adoption generates and validates source against current resources
and supported SDK rules before the host applies it.

## Run and result semantics

One Space has at most one active run. A duplicate admission returns that run with
`accepted: false`; its focus is not incorporated and its payer is not substituted.
The host owns `SuggestionRun` status and measured model usage. The generator
returns drafts and an optional bounded context summary, never a success claim or
its own accounting. Discovery analysis and reads share a bounded run budget.
Each adoption has a separate bounded generation and repair budget; it does not
alter the discovery run, watermark, context summary or periodic clock.

| Status | Meaning |
| --- | --- |
| `RUNNING` | Admitted; no published result IDs or completion time yet |
| `SUCCEEDED` | Completed; zero results is normal |
| `PARTIAL` | Completed with recorded error and any independently valid results |
| `FAILED` | No published results; recorded error |
| `CANCELLED` | Stopped with no published results |

The host settles publication and run state, so a run that publishes valid results
alongside a failure is `PARTIAL`, not `FAILED`. Failure preserves existing
Suggestions and the last successful context. A process restart does not replay
model reasoning or blindly rerun writes. This contract does not require an
unbounded run log, a retry service or catch-up runs for every missed period.

## Suggestion lifecycle and handling

`PENDING` means available for review, `PROCESSING` means adoption is in progress,
`RESOLVED` means one-shot handling has ended,
`DISMISSED` records rejection, and `EXPIRED` means no longer applicable.
Processing/resolved/dismissed records require a backend resolution. Pending/expired records
have none. Resolution records the action, existing operation ID, time, canonical
actor, resulting resource IDs/feedback, and the full canonical `FacadeResponse`
in `result`. Handling lifecycle and business outcome are independent: `RESOLVED`
is not a success claim or proof that a physical device reached its target.
An unknown outcome uses the existing error/problem representation, not a new
status or recovery state. New action handlers always write `result`; older receipts
without it remain readable and must not be inferred to have succeeded. Summary
`outcome` projects only the recorded result status, without copying its details.

Handling and feedback bind `suggestionId` plus `expectedVersion` to what the
user reviewed. Business authorization and existing prepare/commit or idempotency
protocols remain authoritative. The backend checks expiry, current resources and
type-specific preconditions before performing the declared action. An invalid or
unauthorized request is rejected before admission; it does not consume the
Suggestion. Once admitted, handling may run at most once. Repeated requests return
the persisted receipt instead of repeating the business action; an unknown outcome
does not justify write replay. A host must not claim exactly-once execution across
an unconfirmed storage failure. The model cannot create its own handler or action.

Next-run context includes shared current facts, shared pending Suggestions and
shared recent decisions and actual results, plus a verified shared summary. Do not append all old prompts forever
or replace fresh facts with an old model summary. Existing history remains in its
own business stores. Now is a presentation consumer, not a Suggestion content type;
its deterministic Attention selection remains a separate responsibility.

## Facade declarations

All operations use existing `FacadeCall` and `FacadeResponse`, including caller
authorization, operation identity, Full/Essential presentation and errors. Space
is supplied by authorized invocation context, not an input `spaceId` field.
The following are contract declarations, not a current support inventory.

| Target | Input | Business output |
| --- | --- | --- |
| `/app/suggestion/generate` | `GenerateInput`: optional nonblank `focus` | `GenerateOutput`: `accepted` and run |
| `/app/suggestion/generation/get` | `GenerationGetInput`: optional `runId` | `GenerationGetOutput`: current/latest run, or null before any run |
| `/app/suggestion/list` | `ListInput`: type/status filters, cursor, limit (default 50, maximum 100) | `ListOutput`: summaries and optional cursor |
| `/app/suggestion/detail/get` | `DetailInput`: `suggestionId` | Complete typed Suggestion |
| `/app/suggestion/handle` | `HandleInput`: ID, expected version, declared action | Accepted PROCESSING receipt; read detail for the final business result stored in the resolution |
| `/app/suggestion/feedback` | `FeedbackInput`: ID, expected version, `DISMISS`, optional comment | Updated Suggestion summary on completed success |
| `/app/suggestion/settings/get` | Empty input | `SuggestionSettings` |
| `/app/suggestion/settings/save` | `SaveSettingsInput`: one or both of `enabled`, `intervalMinutes` | Complete saved `SuggestionSettings` |

An explicit unknown or no-longer-retained run ID returns `NOT_FOUND`; it must not
silently return an unrelated run. Lists are bounded and omit full evidence,
evidence and resolutions; detail reads return the saved complete content.
Business errors/partial or unknown outcomes use the canonical Facade result;
marking handling finished must not replace that result with `success`.

Settings belong to the authorized Space. Absent storage defaults to `enabled: true`
and `intervalMinutes: 360` (six hours). The interval is a positive integer number
of minutes, bounded by the shared unsigned 32-bit field. Save updates only supplied
fields at the backend; omitted fields retain their value, and empty changes or
null values are rejected. Existing enabled-only calls remain valid. Stored settings
from before interval configuration use the same six-hour default.
The switch controls periodic generation only; explicit authorized generation remains
available. The UI places these controls in a separate Agent Suggestion Settings page.
The first enabled backend observation initializes the durable interval origin;
the first automatic run waits one full configured interval (six hours by default).
`SuggestionScheduleState` stores only `intervalStartedAt`; it is initialized once
and advanced atomically with each admitted automatic run. It is not a run and
does not change generation/get before the first real run. Manual runs never write it.
Automatic intervals are measured from the previous admitted automatic start,
regardless of completion time or outcome. Explicit runs never reset that clock.
This is an interval, not a calendar schedule or a promise of an exact next start.
Turning it off
prevents future periodic admissions; it does not delete results or replay/cancel
an admitted run. Settings follow the Space migration/deletion boundary. This adds
no per-Suggestion timer, follow-up task or separate scheduler per output type.

## Conformance

`fixtures/suggestion.conformance.json` is shared by Rust and strict AJV tests.
The execution identity has a separate shared corpus in conversation-api.
These tests cover shape, multiple types, complete bundles, backend-field rejection,
status invariants and payment selection. They do not prove runtime authorization,
script compilation, billing settlement, persistence or local/cloud integration.

## Space migration

The `suggestion/data` DataSync category transfers portable values, not storage keys:
`SETTINGS` carries `tenantId`, `spaceId` and settings; `SCHEDULE` carries the same
owner and `schedule` (`SuggestionScheduleState`); `STATE` carries that owner,
`current` (run, trusted invocation, optional focus and observed usage), and optional
`contextSummary`, `contextObservedUntil` and `contextPolicy`; only context stamped
`space-visible-v1` is reusable. Missing/unknown policy discards the derived cache
without dropping the run, settings, schedule or Suggestions. Exports omit unverified
context. `SUGGESTION` carries `tenantId` and the full typed `item`, whose
`spaceId` supplies its Space owner. The shared `suggestion.migration.json` fixture
covers disabled settings, retained context, structured intents and a partial
handling receipt. Internal dispatch bindings, object addresses and handling claims
are never transferred.

Existing Space migration fencing owns the handoff. An active run or unfinished
handling claim cannot be exported as a portable snapshot. Validate every incoming
record, exact bundle ownership, duplicate singleton/item identities, registered
content and terminal run state before replacing any category. Import preserves
IDs, versions, timestamps and business outcomes; it does not generate, apply or
replay Suggestions. Cloud content uploads precede metadata replacement. A failed
migration follows the existing lifecycle's explicit retry, with no Suggestion-specific
retry service or cross-store transaction.
