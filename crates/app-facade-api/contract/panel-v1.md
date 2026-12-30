# Panel instance viewer

The local Space Hub serves the selected preview or installed instance of a
[Panel work package](work-packages-v1.md#panel-work-packages). The viewer
accepts only a direct authenticated Space writer or bound client. No messaging
or unverified forwarding. The [catalog](entity-read.md#panel) lists enabled
instances. No caller can supply an owner or Space.

| Target | Required input | Full success data |
| --- | --- | --- |
| /app/panel/get | panelId | [document](../fixtures/panel/document.json) |

The sole input is a closed JSON object. The panelId and document revision are
32 lowercase hexadecimal digits. The stable link is meowlink://panel?id=<panelId>.
The revision identifies the selected build, not an editable source revision.
Essential returns the same document as YAML. Without a selection, opening the
link fails. Reads are resolved from the declared slots and instance bindings.
Grants apply to one viewer and opening. A saved link grants no access.
All authoring and installation changes use the work package lifecycle.

Canvas layout keeps its geometry when a Panel cannot be resolved. The result is
partial with cardProblems keyed by card ID (including grouped cards), a warning
per affected card and no invented title for a failed Panel.
