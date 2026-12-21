# Canonical capability compatibility v1

A canonical capability ID names a stable operation or observation. Integration
owns its schema and discovery dependencies. Core and Cloud enforce authorization,
current discovery and complete request preflight at execution. Clients own
presentation and intersect their understood branches with advertised support.

* Compare each candidate with the resolved active PROD contract, including
  overrides, nested types and discovery dependencies. Preserve field names,
  meanings, units, defaults, existing values and accepted requests. Add optional
  fields only. Use a new capability ID for breaking changes. Enum extensions must
  preserve every old code and have safe unknown-value behavior.
* Every new optional write branch needs a positive support marker such as a
  supported setting or a parameter-specific discovery result. Omission does not
  advertise a default. Unknown mandatory settings, missing bounds required for a
  write, ambiguous modes and unrecognized authentication rules disable that
  operation. Never silently substitute another representation or mode.
* Admit visible actions only through `visibleCapabilities`, including when empty.
  Complete `capabilities` can admit implementation helpers for that action.
  Scope discovery by Space, entity, capability and canonical arguments. Never
  probe live providers during Canvas reads. Use immutable Twin attributes only
  for the current projection. Invalidate on schema, binding or device changes,
  refresh stale evidence before writes and fetch mutable or parameterized data
  on demand. Never replay a rejected write automatically.
* A Group command whose required discovery fails must fail closed for each
  affected member. Preserve healthy members and ordered results. Unchecked
  preflight cannot authorize execution. Shared authorization failures reject
  the request before dispatch.
* Compare surviving display views before and after every Blueprint change.
  Review new suppression edges for loss of display, history, controls and
  Collection eligibility, including older clients. Block an unsafe replacement
  until clients support it or the independent view is retained.
* Schema display dictionaries project localized `valueOptions` by stable code.
  Labels are display-only. Render unknown observations with a safe label or
  escaped code. A new value may be submitted only through a known compatible
  branch with current explicit discovery. Unknown specialty semantics remain
  read-only. An ordinary device with an unknown pattern may expose canonical
  power control only when both `basic.device.state.powerOnOff` and
  `basic.device.command.powerOnOff` are independently understood and explicitly
  listed in `visibleCapabilities`. Neither a dictionary entry nor a client
  version grants authority.
