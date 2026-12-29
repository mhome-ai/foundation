# Chat reference protocol (v1)

This contract defines the single canonical text syntax for inline chat object
references, internal App route links, and interactive shortcut suggestions across
Agent prompts, App UIs (Default and Compact), speech playback (TTS), and external
Messaging channels (Core and Cloud).

This contract applies to conversational text only. Two distinct platform
contracts remain independent and unchanged:

- Private media attachments: `![description](meowlink://artifact/v5/...)`
- Backend Automation `waitUserInput` form DSL: `<MeowInput var="$x">...</MeowInput>`
  and server-generated inert `<input ...>` description references.

## Canonical wire syntax

All new producers (Agent prompts, chat input editors, and drag-and-drop sources)
emit standard Markdown links using the `meowlink:` URI scheme:

```markdown
[label](meowlink://<kind>?<query>)
```

DeepLinks are the only supported chat reference syntax. XML object tags and
shortcut tags are neither emitted nor interpreted by consumers.

| `kind` | Canonical format | Required query params | Optional query params | Scope |
| --- | --- | --- | --- | --- |
| `entity` | `[label](meowlink://entity?type=<T>&id=<ID>)` | `type`, `id` | — | Devices (`basic.device.Device`), ordinary entities, and groups (`id=g:...`) |
| `automation` | `[label](meowlink://automation?id=<ID>)` | `id` | — | Regular/temporary automations and automation groups |
| `widget` | `[label](meowlink://widget?type=<T>&id=<ID>)` | `type`, `id` | `automation` | Global and automation-owned widgets (aliases `data`, `button`, `circadian` normalize to `basic.widget.*`) |
| `route` | `[label](meowlink://route?url=<base64url>)` | `url` | — | In-app relative path (decoded path must start with `/` and not `//`) |
| `shortcut` | `[prompt](meowlink://shortcut?phrase=<P>)` | `phrase` | — | Interactive shortcut creation prompt |
| `suggestion` | `[label](meowlink://suggestion?id=<ID>)` | `id` | — | Reserved for Suggestion references |
| `panel` | `[label](meowlink://panel?id=<ID>)` | `id` | — | Shared Panel in the current Space on this Hub |

Panel links carry exactly one parameter. The decoded ID consists of 32 lowercase
hexadecimal digits. Use the saved href without a revision, owner, document or
permissions. Resolve it on each open through `basic.panel.data.get` under the
current Space identity. Members and bound Space clients use the existing Space
write permission for the four document operations. Convert the decoded ID to
the [Panel reference](entity-read.md#panel) for get, update and delete. Check
that the returned reference and href match the request before rendering.
The saved document is shared, including embedded data. A missing or denied Panel cannot fall back to a
cached document. The host separately approves requested entity reads for
one opening of the returned revision. The link grants no access.

## Encoding and decoding rules

### Serialization (encode)

1. **Visible `label`**:
   - Normalize `\r` and `\n` to spaces and trim surrounding whitespace.
   - Escape Markdown link-label special characters (`\`, `[`, `]`).
   - Never substitute a raw opaque `id` when a human-readable label is absent.
     Use a safe generic fallback by kind (`device`, `entity`, `automation`,
     `widget`, `route`, `shortcut`, `suggestion`, `panel`, or `item`).
2. **Query parameter encoding (RFC 3986 URI percent-encoding)**:
   - Encode every parameter value with `encodeURIComponent` plus `(` -> `%28`
     and `)` -> `%29` so parentheses inside opaque IDs or phrases never close
     the Markdown link destination prematurely.
   - Spaces encode as `%20` (not `+`); literal `+` encodes as `%2B`; `&` as
     `%26`; `%` as `%25`; `#` as `%23`; `=` as `%3D`.

### Actionable parsing (decode)

Actionable parsers (App click navigation, Lexical mention import, Compact
operation targets) separate syntax recognition from business decoding:

1. **Scheme and structure**:
   - Accept only `meowlink://` (case-insensitive scheme and host/kind).
   - Reject credentials (`user@host`), ports, extra path segments, or fragments.
   - Reject duplicate query keys or missing/blank required parameters.
2. **Strict single-pass RFC 3986 query decoding**:
   - Split the raw query string on `&` and the first `=`, then percent-decode
     each parameter value **once** as UTF-8.
   - Do **not** use `application/x-www-form-urlencoded` decoding (`URLSearchParams`),
     which silently converts bare `+` into spaces and corrupts opaque IDs
     containing literal `+`.
   - Reject malformed percent sequences or invalid UTF-8 sequences.
3. **Original-text offsets**:
   - Scanners returning match spans (`start`, `end`) must compute indices on the
     original input string without pre-rewriting syntax.
4. **Visible label preservation**:
   - Preserve the link's human-readable `label` as initial/fallback display text
     until asynchronous name hydration resolves, without mutating the Markdown
     source string.
5. **Bounded tolerance for `meowlink://shortcut?phrase=...`**:
   - Accept standard percent-encoded destinations (`meowlink://shortcut?phrase=Office%20lights`),
     CommonMark angle-bracket destinations (`<meowlink://shortcut?phrase=Office lights>`),
     and a bounded single-line balanced-parenthesis fallback outside code spans
     and code blocks if a model omits `%20` in `meowlink://shortcut?phrase=...`.

## Per-surface capability matrix

| Surface | Supported actionable kinds | Unsupported / unknown `meowlink://` kinds |
| --- | --- | --- |
| Lexical editor & drag-and-drop | `entity`, `automation`, `widget` become `MentionNode` | Kept as canonical plain text; never coerced into `entity` mentions |
| Default App assistant reply | `panel` (shared document in a drawer), `entity`, `automation`, `widget` (`<MentionChip>` with batched `getNames`), `route` (opt-in `<AppRouteLink>`), `shortcut` (block `<ChatShortcutSuggestion>` card) | Rendered as inert readable `label` (`<span>`); never falls through to raw `<a href="meowlink://...">` |
| Default App user bubble / temp text / notifications | Explicit per-caller opt-in only (e.g., `NotificationDialogCard` does not enable `route` or `shortcut` actions) | Inert readable `label` |
| Compact App (`default-pod`) | `panel` (shared Space document in a detail dialog), supported device / automation / widget targets (without misclassifying `g:` groups) | Inert readable `label` |
| External Messaging (Core & Cloud) & TTS | None (non-App surface) | Universal text projection below |

## Universal non-App text projection (Messaging & TTS)

External Messaging gateways (Core Telegram, Feishu, WeChat iLink; Cloud Telegram,
WeChat Official) and TTS playback apply one universal projection rule across all
outbound exits and all visible text fields (message parts, interaction titles,
messages, card previews, dialog prompts, field labels/descriptions, terminal
replacements, action/menu/button labels, run outcomes, and simple/edited text
replies). Projection operates on a transient copy and never mutates persisted
conversations, callback tokens, form values, resource IDs, or media URIs.

Outside fenced code blocks, indented code blocks, and inline code spans:

1. Any `[label](meowlink://...)` link — including angle-bracket destinations,
   reference-style `[label][ref]` + `[ref]: meowlink://...`, bounded unencoded-space
   `meowlink://shortcut?phrase=...`, and unknown or parameter-invalid `meowlink://`
   targets — projects to its inner `label` (preserving inner Markdown formatting
   such as `**bold**`; falling back to a safe generic kind word when `label` is
   empty). Internal reference definitions targeting `meowlink://...` are removed,
   including multiline destinations/titles and shadowed duplicate definitions.
   Cleanup uses Markdown parser source spans and merges overlapping removals;
   inline shortcut fallback never scans definition destinations or titles.
   Link resolution still follows the first definition for each label.
2. Autolinks `<meowlink://...>` never expose the internal URI; they project to the
   safe generic kind fallback (`device`, `entity`, `automation`, `widget`,
   `route`, `shortcut`, `suggestion`, `panel`, or `item`).
3. Internal images `![alt](meowlink://...)` degrade to `alt` (or safe fallback).
   Artifact images `![alt](meowlink://artifact/v5/...)` and their Markdown reference definitions are preserved for the media renderer.
4. External links (`http://`, `https://`, `mailto:`, `tg://`) and all code
   blocks/inline code spans remain verbatim.
5. Projection is idempotent: `project(project(text)) == project(text)`.

Defense in depth: provider link formatters (such as Telegram HTML and Telegram
MarkdownV2) only emit clickable link markup for external schemes (`http://`,
`https://`, `mailto:`, `tg://`) and degrade all other schemes to plain text.

## Cross-language conformance corpus

Language-agnostic test vectors live in
`fixtures/chat-reference-projection.conformance.json`. JavaScript (`@pallas/domain`),
Rust (`messaging-gateway`), and Java (`module-runtime`) implementations must
agree on every vector and preserve idempotency and code/external-link invariants.
