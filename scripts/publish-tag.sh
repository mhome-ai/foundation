#!/usr/bin/env bash
set -euo pipefail

tag="${1:?release tag is required}"
publish="${2:-}"
protocol=""
npm_package=""

case "${tag}" in
  mhome-crypto-v*)
    package="mhome-crypto"
    manifest="crates/crypto/Cargo.toml"
    version="${tag#mhome-crypto-v}"
    ;;
  mhome-onboard-api-v*)
    package="mhome-onboard-api"
    manifest="crates/onboard-api/Cargo.toml"
    version="${tag#mhome-onboard-api-v}"
    protocol="onboard"
    npm_package="@mhome/onboard-protocol"
    ;;
  mhome-script-api-v*)
    package="mhome-script-api"
    manifest="crates/script-api/Cargo.toml"
    version="${tag#mhome-script-api-v}"
    ;;
  mhome-person-api-v*)
    package="mhome-person-api"
    manifest="crates/person-api/Cargo.toml"
    version="${tag#mhome-person-api-v}"
    ;;
  mhome-face-matching-v*)
    package="mhome-face-matching"
    manifest="crates/face-matching/Cargo.toml"
    version="${tag#mhome-face-matching-v}"
    ;;
  mhome-llm-api-v*)
    package="mhome-llm-api"
    manifest="crates/llm-api/Cargo.toml"
    version="${tag#mhome-llm-api-v}"
    ;;
  mhome-storage-api-v*)
    package="mhome-storage-api"
    manifest="crates/storage-api/Cargo.toml"
    version="${tag#mhome-storage-api-v}"
    ;;
  mhome-artifact-api-v*)
    package="mhome-artifact-api"
    manifest="crates/artifact/Cargo.toml"
    version="${tag#mhome-artifact-api-v}"
    protocol="artifact"
    npm_package="@mhome/artifact-protocol"
    ;;
  mhome-machine-identity-v*)
    package="mhome-machine-identity"
    manifest="crates/machine-identity/Cargo.toml"
    version="${tag#mhome-machine-identity-v}"
    ;;
  mhome-host-auth-v*)
    package="mhome-host-auth"
    manifest="crates/host-auth/Cargo.toml"
    version="${tag#mhome-host-auth-v}"
    ;;
  mhome-core-api-v*)
    package="mhome-core-api"
    manifest="crates/core-api/Cargo.toml"
    version="${tag#mhome-core-api-v}"
    protocol="core"
    npm_package="@mhome/core-protocol"
    ;;
  mhome-conversation-api-v*)
    package="mhome-conversation-api"
    manifest="crates/conversation-api/Cargo.toml"
    version="${tag#mhome-conversation-api-v}"
    protocol="conversation"
    npm_package="@mhome/conversation-protocol"
    ;;
  mhome-app-facade-api-v*)
    package="mhome-app-facade-api"
    manifest="crates/app-facade-api/Cargo.toml"
    version="${tag#mhome-app-facade-api-v}"
    protocol="appFacade"
    npm_package="@mhome/app-facade-protocol"
    ;;
  mhome-playground-models-v*)
    package="mhome-playground-models"
    manifest="crates/playground-models/Cargo.toml"
    version="${tag#mhome-playground-models-v}"
    ;;
  mhome-runtime-paths-v*)
    package="mhome-runtime-paths"
    manifest="crates/runtime-paths/Cargo.toml"
    version="${tag#mhome-runtime-paths-v}"
    ;;
  mhome-os-permissions-v*)
    package="mhome-os-permissions"
    manifest="crates/os-permissions/Cargo.toml"
    version="${tag#mhome-os-permissions-v}"
    ;;
  mhome-protocomm-v*)
    package="mhome-protocomm"
    manifest="crates/protocomm/Cargo.toml"
    version="${tag#mhome-protocomm-v}"
    ;;
  mhome-ble-commission-v*)
    package="mhome-ble-commission"
    manifest="crates/ble-commission/Cargo.toml"
    version="${tag#mhome-ble-commission-v}"
    ;;
  *)
    echo "unsupported release tag: ${tag}" >&2
    exit 2
    ;;
esac

if [[ ! "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][0-9A-Za-z.-]+)?$ ]]; then
  echo "tag does not contain a valid semantic version: ${tag}" >&2
  exit 2
fi

if [[ ( "${package}" == "mhome-core-api" || "${package}" == "mhome-app-facade-api" ) && ! "${version}" =~ ^1\. ]]; then
  echo "${package} releases must stay on major version 1: ${version}" >&2
  exit 2
fi

manifest_version="$(sed -n 's/^version = "\([^"]*\)"$/\1/p' "${manifest}" | head -n 1)"
if [[ "${manifest_version}" != "${version}" ]]; then
  echo "tag version ${version} does not match ${package} manifest ${manifest_version}" >&2
  exit 2
fi

# npm trusted publishing and provenance require a GitHub-hosted runner. Stop
# before either registry is changed rather than publishing the crate and failing
# on npm.
if [[ "${publish}" == "--publish" && -n "${protocol}" && "${RUNNER_ENVIRONMENT:-}" == "self-hosted" ]]; then
  echo "npm trusted publishing/provenance does not support self-hosted runners." >&2
  echo "Protocol packages publish from the GitHub-hosted runner." >&2
  exit 1
fi

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
readiness_script="$script_dir/wait-for-crates.mjs"
registry_script="$script_dir/release-registry.py"
registry_exists() {
  local status=0
  python3 -B "$registry_script" exists "$@" || status=$?
  # A shell conditional must never turn an unavailable registry into absence.
  case "$status" in 0) return 0 ;; 3) return 1 ;; *) exit "$status" ;; esac
}
if [[ "${publish}" == "--publish" && -n "${npm_package}" ]]; then
  # OIDC trust belongs to an existing npm package. A dry-run does not establish
  # that registration, and must not let a first release upload only the crate.
  # This read does not claim the configured publisher has write authority.
  python3 -B "$registry_script" require-package npm "$npm_package"
fi
# Check from this runner before registry-based packaging. Local path dependencies
# can compile successfully while the registry index still lacks their versions.
node "$readiness_script" --dependencies-of "$package"

cargo fmt --all -- --check
cargo clippy -p "${package}" --all-targets --locked -- -D warnings
cargo test -p "${package}" --locked
if [[ "$package" == "mhome-crypto" || "$package" == "mhome-host-auth" ]]; then
  cargo clippy -p "$package" --all-targets --locked --all-features -- -D warnings
  cargo test -p "$package" --locked --all-features
fi
if [[ "$package" == "mhome-crypto" ]]; then
  cargo clippy --locked --manifest-path tests/android-keystore/Cargo.toml --all-targets -- -D warnings
  cargo test --locked --manifest-path tests/android-keystore/Cargo.toml
  cargo check --locked -p "$package" --features android-keystore --target aarch64-linux-android
fi
cargo publish -p "${package}" --locked --dry-run --allow-dirty
# A publish dry-run verifies a temporary archive but does not retain the final
# target/package/*.crate path. Create the reference explicitly without another
# compilation; the same locked package was verified immediately above.
cargo package -p "${package}" --locked --no-verify --allow-dirty --offline
cargo_target="$(cargo metadata --locked --offline --no-deps --format-version 1 \
  --manifest-path "$manifest" | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
crate_archive="$cargo_target/package/${package}-${version}.crate"
[[ -f "$crate_archive" ]] || { echo "Missing prepared package archive: $crate_archive" >&2; exit 1; }

staging_root=""
protocol_tarball=""
protocol_provenance=""
npm_already_published=0
if [[ -n "${protocol}" ]]; then
  npm run test:protocol-packages
  staging_root="$(mktemp -d)"
  trap 'rm -rf "${staging_root}"' EXIT
  node scripts/stage-protocol-package.mjs "${protocol}" "${staging_root}/package"
  npm pack "${staging_root}/package" --pack-destination "${staging_root}" >/dev/null
  protocol_tarball="$(find "${staging_root}" -maxdepth 1 -name '*.tgz' -print -quit)"
  if [[ -z "${protocol_tarball}" ]]; then
    echo "failed to build ${npm_package} ${version}" >&2
    exit 1
  fi
  # npm rejects publish --dry-run too when this version already exists. Verify
  # the existing archive instead, before allowing either registry to be changed.
  if registry_exists npm "$npm_package" "$version"; then
    python3 -B "$registry_script" verify npm "$npm_package" "$version" "$protocol_tarball"
    npm_already_published=1
  else
    npm publish "${protocol_tarball}" --dry-run --access public --tag latest >/dev/null
  fi
fi

if [[ "${publish}" != "--publish" ]]; then
  if [[ -n "${npm_package}" ]]; then
    echo "verified ${package} and ${npm_package} ${version}"
  else
    echo "verified ${package} ${version}"
  fi
  exit 0
fi

if [[ -n "${npm_package}" ]]; then
  # npm 12.2.1 honors provenance-file during trusted publishing. Earlier npm
  # clients can discard the supplied bundle and generate a second one instead.
  if [[ "$(npm --version)" != "12.2.1" ]]; then
    echo "Protocol publication requires npm 12.2.1 for supplied provenance" >&2
    exit 1
  fi
  if [[ "$npm_already_published" -eq 0 ]]; then
    protocol_provenance="${staging_root}/provenance.sigstore.json"
    node scripts/protocol-provenance.mjs "${npm_package}" "${version}" "${protocol_tarball}" "${protocol_provenance}"
  fi
fi

if registry_exists crate "$package" "$version"; then
  python3 -B "$registry_script" verify crate "$package" "$version" "$crate_archive"
  echo "${package} ${version} is already published"
else
  if ! cargo publish -p "${package}" --locked; then
    # An upload response can be lost. Read-only readiness/content checks below
    # resolve the uncertainty; never upload again in this attempt.
    echo "Cargo publication returned an error; checking exact registry contents without another upload" >&2
  fi
fi

# Cargo may return success after uploading even when its index wait times out.
# A green release job must also establish that consumers can resolve this version.
node "$readiness_script" "$package" "$version"
python3 -B "$registry_script" verify crate "$package" "$version" "$crate_archive"

if [[ -n "${npm_package}" ]]; then
  if [[ "$npm_already_published" -eq 1 ]]; then
    echo "${npm_package} ${version} is already published and verified"
  elif registry_exists npm "$npm_package" "$version"; then
    python3 -B "$registry_script" verify npm "$npm_package" "$version" "$protocol_tarball"
    echo "${npm_package} ${version} is already published"
  else
    # Always make the current canonical release the default, including when a
    # previously published erroneous version has a numerically higher semver.
    node "$script_dir/upload-npm.mjs" "${protocol_tarball}" "${protocol_provenance}"
    python3 -B "$registry_script" wait npm "$npm_package" "$version"
    python3 -B "$registry_script" verify npm "$npm_package" "$version" "$protocol_tarball"
  fi
fi
