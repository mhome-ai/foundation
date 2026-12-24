# Private content relay feasibility tests

This unpublished test workspace has no product feature, CLI, daemon or deployable
listener. It uses loopback TCP and an ephemeral Host identity. Run from a managed
Foundation checkout through the workspace build guard.

```sh
cargo test --locked --manifest-path tests/content-relay/Cargo.toml
```

## What runs

The App and Hub each open an outbound TCP connection to a local fixture. The
test supplies the result of admission for each end. A single lease joins one
App and one Hub for the same pair. The bridge has no destination lookup, TLS
private key, HTTP parser or file store. It copies bounded chunks in both
directions. Both directions spend the same byte allowance, including the inner
TLS handshake and HTTP framing. Counters measure bytes written to each socket.
They exclude IP overhead, retransmission and any outer transport.

The endpoints negotiate TLS 1.3 with the existing Host public key pin and carry
HTTP/2 inside it. A synthetic Axum handler accepts one fixture read grant.
It serves a 2 MiB stream, a known byte range, and a stalled stream that observes
cancellation. The tests cover competing reads, rejected grants, a wrong Host,
a mismatched pair, shared budget exhaustion, expiry, revocation and disconnect.
A truncated response must fail. Test sizes and deadlines are deliberately small
and do not prescribe product limits.

## Boundaries before product use

- The lab assumes trusted admission. Real control must authorize a registered
  App, Space, Hub and current Hub generation, bind both roles to a short-lived
  pair, prevent reuse, and protect admission on both outbound connections.
  The Host must still authorize each file and stop reads on revocation.
- Only a confirmed lack of a direct route before a read can be eligible for
  a separately authorized relay. Never infer permission from a generic gateway
  error. Keep direct-only requests, public HTTPS delivery and uploads separate.
- Pair budgets cannot enforce account-wide cost limits. Production needs
  admission, rate and aggregate usage limits independent of the media Facade.
  A new pair must not reset the account budget.
- This fixture does not test deployed routing, outbound port 443, TURN,
  physical devices, a real media source or Internet throughput. A relay can
  observe endpoint, timing and traffic volume. It does not need file URLs or
  read grants to route ciphertext.
