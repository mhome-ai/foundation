# One work per package · phase 1 conformance profile

This is an unpublished interoperability experiment, independent of released
protocol packages. It registers no product operations and writes no user data.
The Rust verifier and catalog model represent Hub and distribution checks.
The client probe in the Web UI repository consumes the same bytes. They do
not imply a deployed Hub, native bridge or cloud service.

## Contract

A project creates one independent work. Views, sizes and alternate assets are
members of that work. An installable second work requires a different package.
Publisher identity comes from authenticated publication, never from this file.
A local project owns its package ID before publication. A publisher and package
ID bind one kind across channels. The catalog adds channel and version to that
key. Repeating the same content is a no-op, changing a bound version fails.
Share grants and listings are separate references to that record.

The experimental stream has a four-byte big-endian header length, the UTF-8
manifest and the exact concatenation of file bytes in index order, then EOF.
This staging format is only for local tests. An example for the three UTF-8
bytes `abc` follows.

```json
{"entry":"panel.html","files":[{"mediaType":"text/html","path":"panel.html","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","sizeBytes":3}],"format":1,"kind":"panel","kindVersion":1,"packageId":"local.sample","permissions":[],"requires":["panel.v1"]}
```

Sort object keys lexicographically at every level before encoding, matching the browser canonical JSON function. Array order is preserved. Only compact JSON with those fields,
printable restricted ASCII strings and decimal integers is accepted. Rust
re-encodes the typed envelope and compares the bytes. The lower-case hex
SHA-256 of this header binds the kind, entry, requirements and whole inventory.
IDs use the existing Skin grammar of up to 128 lowercase alphanumeric characters with dot or hyphen separators. Paths allow 512 ASCII bytes with a stricter portable 255 byte segment limit. The external envelope reserves manifest.json at its root. A digest identifies content, never authority. Entries name files in the index.
No publisher, release version, Space, device IDs, grants, editor cache or local
paths belong in this envelope. The existing DevKit's embedded project version
is fixture metadata only and does not choose the external release.

The reference accepts up to 256 KiB of header, 1–128 nonempty files, at most
8 MiB each and 32 MiB in aggregate. It rejects out-of-order paths, duplicates,
case collisions, file/directory conflicts, reserved device names, absolute or
ambiguous segments, missing or trailing bytes and checksum mismatches. Files
are in memory, never extracted from archive paths. Production staging will also
need byte limits before buffering, quotas, timeouts and atomic publication.

The platform registry supplies the kind, content version, runtime and static
check. This profile contains no device grants. New permissions and runtime
versions require explicit platform support. Unknown kinds cannot be activated.

| Fixture | Static check | Consumer |
| --- | --- | --- |
| panel | One bounded UTF-8 HTML fragment | Isolated Panel host |
| skin | One renderer descriptor, one module, package ID and exact nested file inventory | DevKit and isolated Card host apply full type checks and verify runtime exports |
| palette | A single hex color, no compiler or device | Client preference copy example |
| icons | A pair of declared PNG members, no image decoding | One referenced theme example |

The last two are registry test vectors, not shipped features. Rust checks
only the relevant Skin fields, not full DevKit conformance or behavior.
A module that returns extra renderers can pass static checks. Only the isolated
host can compare the evaluated definitions to the declared work. No package
script runs in the verifier, catalog or host application document.

## Operations, failures and observations

| Boundary | Transition | Required result |
| --- | --- | --- |
| Project | save against revision → building → verified or failed | actor, request ID and input digest bind the result, stale work never selects itself |
| Preview | verified → selected → stopped or promoted | recheck access, project, target, digest, generation and formal selection revision at commit |
| Consumer | selected → loaded, rendered, unsupported or failed | authenticated Client and live document, exact selection and surface, short receiver TTL |
| Distribution | staged → verified → recorded | immutable publication identity and verified digest, retries converge |
| Installation | downloaded → verified → available → used | local authorization and binding, no automatic device grants |

These are contract constraints. The lab exercises static validation, catalog
identity and observation matching. It does not implement persistent operations.
After stop, an old build or observation must not reactivate anything. A missing
or stale receipt means unknown. Loaded is not a rendered receipt. The comparison
in [receipts.rs](src/receipts.rs) assumes an authenticated Space and is not a
permission check. The host probe passes actual component observations and its expected key to
the Rust executable via `--observation`. A test-only selection identifies the
revision, generation, document, target and surface. The harness compares each
receipt with the current and a stale document. Lifetime checks use separate
Rust vectors. This has no persistent selection or real clock service.

A rejected packet returns no payload and a machine-readable error on stderr.
`INVALID_MANIFEST`, `UNSUPPORTED_KIND`, `UNSUPPORTED_FORMAT`,
`UNSUPPORTED_REQUIREMENT`, `UNSUPPORTED_PERMISSION`, `INVALID_INVENTORY`, `CONTENT_MISMATCH` and `INVALID_WORK` distinguish
parsing, registry, completeness and type failures. Catalog conflicts return
`KIND_CHANGED` or `VERSION_OCCUPIED`. On success the lab executable writes
the digest and LF, then the verified bytes in file order. This CLI is test IPC,
not an App API or an authorization token.

## Reproduction

Run the following from a managed Foundation checkout through the workspace
build guard. The independent workspace lock stays local to this test.

```sh
cargo test --locked --offline --manifest-path tests/work-package/Cargo.toml
cargo build --locked --offline --manifest-path tests/work-package/Cargo.toml
```

Pass the resulting absolute path to `work-package-lab` to the client
`script/cards/work-package/probe.cjs` in the same task. The client uses
the emitted bytes for both Chrome and a standalone macOS WKWebView.

## Cross-consumer boundaries

The embedded Skin sample uses the same [Skin schema](../../crates/app-facade-api/schema/card-skin-package.v1.schema.json)
as the existing UI validator and Java static catalog. The Rust reference checks
the same package ID grammar, file extensions and exact media types. It retains
the common path grammar plus stricter portable path and collision constraints.
The outer envelope counts the descriptor as a file, rejects empty members and
includes the descriptor in the 32 MiB budget. Old packages at those exact
limits and old multi-renderer packages cannot be wrapped blindly. These are
intentional profile constraints. The new envelope is not an existing API input.
The server and client must both check this outer profile before accepting a
candidate. Release handling never grants the publisher access to the receiver.

The Panel probe uses one fragment without actual reads or actions. A future
handler must separately verify named data requirements and local binding.
The 1.5 MiB fragment limit does not override the existing Facade's encoded
document budget. The phase-one binary stream does not pass through the Facade.

### Capability matrix

| Combination | Phase 1 boundary |
| --- | --- |
| macOS arm64 worker | Bounded child and real compiler, measured only on this host |
| Local Chrome | Browser module plus large asset on loopback, no production HTTPS grant |
| macOS WKWebView | Scheme-only module and asset, verified memory cache, no product bridge |
| Linux and Windows | Toolchain variants exist, worker limits and hosts not validated here |
| Android Hub | The current developer toolchain has no Android build target |
| Android / iOS Client, small Hub, physical second device | Not enabled by this proof. Require separate hardware, memory and isolation checks |

Use verified builds only. An unsupported Hub must report missing tooling.
It cannot silently upload source or take an arbitrary Client's result.
