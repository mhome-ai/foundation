# MeowLink URI dispatch

Match the scheme and the registered target before interpreting a payload. Emit lowercase wire forms. Only the following handlers own their respective targets. Never pass an arbitrary app URL to a plugin, a browser or a native command dispatcher.

| Target | Owner and payload |
| --- | --- |
| entity, automation, widget, route, shortcut, suggestion, panel | Chat references use the query rules in [chat-reference-v1](chat-reference-v1.md). |
| artifact | The Artifact contract owns /v5/ stored and proxy references. Validate kind, tenant and Space before use. |
| camera-recording | The Camera plugin owns /v1/ locators. The SDK selects the named recording handler. |
| nfc | [NFC](nfc-v1.md) owns the physical tag payload on every brand. |
| auth | Official clients use /callback for sign-in and /oauth-callback for the integration wake-up. Customer sign-in may use a distinct registered scheme. |
| dialog, notification, debug-log-bridge | Native notification identifiers and debug-only callbacks remain confined to their original entry points. |

All targets use meowlink:// followed by the target name. A resource identifier grants no access. No alternate legacy scheme is accepted. Card WebView resources and provider-specific identifiers belong to separate protocols.
