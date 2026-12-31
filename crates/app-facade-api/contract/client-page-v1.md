# Client page navigation

The Hub handles `/app/client/page/report` and forwards the authenticated Client's observed navigation
snapshot to `basic.app.state.page` subscriptions in its focused Space. It uses
the FacadeCall envelope and spaceRead authorization, accepts no caller-selected
Client identity, and stores no second navigation state. The canonical payload
is `schema/client-page.v1.schema.json`; success returns `{}`.

`current` describes the topmost registered navigation view. A drawer requires
`base`, the underlying full page. Page-specific navigation identifiers belong
in Dynamic `payload`; drafts, page contents, transient menus and dialogs are
excluded. Unregistered views use `page: unknown`.

`basic.app.state.page` and `basic.app.command.openPage` use client-dependent
page discovery. Native functions request `/app/invoke/discovery.page`,
`/app/invoke/state.page` and `/app/invoke/command.openPage`. Discovery requires both pages and pageDefinitions, with one definition per ID.
Invocation failures use an error object containing a code and optional message.
Commands reply only
when the target is observed active; timeout does not prove navigation was
cancelled. State reporting converges to the latest snapshot after reconnect;
it is not a durable log of every intermediate transition.

Persistent subscriptions require a concrete Base `AppClient` EntityRef. The
endpoint and subscription use its `ac:` identity across reconnects. Session
routes and notification selectors cannot be stored as AppClient references.

## Current-client operations

| Target | Input definition | Output definition | Admission |
| --- | --- | --- | --- |
| `/app/client/page/list` | `emptyRequest` | `catalogResponse` | spaceRead |
| `/app/client/page/current` | `emptyRequest` | `navigationResponse` | spaceRead |
| `/app/client/page/open` | `openRequest` | `navigationResponse` | spaceWrite |

These direct-only operations use the trusted invocation's current Client and Space.
Input never selects a Client or Space, a transport target, a URL, or a raw app route.
Missing/offline Client context fails without selecting another Client. The Hub executes these requests
and reuses AppInvoke's scoped request/reply transport. Page
availability and payload validation belong to the Client's single page registry.
A successful open returns the observed navigation state, not just delivery acceptance.
Navigation blockers, redirects and errors propagate. No HITL, persisted operation,
extra navigation state or automatic retry is introduced.

The `appearance` destination, when advertised, opens the local theme settings
without any preference payload. The user changes those settings on the client.
Page identity reports contain no preference values.

The native Agent exposes these operations through its bundled `app` Skill. There
are no dedicated MCP tools or CLI commands for them.
