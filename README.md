# foundation

Shared Rust leaf libraries and platform contracts for MeowLink and MeowCore.

## Crates

- `mhome-crypto`: bounded ES256/JWS encoding, RFC 7638 key identifiers and cross-language conformance.

- `mhome-script-api`: shared script identities, artifacts, typed values and Automation contracts.
- `mhome-person-api`: Space-owned Person management, embedding contracts and authoritative observations.
- `mhome-face-matching`: shared pure matching over model-compatible galleries.

- `mhome-artifact-api`: storage-independent, scoped artifact references.
- `mhome-storage-api`: canonical Folder, object and storage failure contracts.
- `mhome-app-facade-api`: the canonical public `/app/*` request, response, and event protocol.
- `mhome-conversation-api`: client conversation protocol plus Agent execution contracts/ports in `execution`.
- `mhome-llm-api`: canonical model messages, tool schemas, completions and private continuation.
- `mhome-machine-identity`: persistent local machine identity derivation and host naming.
- `mhome-host-auth`: transport-independent Host signatures, verification and Client session rules.
- `mhome-os-permissions`: in-process permission status, requests, and System Settings links.
- `mhome-onboard-api`: device-owned Space product onboarding contracts and conformance fixtures; the runtime belongs to `meow-onboard`.
- `mhome-core-api`: shared Core/Node contracts and the canonical Host machine, metrics and permission types in `core_api::host`.
- `mhome-playground-models`: deterministic playground device models and projections.
- `mhome-runtime-paths`: process-safe runtime paths, endpoint names, and daemon ownership checks.

Foundation crates may depend on third-party crates or lower-level crates in this workspace. They
must not depend on Baycat, MeowCore, Agent, or cloud implementations, databases, transports, or
product workflows. Shared wire contracts and deterministic domain models are allowed when they
remain leaf libraries. A crate belongs here only when it has multiple repository consumers or
defines a genuinely shared leaf contract.

The authoritative [JavaScript v1 contract](crates/script-api/contract/javascript-v1.md)
and its conformance fixtures remain here. The SDK, builder and native runtime live
in the separate [Script repository](https://github.com/mhome-ai/script), consuming
an exact published `mhome-script-api` version. Foundation never depends on Script.

### Script SDK compatibility for JavaScript v1

This policy supersedes the same-major restriction in the packaged
[0.3.3 compatibility notes](crates/script-api/contract/javascript-v1.md#sdk-versions-and-compatibility).
Updated consumers accept stable SDK 1.x and 2.x artifacts in both directions.
Validate the exact artifact and contract versions, ownership, format, bytes
and hashes even on cache hits. Never relabel historical artifacts. Installed
hosts still determine which operations and arguments are available.

Within those two majors a managed build must use an SDK at least as new as
the source minimum, comparing all three numeric components. A 2.x builder
can compile compatible 1.x source and records its actual 2.x SDK. Keep
manifest, lockfile and installed dependency versions consistent. Upgrade
consumers before distributing 2.x builds to hosts that still require 1.x.

## Development

The repository toolchain and CI use Rust 1.95.0.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

Crates are versioned independently. A tag named `<package>-v<version>` publishes exactly one crate,
for example `mhome-runtime-paths-v0.1.0`. The tag version must equal that package's manifest version.
Publication is immutable and restricted to the allowlist in `scripts/publish-tag.sh`.



Registry upload acceptance does not imply Cargo index availability. Tagged
publication waits for exact internal dependency versions in the crates.io sparse
index before packaging, and for the uploaded version before completing CI.
`scripts/wait-for-crates.mjs` shares this check with the workspace coordinator:
it waits up to ten minutes, bounds individual requests, rejects yanked or invalid
entries, and never retries uploads. Run its offline regression tests with
`node --test scripts/tests/crate-readiness.test.mjs`.

The artifact, conversation, App Facade, and Core protocol crates also publish matching, data-only npm
packages for JavaScript consumers' build-time conformance checks. Each npm package contains the
crate's manifest, JSON Schemas, and fixtures without an executable or browser entry point. Its
version is identical to the Cargo crate version and is published publicly with provenance from the
same release tag:

- `@mhome/artifact-protocol`
- `@mhome/conversation-protocol`
- `@mhome/app-facade-protocol`
- `@mhome/core-protocol`
- `@mhome/onboard-protocol`

Run `npm ci` before protocol checks or tagged crate verification. Then run
`npm run test:protocol-packages` to verify package staging, manifest file references
in actual npm tarballs, strict AJV schema compilation and Artifact conformance fixtures.
The App Facade npm package includes its complete canonical `contract/` directory;
new contracts do not require a second per-document packaging entry.
Tagged protocol releases run these checks before
uploading either package. To inspect a tarball locally:

```bash
staging="$(mktemp -d)/package"
node scripts/stage-protocol-package.mjs appFacade "${staging}"
npm pack "${staging}"
```

Publication process tests execute the real inline Python parser and simulate
only the Python registry CLI boundary. The ordinary CI also runs the protocol
and publication tool tests on Linux with the release Node/npm versions, alongside
the existing macOS CI.

The published protocol packages trust GitHub Actions for organization `mhome-ai`, repository
`foundation`, and workflow `publish-crate.yml`. That workflow runs on `ubuntu-latest`, grants
`id-token: write`, and publishes with provenance. No npm token is required.
For a new protocol package, an authorized npm maintainer must first initialize
the public package and configure this trusted publisher with direct-publish
permission. CI checks public package registration before uploading either
registry. A successful `npm publish --dry-run` does not establish registration
or publishing authority; an existing public record alone does not prove the
trusted publisher is configured. Actual CI publication still verifies that
authority. Do not replace it with a long-lived publishing token or disable
provenance to complete a first release.
The release workflow pins Node 24.22.3 and npm 12.2.1. Before uploading either
package, `scripts/protocol-provenance.mjs` signs the final npm tarball's SLSA
statement and verifies its certificate identity, signature and transparency-log
proof. Its Rekor client fetches an equivalent existing entry after a duplicate
registration response, preserving provenance when a successful request loses its
response. npm receives that verified bundle through `--provenance-file`; it does
not generate another attestation. Signature or proof verification failures stop
publication. Run the offline recovery tests with
`node --test scripts/tests/protocol-provenance.test.mjs`.

`mhome-artifact-api` 0.1.0 was originally published from Baycat. The contract moved here and this
repository is authoritative beginning with version 0.2.0.

The proposed Host permission extension is documented in
[`crates/core-api/contract/host-permissions.md`](crates/core-api/contract/host-permissions.md). It defines
passive Host observations and separately authenticated local macOS actions.
Protocol definitions alone do not implement the Host/Client/Core/UI behavior.

## Self-hosted CI source layout

CI uses `[self-hosted, macOS, ARM64, release-macos-primary]`. Provision `~/.mhome/{releases,foundation}` with GitHub read access. The CI workflow fetches the shared Releases bootstrap and creates an isolated worktree for the exact workflow event SHA under `~/.mhome/work/`. Crate publishing uses GitHub-hosted `ubuntu-latest` and checks out the tagged commit directly, so npm trusted publishing and provenance work.
