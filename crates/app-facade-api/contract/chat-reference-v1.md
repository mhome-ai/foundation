# Chat reference protocol (v1)

This contract defines the single canonical text syntax for inline chat object
references, internal App route links, and interactive shortcut suggestions across
Agent prompts, App UIs (Default and Compact), speech playback (TTS), and external
Messaging channels (Core and Cloud).

This contract applies to conversational text only. Two distinct platform
contracts remain independent and unchanged:

- Private media attachments: `![description](meow-artifact://v3/...)`
- Backend Automation `waitUserInput` form DSL: `<MeowInput var="$x">...</MeowInput>`
  and server-generated inert `<input ...>` description references.

## Canonical wire syntax

All new producers (Agent prompts, chat input editors, and drag-and-drop sources)
emit standard Markdown links using the `meow:` URI scheme:

```markdown
[label](meow://<kind>?<query>)
```

No new producer may emit `<MeowEntity>`, `<MeowAutomation>`, `<MeowWidget>`, or
`<MeowShortcutSuggestion>` XML tags.

| `kind` | Canonical format | Required query params | Optional query params | Scope |
| --- | --- | --- | --- | --- |
| `entity` | `[label](meow://entity?type=<T>&id=<ID>)` | `type`, `id` | — | Devices (`basic.device.Device`), ordinary entities, and groups (`id=g:...`) |
| `automation` | `[label](meow://automation?id=<ID>)` | `id` | — | Regular/temporary automations and automation groups |
| `widget` | `[label](meow://widget?type=<T>&id=<ID>)` | `type`, `id` | `automation` | Global and automation-owned widgets (aliases `data`, `button`, `circadian` normalize to `basic.widget.*`) |
| `route` | `[label](meow://route?url=<base64url>)` | `url` | — | In-app relative path (decoded path must start with `/` and not `//`) |
| `shortcut` | `[prompt](meow://shortcut?phrase=<P>)` | `phrase` | — | Replaces `<MeowShortcutSuggestion>`; interactive shortcut creation prompt |
| `suggestion` | `[label](meow://suggestion?id=<ID>)` | `id` | — | Reserved for Suggestion references |

## Encoding and decoding rules

### Serialization (encode)

1. **Visible `label`**:
   - Normalize `\r` and `\n` to spaces and trim surrounding whitespace.
   - Escape Markdown link-label special characters (`\`, `[`, `]`).
   - Never substitute a raw opaque `id` when a human-readable label is absent.
     Use a safe generic fallback by kind (`device`, `entity`, `automation`,
     `widget`, `route`, `shortcut`, `suggestion`, or `item`).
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
   - Accept only `meow://` (case-insensitive scheme and host/kind).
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
5. **Bounded tolerance for `meow://shortcut?phrase=...`**:
   - Accept standard percent-encoded destinations (`meow://shortcut?phrase=Office%20lights`),
     CommonMark angle-bracket destinations (`<meow://shortcut?phrase=Office lights>`),
     and a bounded single-line balanced-parenthesis fallback outside code spans
     and code blocks if a model omits `%20` in `meow://shortcut?phrase=...`.

## Legacy XML read-only compatibility

Persisted historical messages and legacy clipboard payloads may contain:

- `<MeowEntity type="..." name="..." id="..." ...></MeowEntity>`
- `<MeowAutomation id="..." name="..."></MeowAutomation>`
- `<MeowWidget type="..." id="..." name="..." [automation="..."]></MeowWidget>`
- `<MeowShortcutSuggestion shortcut="...">prompt</MeowShortcutSuggestion>`

Consumers retain read-only parsing compatibility for these historical forms:

- Decode XML attribute values with HTML entity decoding **once**; do not
  percent-decode legacy XML `id` values.
- Treat legacy `name` attributes strictly as plain text (never re-interpret as
  HTML or nested Markdown links/actions).
- Never fall back to raw `id` when `name` is empty; use the safe generic kind
  label.

## Per-surface capability matrix

| Surface | Supported actionable kinds | Unsupported / unknown `meow://` kinds |
| --- | --- | --- |
| Lexical editor & drag-and-drop | `entity`, `automation`, `widget` become `MentionNode` | Kept as canonical plain text; never coerced into `entity` mentions |
| Default App assistant reply | `entity`, `automation`, `widget` (`<MentionChip>` with batched `getNames`), `route` (opt-in `<AppRouteLink>`), `shortcut` (block `<ChatShortcutSuggestion>` card) | Rendered as inert readable `label` (`<span>`); never falls through to raw `<a href="meow://...">` |
| Default App user bubble / temp text / notifications | Explicit per-caller opt-in only (e.g., `NotificationDialogCard` does not enable `route` or `shortcut` actions) | Inert readable `label` |
| Compact App (`default-pod`) | Supported device / automation / widget targets (without misclassifying `g:` groups) | Inert readable `label` |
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

1. Any `[label](meow://...)` link — including angle-bracket destinations,
   reference-style `[label][ref]` + `[ref]: meow://...`, bounded unencoded-space
   `meow://shortcut?phrase=...`, and unknown or parameter-invalid `meow://`
   targets — projects to its inner `label` (preserving inner Markdown formatting
   such as `**bold**`; falling back to a safe generic kind word when `label` is
   empty). Internal reference definitions targeting `meow://...` are removed.
2. Autolinks `<meow://...>` never expose the internal URI; they project to the
   safe generic kind fallback (`device`, `entity`, `automation`, `widget`,
   `route`, `shortcut`, `suggestion`, or `item`).
3. Internal images `![alt](meow://...)` degrade to `alt` (or safe fallback).
   Artifact images `![alt](meow-artifact://...)` are untouched.
4. External links (`http://`, `https://`, `mailto:`, `tg://`) and all code
   blocks/inline code spans remain verbatim.
5. Legacy `<MeowShortcutSuggestion ...>inner</MeowShortcutSuggestion>` projects
   to trimmed `inner`.
6. Legacy `<MeowEntity|MeowAutomation|MeowWidget ...>` projects to HTML-decoded
   `name` (or safe generic kind fallback, never exposing `id`).
7. Projection is idempotent: `project(project(text)) == project(text)`.

Defense in depth: provider link formatters (such as Telegram HTML and Telegram
MarkdownV2) only emit clickable link markup for external schemes (`http://`,
`https://`, `mailto:`, `tg://`) and degrade all other schemes to plain text.

## Cross-language conformance corpus

Language-agnostic test vectors live in
`fixtures/chat-reference-projection.conformance.json`. JavaScript (`@pallas/domain`),
Rust (`messaging-gateway`), and Java (`module-runtime`) implementations must
agree on every vector and preserve idempotency and code/external-link invariants.
