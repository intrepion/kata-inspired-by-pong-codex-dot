# WebAssembly browser adapter coverage

This reports authored `clients/web-wasm/app.js` and `input.mjs` only.
Build the separate Rust module first, in a scratch Cargo target:

    npm ci --prefix tests/coverage-ts-canvas --ignore-scripts
    node tests/coverage-ts-canvas/node_modules/playwright/cli.js install --only-shell chromium
    target=$(mktemp -d)
    CARGO_TARGET_DIR="$target" cargo +stable build --locked --release --target wasm32-unknown-unknown -p pong-wasm
    node tests/coverage-wasm-browser/report.cjs "$target/wasm32-unknown-unknown/release/pong_wasm.wasm"

The module is exercised by a real sandboxed local Chromium over an ephemeral loopback server.
Unit tests also exercise the instrumented input state. A separate smoke runs the same WASM with
the uninstrumented adapter. Replay verifies six canvas frames held in memory; nothing is sent
or saved as a release asset. The optional CI report does not change the published app or gates.

Three fallback branches for actions on disabled replay buttons remain visible in the report;
real interaction cannot activate them while replay controls are disabled.
