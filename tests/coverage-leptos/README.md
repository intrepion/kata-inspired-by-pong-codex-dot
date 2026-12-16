# Leptos browser checks
The report-only CI step builds the locked Leptos client and an isolated test
fixture, then runs Chromium against both over loopback. The fixture mounts the
same App implementation but retains the handle so it can exercise disposal
without changing the shipped app's document-lifetime mount. The checks compare
visible status and SVG geometry, check the scripted replay downloads as DOM data,
and verify that the fixture removes its global listeners. No screenshots are
taken and neither fixture nor generated files are shipped.

For a local run, install the pinned test dependencies in
`tests/coverage-ts-canvas`, use the wasm-bindgen version matching the Leptos
lockfile, and run the Leptos build and `build-cleanup.sh` with a test-only
`CARGO_TARGET_DIR`. Then pass both output directories to `browser.cjs`.
Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to an already-installed compatible Chromium
when needed.

The optional third argument to `browser.cjs` writes LLVM profile buffers when
both private diagnostic builds provide `globalThis.capturePongProfile()`. Merge
the full-page profiles separately from the disposal profile with the matching
LLVM tools, export each mapping for `src/main.rs` in LCOV format, and pass both
to `report.py`. It counts each authored source line once even when a Leptos macro
expansion maps multiple functions to that line. The normal-entry branch count
is reported separately. Local instrumented results are not a CI threshold.
