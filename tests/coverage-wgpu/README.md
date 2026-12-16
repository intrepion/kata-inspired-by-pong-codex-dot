# Raw wgpu renderer coverage

The default report uses a private authenticated X11 display and the specified
Mesa lavapipe CPU Vulkan ICD. The optional `--opengl` report explicitly builds
`linux-opengl-probe` and verifies a CPU OpenGL adapter on its own private display.
It does not change the normal Linux backend, and it does not run the Vulkan
timing measurement a second time.

Vulkan fixtures exercise acquisition statuses and frontend error handling.
Error fixtures do not acquire native textures, while the suboptimal success
fixture keeps ownership of a real acquired frame. They check that an
unavailable frame cannot emit a stale capture and that recoverable statuses
allow subsequent real presentation. The OpenGL fixture creates an actual
surface without COPY_SRC and verifies its app-owned intermediate capture.
Native replay inputs are sent only to the owned test window.

Both modes accept `--counter-output <new-file>` for exact source hashes and
counter identities. Combine these identical-source reports by counter identity;
do not average percentages or infer Metal/DX12 behavior from Linux results.

For Windows-specific authored code, the opt-in `private_dx12_coverage`
example initializes the real DX12 backend with an unshown window, reports
the selected adapter, and verifies the Windows no-COPY_SRC diagnostic.
Run it with `PONG_WGPU_PRIVATE_DX12_COVERAGE=1`, branch instrumentation, a
private working directory, and LLVM tools matching the Rust compiler. It
does not send input, capture the desktop, present a frame, or time frames.
Normalize Git line endings before comparing identical-source counters.

The readback fixtures first submit real work and complete its native mapping,
then substitute the controlled failure result. Each case has an independent
surface configuration and asserts that no PNG was written; a subsequent
real capture must succeed. An unsupported format is test-only and blocked
before any native copy. The standalone fatal-result fixture is a separate
opt-in instrumented binary, not part of the normal game.

The resize handler's error arm cannot be reached with the current renderer:
both the empty-extent path and the successful configure path return Ok;
a native configure failure does not return an Err from this method. The
Space postcondition is synchronous: toggling a Playing game always yields
Paused. Both defensive paths remain in source and in the report denominator.
