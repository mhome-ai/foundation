# Billing v1

All three read App Facades run in the cloud under UserRead, using the authenticated user's identity. They accept no userId, tenantId or Space selector. A Space/background principal cannot read an owner's private account. These reads do not require an active Space.

| Target | Input | Business output |
| --- | --- | --- |
| `/app/billing/summary/get` | `{}` | Current plan, subscription status, allowance, used and remaining product tokens (`Summary`) |
| `/app/billing/payment/list` | `{}` | `{payments}` ordered newest first; signed currency minor units and Unix milliseconds |
| `/app/billing/credit/usage` | `{fromDate?,toDate?}` | Personal payer's UTC daily credits by source, including tracking coverage |

Summary retains the existing consistent plan/balance read; it does not query payments or daily history. Payment list retains successful invoices and refunds. Daily usage defaults to the 30 days ending today in UTC, permits ordered ranges of at most 366 inclusive days, and clamps the start to tracking availability. Errors are not replaced with zero usage. The existing `/app/billing/space/credit/usage` is Space-wide and remains distinct.

## Account units and public plans

Summary uses App product tokens. Read `remainingTokens` directly. The Facade
adds the three usage counters and subtracts that sum from the effective period
allowance in integer credits, then converts each amount once (100 credits per
token). `allowanceTokens`, `usedTokens`, `remainingTokens`, `usedAutomationTokens`,
`usedChatTokens` and `usedIntegrationTokens` may have hundredths. The remainder
is signed, including when paid access is paused. It does not authorize spending.
The daily `rows[].credits` and private balance push still use integer credits.
App product tokens are distinct from LLM input and output tokens.

Summary and subscription receipts use public plan names in `currentTier`,
`refreshTier` and `scheduledTier` where present. E maps to Internal, T and V0
to Free, V1 to Go and V2 to Plus. Missing and unrecognized plans map to null.
A null subscription status or plan is unknown. Summary describes the funded
account. A subscription receipt describes the latest observed subscription
and does not establish that an upgrade has funded the account.
Full uses Unix milliseconds. Essential renders positive declared timestamps
in UTC and preserves the zero sentinel for an unscheduled transition.

Payment `amount` uses Stripe invoice/refund minor units for the returned
`currency`, independently of account credits. Preserve the refund sign. Follow
[Stripe's currency rules](https://docs.stripe.com/currencies), including zero-
decimal currencies and the ISK/UGX two-decimal API exceptions; do not assume USD
or divide all amounts by 100.

Full returns the business DTO. Essential renders the same business fields in YAML with the time presentation above without extra reads. UI, Agent, MCP and CLI use these same targets and identity rules. Schemas and fictional examples are in `schema/billing.v1.schema.json` and `fixtures/billing.conformance.json`.

## Subscription commands

These cloud-only UserWrite Facades use the authenticated user's account without an active Space. Input cannot select another user. The current UI exposes these commands on Web/desktop, with confirmation before submission; native mobile keeps its existing hidden purchase controls. Agent/MCP tool catalogs and delegated execution do not expose these commands.

| Target | Input | Business output |
| --- | --- | --- |
| `/app/billing/subscription/checkout/create` | `{productId}` | `{url}` for navigation to Stripe Checkout |
| `/app/billing/subscription/cancel` | `{}` | Subscription state; cancellation takes effect at period end |
| `/app/billing/subscription/resume` | `{}` | Subscription state; automatic renewal restored |
| `/app/billing/subscription/change` | `{productId,preview?,quoteId?}` | Preview returns `UpgradeQuote`. Confirmation, scheduled downgrade and staying on the current tier return subscription state. |

A Go to Plus change requires `{productId:"plus",preview:true}` first. Preview never charges.
Show the price, unused Go token credit, amount due (all in currency minor units),
new monthly cycle and any resumption of renewal. Only explicit confirmation sends
`{productId:"plus",quoteId}`. A changed quote requires fresh consent.
A plain product ID cannot upgrade Go. No caller supplies amounts or usage.
Only the paid invoice funds the new period. Chat and integration usage after
acceptance counts toward the new allowance on success and stays in Go on failure.
Automations are billed on first use per period.

Product IDs retain the existing case-insensitive `go`/`plus` and legacy `pro`/`max` aliases. Subscription output contains `currentTier`, `cancelAtPeriodEnd`, `currentPeriodEndTimestamp`, `scheduledTier` and `scheduledTierStartTimestamp`; timestamps are Unix milliseconds. The standard Facade envelope carries success/failure, without a second business `success` flag. Full and Essential project the same command result without additional reads.

The UI does not automatically replay writes on reconnect or timeout. Checkout keeps its persistent attempt, frozen parameters, Stripe idempotency key and recoverable session URL. Once accepted, Checkout continues after caller disconnect; a lost response does not prove payment creation failed. Existing subscription management, proration and reconciliation stay owned by the Stripe manager. Stripe SDK calls, hosted Checkout navigation and signed `POST /webhook/stripe` delivery remain HTTP(S); the retired `/api/v1/payment/stripe/*` user command controllers are not webhook endpoints.
