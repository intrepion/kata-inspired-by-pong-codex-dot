#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
target="${CARGO_TARGET_DIR:?Set CARGO_TARGET_DIR to a test-only directory}"
output="${1:?Usage: build-cleanup.sh OUTPUT_DIR}"
bindgen="${WASM_BINDGEN:-wasm-bindgen}"
cargo build --locked --manifest-path "$root/experiments/leptos/Cargo.toml" \
  --example coverage_cleanup --target wasm32-unknown-unknown --target-dir "$target" -j 1
mkdir -p "$output"
"$bindgen" "$target/wasm32-unknown-unknown/debug/examples/coverage_cleanup.wasm" \
  --target web --out-dir "$output" --out-name app
cp "$root/experiments/leptos/dist/"{index.html,boot.js,favicon.svg} "$output/"
