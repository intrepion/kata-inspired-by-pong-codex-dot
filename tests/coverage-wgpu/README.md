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
