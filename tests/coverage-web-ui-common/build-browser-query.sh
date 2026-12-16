#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
work="${1:?Set a fresh owned scratch directory}"
bindgen="${WASM_BINDGEN:-wasm-bindgen}"
mkdir -p "$work/dist"
CARGO_TARGET_DIR="$work/target" cargo +stable build --locked \
  --manifest-path experiments/web-ui-common/Cargo.toml --example coverage_query \
  --target wasm32-unknown-unknown
"$bindgen" "$work/target/wasm32-unknown-unknown/debug/examples/coverage_query.wasm" \
  --keep-lld-exports --target web --out-dir "$work/dist" --out-name query
node tests/coverage-web-ui-common/browser-query.cjs "$work/dist"
