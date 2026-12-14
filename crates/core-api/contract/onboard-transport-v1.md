# Selected Hub onboarding transport

These are exact internal targets on the authenticated direct Client MWS socket.
Use its request signature and response channel. Do not expose them to App
routing, Cloud, Agent, MCP, Plugin or Node dispatch. Require a personal Client
and Space Manage access on the current Hub. Verify the actual caller, connection,
Space and Hub generation on every request. No caller-supplied routing identities.
Bound requests to 6144 bytes. Do not record transport payloads or session IDs.

* `/onboard/ble/open` accepts `{candidate,channel}`. Candidate is the exact
  Wave discovery tuple from mhome-onboard-api. Channel is `public` for one
  public description or `control` for one protected user session. Freshly
  resolve that purpose and ID on an authorized Relay. Reserve one link for
  the attempt. Return a random nonzero 16-byte lowercase hexadecimal
  `sessionId`. The identifier only addresses this live stream. Reopening
  after public read requires confirmed release. A hint cannot establish
  physical identity or authorize writes.
* `/onboard/ble/exchange` accepts `{sessionId,sequence,data}` and returns
  `{sequence,data,eof}`. Each direction carries at most 4096 bytes encoded
  in unpadded base64url. Start at sequence 0 with one request in flight.
  Never replay a write. Empty input is a bounded read. Empty output with
  eof=false is not closure. Drain buffered output before reporting EOF.
  Send and receive independently with bounded buffering and backpressure.
  Reject sequence gaps and duplicates. A timeout with uncertain delivery
  ends this stream. No resumption on another socket.
* `/onboard/ble/close` accepts `{sessionId}`. Only positive physical release
  may return `{released:true}`. Clean up on disconnect, expiry, revocation
  and Hub shutdown. An armed Hub attachment may continue on its own after
  user-channel shutdown. Closing never grants authority or replays Start.

Only the selected Wave onboarding service is reachable. Never forward arbitrary
GATT parameters, addresses, Node IDs, callbacks or tickets. Apply the device
protocol's public-read and protected exchange budgets. Core handles radio
selection and release. User authorization stays end-to-end with the device.
