# Winit 0.27.5 for Pong Bracket-lib

Source: [winit 0.27.5 on crates.io](https://crates.io/crates/winit/0.27.5), upstream commit `bbdcb79bbdf55f5db80aa337503ee3114ad27a09`.
The published crate SHA-256 is `bb796d6fbd86b2fd896c9471e6f04d39d750076ebe5680a3958f00f5ab97657c`.
The library sources, normalized Cargo manifest, README, and Apache-2.0 license are retained; upstream examples and repository tooling are not included.

Pong changes two files: the macOS dependency in `Cargo.toml` switches from `dispatch 0.2.0` to `dispatch2 0.3.1` with only its `std` feature, and `src/platform_impl/macos/util/async.rs` imports its `DispatchQueue` under the existing `Queue` name. Event-loop call sites and code for other platforms are unchanged. The Cargo source override is scoped to the standalone Bracket-lib experiment.
