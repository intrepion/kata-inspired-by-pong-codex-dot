# Pong / Blue Engine

Isolated native graphics experiment pinned to `blue_engine = 0.10.0`, using the same dependency-free `pong-core` as the other frontends. Uses the official engine's square meshes, orthographic camera, winit input helper and wgpu renderer; no webview. It is a 2D test of a general-purpose 3D-capable engine.

```sh
cargo run --manifest-path experiments/blue-engine/Cargo.toml
```

Run from the repository root. W/S or arrows move; Enter starts/resumes, Space pauses, R restarts, Escape pauses. Focus loss pauses; Blue Engine's input helper clears held keys on focus loss. The window title displays numeric scores/state/controls, and the court displays score markers without depending on external font files. Resizing fits the court with an orthographic projection. Shared simulation uses fixed 120 Hz steps with catch-up capped at 100 ms.

## Validation (2026-11-11)

Mac cargo check and full build passed. Native court, movement, scoring, pause and restart verified. Absolute resize and non-singular hidden score markers corrected. Windows/Omarchy untested. Upstream block 0.1.6 emitted a future-Rust compatibility warning.

## API references

Implementation based on official registry sources for Blue Engine 0.10.0: `Engine::new_config/update_loop`, `primitive_shapes::square`, `Object::set_scale/set_position/set_color`, `Projection::Orthographic`, and `WinitInputHelper::key_pressed/key_held`.

- https://docs.rs/blue_engine/0.10.0/blue_engine/
- https://github.com/AryanpurTech/BlueEngine

## Omarchy ARM64 checkpoint

Full build and short native host launch smoke test passed on 2026-11-11. This is not interactive gameplay verification: Computer Use exposed no native surfaces on that device. Sources were tested in a separate validation folder; no checkout overwrite or publication.

## Authored coverage

The Linux report counts this frontend's authored code across the windowed and
`capture-headless` builds. It runs the software Vulkan replays, checks native
controls in an isolated X11 window, and exercises missing-display startup,
rectangle bounds, the winning draw, and the offscreen pixel format guards.
The RGBA fixture rearranges actual completed BGRA readback bytes and compares
the resulting PNGs; it does not claim an Android or native RGBA GPU run. The
coverage-only fixture is disabled in ordinary builds and not included in the
authored denominator, like the unit tests. No native renderer on Windows or macOS
is claimed by this report.

Remaining compiler-reported outcomes that cannot occur in the current code:

- `MovementGate::sample_live`: accepting a fresh press reaches the second
  suppression check only if that key was not blocked. On that path, the
  active Playing frame has no transition; `axis` can clear suppression or
  retain an already blocked held key, but cannot newly block this key.
- Window presence and nonzero width/height inside the render callback: Blue
  Engine invokes the callback only inside its present-window branch, and only
  when `pre_render` supplies a frame. `pre_render` returns no frame for either
  zero dimension, and nothing before these frontend checks removes or resizes
  the window.
- The callback cannot observe `benchmark_done` as true: setting it requests
  engine close in the same callback, and the backend checks that request and
  exits before invoking any subsequent redraw callback.
