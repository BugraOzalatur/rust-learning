#!/usr/bin/env bash
# Verifies every project template: fmt, clippy -D warnings, tests, and target builds.
# Templates are standalone workspaces, so they are not covered by the root `cargo test`.
# Usage: scripts/verify-templates.sh [template-name ...]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/templates}"
cd "$root/templates"
names=("$@")
[ ${#names[@]} -eq 0 ] && names=(library-template cli-template workspace-template api-template microservice-template clean-architecture-template wasm-template embedded-template desktop-template)

for t in "${names[@]}"; do
  echo "== $t"
  (
    cd "$t"
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --all-features --locked -q -- -D warnings
    cargo test --workspace --all-features --locked -q
    case "$t" in
      wasm-template)     cargo build --release --locked -q --target wasm32-unknown-unknown ;;
      embedded-template) cargo clippy --release --locked -q --target thumbv7em-none-eabihf -- -D warnings
                         cargo build --release --locked -q --target thumbv7em-none-eabihf ;;
    esac
  )
done
echo "all templates OK"
