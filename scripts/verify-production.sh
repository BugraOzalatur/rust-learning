#!/usr/bin/env bash
# Verifies the production applications, which are standalone workspaces (D-026) and therefore not
# covered by the root `cargo test`: fmt, clippy -D warnings, tests (Docker needed for the
# PostgreSQL-backed ones), rustdoc, cargo-deny with each app's own deny.toml, and a Docker build.
# Usage: scripts/verify-production.sh [app ...]   (SKIP_DOCKER_BUILD=1 skips `docker build`)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
names=("$@")
[ ${#names[@]} -eq 0 ] && names=(rest-api job-queue)

for app in "${names[@]}"; do
  echo "== $app"
  (
    cd "$root/applications/$app"
    export CARGO_TARGET_DIR="${PRODUCTION_TARGET_DIR:-$root/target}/$app"
    cargo fmt --all -- --check
    cargo clippy --all-targets --locked -q -- -D warnings
    cargo test --locked -q
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --locked -q
    if command -v cargo-deny >/dev/null; then cargo deny check; else echo "cargo-deny not installed: skipped"; fi
    if [ "${SKIP_DOCKER_BUILD:-0}" != 1 ] && [ -f Dockerfile ]; then docker build -q -t "$app:verify" . >/dev/null && echo "docker build OK"; fi
  )
done
echo "all production apps OK"
