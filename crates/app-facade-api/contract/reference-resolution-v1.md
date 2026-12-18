# Closed reference resolution

`/app/reference/resolve` is a Space-read Facade shared by UI, Agent, Skill, CLI and MCP.
It follows Space-mode routing. Input is `{references: [EntityRef | TwinRef]}` with
at most 100 entries. Empty input performs no reads. Validate the complete input
and Space authority before fan-out. No compact IDs, names, source overrides,
pagination, Discovery expressions or nested object graphs are accepted.

Return `{items: [{reference, resolvedReference?, found, data?, reason?, problem?}]}` in input order,
including duplicate inputs. Reads coalesce by complete authorized binding and
context within this invocation. The echoed closed reference remains authoritative;
`data` is a separate current projection. Twin data comes only from the platform's
owned baseline; Entity data uses the selected source's current Resolve Invoke Plan.
Missing baseline never triggers Provider inventory. Resolution never replays Discovery.

Confirmed absence is `not_found`; failed or incomplete reads are `unavailable`
with a structured problem containing the full reference. Authority and mandatory
shared-context read failures fail the request. Independent failures follow the
resource-read-failures contract: mixed reliable outcomes are partial, all
unavailable is an error with `error.details.items`. Full/Essential preserve every
reference, outcome and diagnostic. Resolving names is explicit external read work
for Entities, never a hidden list or log decoration.

## Retired Person identities

The caller supplies only the original reference. After Space authorization, a
closed Base Person EntityRef with empty context can follow a Space-owned merge.
Echo the original in `reference`. Only when redirected, emit `resolvedReference`
with the same binding and the current Person ID. Read the current bindings in
one batch. The inner Resolve operation still matches each requested ID exactly.
On success `data.id` matches `resolvedReference.id` when present, otherwise the
original Person ID. Historical records, authored inputs and request order stay
unchanged. This applies to explicit reference expansions as well.

Use one verified merge view per evaluation. Failure to obtain it makes affected
Person items unavailable, retaining diagnostics against the original reference.
Unrelated reads remain independent. Authority failures still reject the request.
No other type, provider binding, context or raw ID string follows these mappings.

## Automation projection

`/app/automation/list` and metadata lists do not generate descriptions or resolve
inputs. `/app/automation/detail/get` accepts `{ids, expandReferences?: boolean}`.
The default is false. Each known definition retains its authored template/source;
`inputBindings` holds compiled Values or closed identities, without replacing raw
source inputs. `description` is freshly rendered from only the template's direct
input placeholders. An explicit expansion returns `referenceData` for all active
direct reference bindings, coalesced within the detail read. Reference reads are
bounded to 100 unique bindings per detail. No nested Value graph hydration occurs.

If an optional projection fails, keep `found: true`, the definition and bindings;
omit an unknown description and attach an ID-scoped problem. Authority failures
still fail the request. Full and Essential keep bindings byte-equivalent as JSON
values even when display units or timezone differ. Reference data is separate.

Storage retains authored templates, variable documentation, preferred names and
compiler-owned input bindings. It does not retain a generated current-description
string. Historical snapshots already containing description text remain history;
new snapshot/log reads never resolve names. Existing programs require a deliberate
recompile/rebuild at cutover; no old-description reader or automatic migration is
introduced. Editor previews remain compiler outputs for the active editable draft,
not a read of a frozen saved description.
