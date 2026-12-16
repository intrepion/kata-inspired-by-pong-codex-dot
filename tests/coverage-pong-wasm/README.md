# Rust WebAssembly bridge coverage

The optional report instruments the authored Rust bridge on the host. The compiler emits no
true/false branch records for this bridge's two Rust `match` expressions, so the report checks
a separate counter for the exact expression at each of the nine ABI index arms and four nested
state arms. It verifies the source inventory and does not infer match-arm execution from line
coverage. The region counts are not presented as LLVM branch-record counts.

The ABI tests separately execute the real `wasm32-unknown-unknown` artifact and check all exposed
live values, pause and match states, invalid slots, and replay telemetry. Browser rendering and
input forwarding belong to the separate WebAssembly browser adapter.
