# Ash software Vulkan coverage

This report exercises the authored Linux code on a private X11 display with a
specified software Vulkan ICD. Ordinary binaries run controls, replay, and the
callback timer. Separate test binaries exercise partial initialization,
unsupported surface capabilities, and frame recovery. The injected statuses are
controlled test inputs, not claims of observed driver or hardware failures.

The initialization fixture stops immediately after each selected successful
resource acquisition. The acquire-error fixture never acquires an image or
signals its semaphore, and the present-status fixture calls the real presentation
first. Capability fixtures remove support rather than request capabilities that
the driver does not offer. Recovery checks use genuine resize, draw, and present
operations. The frontend tests check both recovery and exit on fatal errors, and
verify that a stale swapchain cannot skip the final replay frame or sample an
unpresented benchmark frame.

All fixture inputs are compiled out of ordinary builds, and only fixture code
is omitted from the authored counters. This Linux measurement does not verify
Windows graphics drivers or the macOS Metal surface.

Fallback tests hide selected extensions and only pass extent, format, and
image counts that the actual test surface supports to Vulkan. The missing
memory-type case checks that no allocation happens after rejection. The
clipping test compares app-owned PNGs with the ball beyond each tested edge
against a centered positive control while the game is Playing.

The zero-size frontend fixture returns empty width and height separately
without altering the actual window. Returning to the real extent must
resume sampling. The unsupported-format fixture asserts that its synthetic
format cannot reach a native swapchain call. The replay check sends
ordinary action keys only to its own private window; it must still finish
the replay and save its six app-owned frames.

The defensive default in the movement helper cannot be reached through its
only production caller, which matches exactly the same four movement keys.
Pressing Space with the game already Playing calls the synchronous
Playing-to-Paused transition, so that postcondition's false outcome cannot
occur. The report retains those counters. It does not exempt the platform's
real surface-creation failure or the portability-subset device branch.
